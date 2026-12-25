//! Cổng nối tiếp, TCP, UDP chạy ở luồng riêng; báo về giao diện qua kênh.
use std::{
    io::{ErrorKind, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc, Mutex,
    },
    thread,
    time::Duration,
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
}

/// Gửi thông báo về giao diện và đánh thức nó.
#[derive(Clone)]
pub struct Out {
    pub tx: Sender<(Chan, u32, Msg)>,
    pub ctx: egui::Context,
    pub chan: Chan,
    /// Số phiên: thông báo của phiên đã đóng bị bỏ qua.
    pub gen: u32,
}
impl Out {
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send((self.chan, self.gen, m));
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

type Clients = Arc<Mutex<Vec<(SocketAddr, TcpStream)>>>;
type Port = Arc<Mutex<serialport::TTYPort>>;

pub enum Link {
    Tcp(Arc<Mutex<Option<TcpStream>>>, Arc<AtomicBool>),
    Server(Clients, Arc<AtomicBool>),
    Udp(UdpSocket, Arc<AtomicBool>),
    Serial(Port, Arc<AtomicBool>),
}

pub struct SerialCfg {
    pub name: String,
    pub baud: u32,
    pub bits: u8,
    pub parity: String,
    pub flow: String,
}

pub fn serial_ports() -> Vec<String> {
    let mut v: Vec<String> = serialport::available_ports().unwrap_or_default().into_iter().map(|p| p.port_name.trim_start_matches("/dev/").to_owned()).collect();
    // /dev/ttyS* thường là cổng ma: để sau các cổng USB
    v.sort_by_key(|n| (n.starts_with("ttyS"), n.clone()));
    v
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
    let mut rd = p.try_clone_native().map_err(std::io::Error::from)?;
    let _ = p.write_data_terminal_ready(false);
    let stop = Arc::new(AtomicBool::new(false));
    let port = Arc::new(Mutex::new(p));
    let (st, lines) = (stop.clone(), port.clone());
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut last = [false; 4];
        while !st.load(Ordering::Relaxed) {
            match rd.read(&mut buf) {
                Ok(0) => {}
                Ok(n) => out.send(Msg::Rx(buf[..n].to_vec())),
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted | ErrorKind::WouldBlock) => {}
                Err(e) => return out.send(Msg::Failed(e)),
            }
            let mut p = lines.lock().unwrap();
            let now = [
                p.read_carrier_detect().unwrap_or(false),
                p.read_ring_indicator().unwrap_or(false),
                p.read_data_set_ready().unwrap_or(false),
                p.read_clear_to_send().unwrap_or(false),
            ];
            drop(p);
            if now != last {
                last = now;
                out.send(Msg::Lines(now));
            }
        }
    });
    Ok(Link::Serial(port, stop))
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
    let slot = Arc::new(Mutex::new(None));
    let stop = Arc::new(AtomicBool::new(false));
    let (s2, st) = (slot.clone(), stop.clone());
    thread::spawn(move || {
        let res = (host.as_str(), port).to_socket_addrs().and_then(|mut a| a.next().ok_or_else(|| ErrorKind::AddrNotAvailable.into())).and_then(|a| TcpStream::connect_timeout(&a, Duration::from_secs(20)));
        let mut c = match res {
            Ok(c) => c,
            Err(e) => return out.send(Msg::Failed(e)),
        };
        if st.load(Ordering::Relaxed) {
            return;
        }
        match c.try_clone() {
            Ok(k) => *s2.lock().unwrap() = Some(k),
            Err(e) => return out.send(Msg::Failed(e)),
        }
        out.send(Msg::Connected);
        let mut buf = [0u8; 8192];
        loop {
            match c.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => out.send(Msg::Rx(buf[..n].to_vec())),
            }
        }
        out.send(Msg::Closed);
    });
    Link::Tcp(slot, stop)
}

pub fn listen(port: u16, out: Out) -> std::io::Result<Link> {
    let l = TcpListener::bind(("0.0.0.0", port))?;
    l.set_nonblocking(true)?;
    let clients: Clients = Default::default();
    let stop = Arc::new(AtomicBool::new(false));
    let (cl, st) = (clients.clone(), stop.clone());
    thread::spawn(move || {
        while !st.load(Ordering::Relaxed) {
            let Ok((mut c, addr)) = l.accept() else {
                thread::sleep(Duration::from_millis(30));
                continue;
            };
            let Ok(k) = c.set_nonblocking(false).and_then(|_| c.try_clone()) else { continue };
            cl.lock().unwrap().push((addr, k));
            out.send(Msg::ClientIn(addr));
            let (cl, out) = (cl.clone(), out.clone());
            thread::spawn(move || {
                let mut buf = [0u8; 8192];
                while let Ok(n) = c.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    out.send(Msg::Rx(buf[..n].to_vec()));
                }
                cl.lock().unwrap().retain(|x| x.0 != addr);
                out.send(Msg::ClientOut(addr));
            });
        }
    });
    Ok(Link::Server(clients, stop))
}

pub fn udp(local: u16, out: Out) -> std::io::Result<Link> {
    let s = UdpSocket::bind(("0.0.0.0", local))?;
    s.set_broadcast(true)?;
    let r = s.try_clone()?;
    r.set_read_timeout(Some(Duration::from_millis(100)))?;
    let stop = Arc::new(AtomicBool::new(false));
    let st = stop.clone();
    thread::spawn(move || {
        let mut buf = [0u8; 65536];
        while !st.load(Ordering::Relaxed) {
            if let Ok((n, _)) = r.recv_from(&mut buf) {
                out.send(Msg::Rx(buf[..n].to_vec()));
            }
        }
    });
    Ok(Link::Udp(s, stop))
}

pub fn ping(host: String, out: Out) {
    thread::spawn(move || {
        let ok = std::process::Command::new("ping").args(["-c", "1", "-W", "3", "--", &host]).output().is_ok_and(|o| o.status.success());
        out.send(Msg::Ping(ok));
    });
}

impl Link {
    /// dest chỉ dùng cho UDP.
    pub fn send(&self, d: &[u8], dest: Option<(String, u16)>) -> std::io::Result<()> {
        match self {
            Link::Tcp(s, _) => match s.lock().unwrap().as_mut() {
                Some(c) => c.write_all(d),
                None => Err(ErrorKind::NotConnected.into()),
            },
            Link::Server(c, _) => {
                for (_, s) in c.lock().unwrap().iter_mut() {
                    let _ = s.write_all(d);
                }
                Ok(())
            }
            Link::Udp(s, _) => {
                let (h, p) = dest.ok_or(ErrorKind::InvalidInput)?;
                s.send_to(d, (h.as_str(), p)).map(|_| ())
            }
            Link::Serial(p, _) => {
                let mut rest = d;
                while !rest.is_empty() {
                    match p.lock().unwrap().write(rest) {
                        Ok(n) => rest = &rest[n..],
                        Err(e) if e.kind() == ErrorKind::TimedOut => {}
                        Err(e) => return Err(e),
                    }
                }
                Ok(())
            }
        }
    }
    pub fn lines(&self, dtr: bool, rts: bool) {
        if let Link::Serial(p, _) = self {
            use serialport::SerialPort;
            let mut p = p.lock().unwrap();
            let _ = p.write_data_terminal_ready(dtr);
            let _ = p.write_request_to_send(rts);
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        match self {
            Link::Tcp(s, st) => {
                st.store(true, Ordering::Relaxed);
                if let Some(c) = s.lock().unwrap().take() {
                    let _ = c.shutdown(Shutdown::Both);
                }
            }
            Link::Server(c, st) => {
                st.store(true, Ordering::Relaxed);
                for (_, s) in c.lock().unwrap().drain(..) {
                    let _ = s.shutdown(Shutdown::Both);
                }
            }
            Link::Udp(_, st) | Link::Serial(_, st) => st.store(true, Ordering::Relaxed),
        }
    }
}
