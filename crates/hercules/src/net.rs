//! Cổng nối tiếp, TCP, UDP chạy ở luồng riêng; báo về giao diện qua kênh.
use std::{
    io::{ErrorKind, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    sync::{
        atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Chan {
    Serial,
    Client,
    Server,
    Udp,
    Test,
}

#[derive(Debug)]
pub enum Msg {
    Rx(Vec<u8>),
    Connected,
    Closed,
    Failed(std::io::Error),
    ClientIn(SocketAddr),
    ClientOut(SocketAddr),
    /// CD, RI, DSR, CTS
    Lines([bool; 4]),
    Ping(bool),
    /// Gửi không được, true là hỏng khi đang gửi file; kết nối vẫn mở.
    SendFailed(std::io::Error, bool),
}

/// Gửi thông báo về giao diện và đánh thức nó.
#[derive(Clone)]
pub struct Out {
    pub tx: Sender<(Chan, u32, Msg)>,
    pub ctx: egui::Context,
    pub chan: Chan,
    /// Số phiên: thông báo của phiên đã đóng bị bỏ qua.
    pub gen: u32,
    /// Số byte đã nhận mà giao diện chưa xử lý.
    pub queued: Arc<AtomicUsize>,
    pub stop: Arc<AtomicBool>,
}
/// Giao diện chậm hơn chừng này thì ngừng đọc, để bộ nhớ không phình mãi.
const QUEUE: usize = 4 << 20;
impl Out {
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send((self.chan, self.gen, m));
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    /// Đưa dữ liệu nhận về giao diện; false là phiên đã đóng.
    fn data(&self, d: &[u8]) -> bool {
        while self.queued.load(Ordering::Relaxed) > QUEUE && !self.stopped() {
            thread::sleep(Duration::from_millis(5));
        }
        if self.stopped() {
            return false;
        }
        self.queued.fetch_add(d.len(), Ordering::Relaxed);
        self.send(Msg::Rx(d.to_vec()));
        true
    }
}

type Clients = Arc<Mutex<Vec<(SocketAddr, TcpStream)>>>;
/// Nơi nhận, chỉ dùng cho UDP.
pub type Dest = Option<(String, u16)>;

pub struct SendFile {
    pub data: Vec<u8>,
    pub double_ff: bool,
    pub dest: Dest,
    pub done: Arc<AtomicUsize>,
    pub abort: Arc<AtomicBool>,
}
enum Job {
    Data(Vec<u8>, Dest),
    File(SendFile),
}
enum Kind {
    Tcp(Arc<Mutex<Option<TcpStream>>>),
    Server(Clients),
    Udp,
    /// DTR = 1, RTS = 2, có thay đổi = 4; luồng đọc sẽ đặt.
    Serial(Arc<AtomicU8>),
}

/// Kết nối đang mở. Mọi việc ghi nằm ở luồng riêng nên giao diện không bao giờ phải chờ.
pub struct Link {
    kind: Kind,
    jobs: Sender<Job>,
    stop: Arc<AtomicBool>,
}

/// Chạy ở luồng ghi: gửi lần lượt từng việc, đang gửi file vẫn chen được dữ liệu gõ tay.
fn writer(jobs: &Receiver<Job>, out: &Out, mut put: impl FnMut(&[u8], &Dest, &dyn Fn() -> bool) -> std::io::Result<()>) {
    let mut file: Option<(SendFile, usize)> = None;
    while !out.stopped() {
        let job = match &file {
            Some(_) => jobs.try_recv().ok(),
            None => match jobs.recv_timeout(Duration::from_millis(100)) {
                Ok(j) => Some(j),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        let mut r = Ok(());
        let typed = matches!(job, Some(Job::Data(..)));
        match job {
            Some(Job::Data(d, dest)) => r = put(&d, &dest, &|| out.stopped()),
            Some(Job::File(f)) => file = Some((f, 0)),
            None => {
                let Some((f, at)) = &mut file else { continue };
                let cancel = || out.stopped() || f.abort.load(Ordering::Relaxed);
                let end = (*at + 512).min(f.data.len());
                if !cancel() {
                    r = put(&crate::codec::double_ff(&f.data[*at..end], f.double_ff), &f.dest, &cancel);
                }
                *at = end;
                if r.is_ok() && !cancel() {
                    f.done.store(end, Ordering::Relaxed);
                }
                if r.is_err() || cancel() || end == f.data.len() {
                    file = None;
                }
                out.ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        }
        if let (Err(e), false) = (r, out.stopped()) {
            out.send(Msg::SendFailed(e, !typed));
        }
    }
}

/// Ghi hết d; w có thời hạn ngắn nên cứ hết hạn là hỏi lại xem có phải dừng không.
fn write_all(w: &mut dyn Write, mut d: &[u8], cancel: &dyn Fn() -> bool) -> std::io::Result<()> {
    while !d.is_empty() && !cancel() {
        match w.write(d) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => d = &d[n..],
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

pub struct SerialCfg {
    pub name: String,
    pub baud: u32,
    pub bits: u8,
    pub parity: String,
    pub flow: String,
    pub dtr: bool,
    pub rts: bool,
}

pub fn serial_ports() -> Vec<String> {
    let mut v: Vec<String> = serialport::available_ports().unwrap_or_default().into_iter().map(|p| p.port_name.trim_start_matches("/dev/").to_owned()).collect();
    // nhân Linux luôn tạo 32 cái ttyS*, cái nào type = 0 là không có phần cứng
    v.retain(|n| !n.starts_with("ttyS") || std::fs::read_to_string(format!("/sys/class/tty/{n}/type")).map_or(true, |t| t.trim() != "0"));
    v.sort_by_key(|n| (!is_usb(n), n.starts_with("ttyS"), n.clone()));
    v
}
fn is_usb(name: &str) -> bool {
    name.starts_with("ttyUSB") || name.starts_with("ttyACM")
}

/// Cổng chọn sẵn khi mở chương trình: cổng lần trước nếu còn, trừ khi đó là ttyS mà đang cắm cổng USB.
pub fn choose_port(ports: &[String], saved: &str) -> String {
    let usb = ports.iter().find(|p| is_usb(p));
    let keep = ports.iter().any(|p| p == saved) || port_exists(saved);
    match usb {
        Some(u) if !keep || saved.starts_with("ttyS") => u.clone(),
        _ if saved.is_empty() => ports.first().cloned().unwrap_or_default(),
        _ => saved.into(),
    }
}
pub fn port_exists(name: &str) -> bool {
    !name.is_empty() && std::path::Path::new(&port_path(name)).exists()
}

fn port_path(name: &str) -> String {
    if name.starts_with('/') { name.into() } else { format!("/dev/{name}") }
}

pub fn open_serial(cfg: &SerialCfg, out: Out) -> std::io::Result<Link> {
    use serialport::{DataBits, FlowControl, Parity, SerialPort};
    let mut p = serialport::new(port_path(&cfg.name), cfg.baud)
        .data_bits(if cfg.bits == 7 { DataBits::Seven } else { DataBits::Eight })
        .parity(match cfg.parity.as_str() {
            "even" => Parity::Even,
            "odd" | "mark" => Parity::Odd,
            _ => Parity::None,
        })
        .flow_control(match cfg.flow.as_str() {
            "RTS/CTS" => FlowControl::Hardware,
            "Xon/Xoff" => FlowControl::Software,
            _ => FlowControl::None,
        })
        .timeout(Duration::from_millis(20))
        .open_native()
        .map_err(std::io::Error::from)?;
    if cfg.parity == "mark" {
        mark_parity(&p)?;
    }
    let _ = p.write_data_terminal_ready(cfg.dtr);
    let _ = p.write_request_to_send(cfg.rts);
    let mut w = p.try_clone_native().map_err(std::io::Error::from)?;
    let stop = out.stop.clone();
    let (jobs, rx) = channel();
    let o = out.clone();
    thread::spawn(move || {
        writer(&rx, &o, |d, _, cancel| write_all(&mut w, d, cancel));
        // chờ một chút cho byte cuối đi hết rồi bỏ phần kẹt, nếu không lệnh đóng cổng có thể treo 30 giây
        let t = Instant::now();
        while w.bytes_to_write().is_ok_and(|n| n > 0) && t.elapsed() < Duration::from_millis(300) {
            thread::sleep(Duration::from_millis(5));
        }
        let _ = w.clear(serialport::ClearBuffer::Output);
    });
    let set = Arc::new(AtomicU8::new(0));
    let kind = Kind::Serial(set.clone());
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut last = [false; 4];
        while !out.stopped() {
            let v = set.swap(0, Ordering::Relaxed);
            if v & 4 != 0 {
                let _ = p.write_data_terminal_ready(v & 1 != 0);
                let _ = p.write_request_to_send(v & 2 != 0);
            }
            match p.read(&mut buf) {
                Ok(0) => {}
                Ok(n) => {
                    out.data(&buf[..n]);
                }
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock) => {}
                Err(e) => return out.send(Msg::Failed(e)),
            }
            let now = [
                p.read_carrier_detect().unwrap_or(false),
                p.read_ring_indicator().unwrap_or(false),
                p.read_data_set_ready().unwrap_or(false),
                p.read_clear_to_send().unwrap_or(false),
            ];
            if now != last {
                last = now;
                out.send(Msg::Lines(now));
            }
        }
    });
    Ok(Link { kind, jobs, stop })
}

fn mark_parity(p: &serialport::TTYPort) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let fd = p.as_raw_fd();
    // SAFETY: fd hợp lệ suốt thời gian giữ p; termios được tcgetattr điền trước khi dùng.
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut t) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        t.c_cflag |= libc::PARENB | libc::PARODD | libc::CMSPAR;
        if libc::tcsetattr(fd, libc::TCSANOW, &t) != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

pub fn connect(host: String, port: u16, out: Out) -> Link {
    let slot = Arc::new(Mutex::new(None::<TcpStream>));
    let stop = out.stop.clone();
    let (jobs, rx) = channel();
    let (s2, s3, o) = (slot.clone(), slot.clone(), out.clone());
    thread::spawn(move || {
        writer(&rx, &o, |d, _, cancel| {
            let c = s3.lock().unwrap().as_ref().map(TcpStream::try_clone);
            write_all(&mut c.ok_or(ErrorKind::NotConnected)??, d, cancel)
        })
    });
    thread::spawn(move || {
        let res = (host.as_str(), port).to_socket_addrs().and_then(|mut a| a.next().ok_or_else(|| ErrorKind::AddrNotAvailable.into())).and_then(|a| TcpStream::connect_timeout(&a, Duration::from_secs(20)));
        let mut c = match res {
            Ok(c) => c,
            Err(e) => return out.send(Msg::Failed(e)),
        };
        match c.set_write_timeout(Some(STUCK)).and_then(|_| c.try_clone()) {
            Ok(k) => *s2.lock().unwrap() = Some(k),
            Err(e) => return out.send(Msg::Failed(e)),
        }
        // Link có thể vừa bị đóng trước khi kịp cất socket vào slot
        if out.stopped() {
            return;
        }
        out.send(Msg::Connected);
        let mut buf = [0u8; 8192];
        loop {
            match c.read(&mut buf) {
                Ok(0) => return out.send(Msg::Closed),
                Ok(n) => {
                    if !out.data(&buf[..n]) {
                        return;
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return out.send(Msg::Failed(e)),
            }
        }
    });
    Link { kind: Kind::Tcp(slot), jobs, stop }
}
/// Bên kia không đọc thì mỗi lần ghi chỉ chờ chừng này rồi hỏi lại có phải dừng không.
const STUCK: Duration = Duration::from_millis(100);

pub fn listen(port: u16, out: Out) -> std::io::Result<Link> {
    let l = TcpListener::bind(("0.0.0.0", port))?;
    l.set_nonblocking(true)?;
    let clients: Clients = Default::default();
    let stop = out.stop.clone();
    let (jobs, rx) = channel();
    let (cl, o) = (clients.clone(), out.clone());
    thread::spawn(move || {
        writer(&rx, &o, |d, _, cancel| {
            let all: Vec<TcpStream> = cl.lock().unwrap().iter().filter_map(|c| c.1.try_clone().ok()).collect();
            for mut c in all {
                // một máy không chịu đọc thì không được giữ chân các máy khác mãi
                let t = Instant::now();
                let _ = write_all(&mut c, d, &|| cancel() || t.elapsed() > Duration::from_secs(2));
            }
            Ok(())
        })
    });
    let cl = clients.clone();
    thread::spawn(move || {
        while !out.stopped() {
            let Ok((mut c, addr)) = l.accept() else {
                thread::sleep(Duration::from_millis(30));
                continue;
            };
            let Ok(k) = c.set_nonblocking(false).and_then(|_| c.set_write_timeout(Some(STUCK))).and_then(|_| c.try_clone()) else { continue };
            cl.lock().unwrap().push((addr, k));
            out.send(Msg::ClientIn(addr));
            let (cl, out) = (cl.clone(), out.clone());
            thread::spawn(move || {
                let mut buf = [0u8; 8192];
                while let Ok(n) = c.read(&mut buf) {
                    if n == 0 || !out.data(&buf[..n]) {
                        break;
                    }
                }
                cl.lock().unwrap().retain(|x| x.0 != addr);
                out.send(Msg::ClientOut(addr));
            });
        }
    });
    Ok(Link { kind: Kind::Server(clients), jobs, stop })
}

pub fn udp(local: u16, out: Out) -> std::io::Result<Link> {
    let s = UdpSocket::bind(("0.0.0.0", local))?;
    s.set_broadcast(true)?;
    let r = s.try_clone()?;
    r.set_read_timeout(Some(Duration::from_millis(100)))?;
    let stop = out.stop.clone();
    let (jobs, rx) = channel();
    let o = out.clone();
    thread::spawn(move || {
        writer(&rx, &o, |d, dest, _| {
            let (h, p) = dest.as_ref().ok_or(ErrorKind::InvalidInput)?;
            s.send_to(d, (h.as_str(), *p)).map(|_| ())
        })
    });
    thread::spawn(move || {
        let mut buf = [0u8; 65536];
        while !out.stopped() {
            if let Ok((n, _)) = r.recv_from(&mut buf) {
                out.data(&buf[..n]);
            }
        }
    });
    Ok(Link { kind: Kind::Udp, jobs, stop })
}

pub fn ping(host: String, out: Out) {
    thread::spawn(move || {
        let ok = std::process::Command::new("ping").args(["-c", "1", "-W", "3", "--", &host]).output().is_ok_and(|o| o.status.success());
        out.send(Msg::Ping(ok));
    });
}

impl Link {
    /// Xếp hàng gửi; lỗi về sau bằng Msg::SendFailed.
    pub fn send(&self, d: Vec<u8>, dest: Dest) {
        let _ = self.jobs.send(Job::Data(d, dest));
    }
    pub fn send_file(&self, f: SendFile) {
        let _ = self.jobs.send(Job::File(f));
    }
    pub fn lines(&self, dtr: bool, rts: bool) {
        if let Kind::Serial(set) = &self.kind {
            set.store(4 | dtr as u8 | (rts as u8) << 1, Ordering::Relaxed);
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        match &self.kind {
            Kind::Tcp(s) => {
                if let Some(c) = s.lock().unwrap().take() {
                    let _ = c.shutdown(Shutdown::Both);
                }
            }
            Kind::Server(c) => {
                for (_, s) in c.lock().unwrap().drain(..) {
                    let _ = s.shutdown(Shutdown::Both);
                }
            }
            Kind::Udp | Kind::Serial(_) => {}
        }
    }
}

/// Card mạng và gateway của tuyến mặc định trong /proc/net/route.
fn gateway(table: &str) -> Option<(String, Ipv4Addr)> {
    let rows = table.lines().skip(1).map(|l| l.split_whitespace().collect::<Vec<_>>());
    let best = rows.filter(|c| c.len() > 7 && c[1] == "00000000" && c[7] == "00000000").min_by_key(|c| c[6].parse::<u32>().unwrap_or(u32::MAX))?;
    Some((best[0].into(), Ipv4Addr::from(u32::from_str_radix(best[2], 16).ok()?.to_ne_bytes())))
}

/// IP, MASK, GW của máy này cho khung Your PC network settings; ưu tiên card đang ra mạng.
pub fn pc_network() -> [String; 3] {
    let gw = gateway(&std::fs::read_to_string("/proc/net/route").unwrap_or_default());
    let mut cards = vec![];
    // SAFETY: danh sách do getifaddrs cấp, chỉ đọc trước freeifaddrs; địa chỉ AF_INET luôn là sockaddr_in.
    unsafe {
        let mut head = std::ptr::null_mut();
        if libc::getifaddrs(&mut head) == 0 {
            let ip = |a: *const libc::sockaddr| Ipv4Addr::from((*a.cast::<libc::sockaddr_in>()).sin_addr.s_addr.to_ne_bytes());
            let mut p = head;
            while let Some(a) = p.as_ref() {
                if !a.ifa_addr.is_null() && !a.ifa_netmask.is_null() && (*a.ifa_addr).sa_family as i32 == libc::AF_INET && a.ifa_flags & libc::IFF_LOOPBACK as u32 == 0 {
                    cards.push((std::ffi::CStr::from_ptr(a.ifa_name).to_string_lossy().into_owned(), ip(a.ifa_addr), ip(a.ifa_netmask)));
                }
                p = a.ifa_next;
            }
            libc::freeifaddrs(head);
        }
    }
    let on = |name: &str| gw.as_ref().is_some_and(|g| g.0 == name);
    match cards.iter().find(|c| on(&c.0)).or(cards.first()) {
        Some((n, ip, mask)) => [ip.to_string(), mask.to_string(), gw.as_ref().filter(|_| on(n)).map_or(String::new(), |g| g.1.to_string())],
        None => Default::default(),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    type Rx = Receiver<(Chan, u32, Msg)>;

    fn out(chan: Chan) -> (Out, Rx) {
        let (tx, rx) = channel();
        (Out { tx, ctx: egui::Context::default(), chan, gen: 1, queued: Default::default(), stop: Default::default() }, rx)
    }
    fn wait(rx: &Rx, mut f: impl FnMut(Msg) -> bool) {
        while !f(rx.recv_timeout(Duration::from_secs(5)).expect("chờ thông báo quá lâu").2) {}
    }
    fn until(what: &str, f: impl Fn() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(5), "{what}");
            thread::sleep(Duration::from_millis(5));
        }
    }
    /// Cổng giả bằng pty: đầu trả về đóng vai board, tên là cổng để chương trình mở.
    pub fn pty() -> (serialport::TTYPort, SerialCfg) {
        use serialport::SerialPort;
        let (mut board, end) = serialport::TTYPort::pair().unwrap();
        board.set_timeout(Duration::from_secs(5)).unwrap();
        let name = end.name().unwrap();
        (board, SerialCfg { name, baud: 9600, bits: 8, parity: "none".into(), flow: "OFF".into(), dtr: false, rts: false })
    }

    #[test]
    fn port_choice() {
        let p = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let usb = p(&["ttyUSB7", "ttyS0"]);
        assert_eq!(choose_port(&usb, ""), "ttyUSB7");
        assert_eq!(choose_port(&usb, "ttyS0"), "ttyUSB7");
        assert_eq!(choose_port(&usb, "ttyUSB99"), "ttyUSB7");
        assert_eq!(choose_port(&p(&["ttyUSB7", "ttyUSB8"]), "ttyUSB8"), "ttyUSB8");
        assert_eq!(choose_port(&usb, "/dev/null"), "/dev/null");
        // chưa cắm mạch thì giữ tên cũ, cắm vào là dùng được ngay
        assert_eq!(choose_port(&p(&["ttyS0"]), "ttyUSB99"), "ttyUSB99");
        assert_eq!(choose_port(&p(&["ttyS0"]), ""), "ttyS0");
        assert_eq!(choose_port(&[], ""), "");
    }

    #[test]
    fn default_gateway() {
        let t = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\n\
                 docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\n\
                 wlan0\t00000000\t0100000A\t0003\t0\t0\t600\t00000000\n\
                 eth0\t00000000\t0102A8C0\t0003\t0\t0\t100\t00000000\n";
        if cfg!(target_endian = "little") {
            assert_eq!(gateway(t), Some(("eth0".into(), Ipv4Addr::new(192, 168, 2, 1))));
        }
        assert_eq!(gateway("Iface\n"), None);
    }

    #[test]
    fn serial_both_ways() {
        let (mut board, cfg) = pty();
        let (o, rx) = out(Chan::Serial);
        let link = open_serial(&cfg, o).unwrap();
        link.send(b"hi".to_vec(), None);
        let mut b = [0; 2];
        board.read_exact(&mut b).unwrap();
        assert_eq!(&b, b"hi");
        board.write_all(b"ok").unwrap();
        let mut got = vec![];
        wait(&rx, |m| {
            if let Msg::Rx(d) = m {
                got.extend(d);
            }
            got == b"ok"
        });
    }

    #[test]
    fn stuck_serial_never_blocks() {
        let (_board, cfg) = pty();
        let (o, _rx) = out(Chan::Serial);
        let t = Instant::now();
        let link = open_serial(&cfg, o).unwrap();
        // không ai đọc ở đầu kia: giống bắt tay RTS/CTS mà CTS không lên
        let (done, abort) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        link.send_file(SendFile { data: vec![b'x'; 1 << 20], double_ff: false, dest: None, done: done.clone(), abort: abort.clone() });
        until("chưa gửi được đoạn nào", || done.load(Ordering::Relaxed) > 0);
        link.send(vec![b'y'; 1 << 20], None);
        link.lines(true, true);
        abort.store(true, Ordering::Relaxed);
        drop(link);
        assert!(t.elapsed() < Duration::from_secs(2));
        assert!(done.load(Ordering::Relaxed) < 1 << 20);
        // đóng rồi thì cổng phải mở lại được ngay
        until("cổng chưa được nhả", || open_serial(&cfg, out(Chan::Serial).0).is_ok());
    }

    #[test]
    fn stuck_tcp_never_blocks() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let (o, rx) = out(Chan::Client);
        let link = connect("127.0.0.1".into(), l.local_addr().unwrap().port(), o);
        let (peer, _) = l.accept().unwrap();
        wait(&rx, |m| matches!(m, Msg::Connected));
        let t = Instant::now();
        link.send(vec![0; 64 << 20], None);
        thread::sleep(Duration::from_millis(200));
        drop(link);
        assert!(t.elapsed() < Duration::from_secs(1));
        drop(peer);
    }

    #[test]
    fn reader_waits_for_ui() {
        let (o, rx) = out(Chan::Udp);
        o.queued.store(QUEUE + 1, Ordering::Relaxed);
        let o2 = o.clone();
        let h = thread::spawn(move || o2.data(b"x"));
        thread::sleep(Duration::from_millis(50));
        assert!(rx.try_recv().is_err(), "hàng đợi đầy thì phải chờ");
        o.stop.store(true, Ordering::Relaxed);
        assert!(!h.join().unwrap(), "đóng phiên thì luồng đọc phải thoát");
    }
}
