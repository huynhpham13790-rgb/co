//! Hercules SETUP utility cho Linux: cùng tab, cùng nút, cùng thông báo với bản 3.2.8 của HW group.
mod codec;
mod net;

use codec::{Eol, Nvt, Opt, Piece, Special};
use egui::{pos2, vec2, Color32, Key, Modifiers, Rect};
use net::{Chan, Link, Msg, Out, SerialCfg};
use std::{
    collections::HashMap,
    fs::File,
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc,
    },
};
use winkit::{assets, message_box, Answer, Ev, Form, MenuItem, MenuState, MsgBox, MsgIcon, Skin};

const GREEN: Color32 = Color32::from_rgb(0, 128, 0);
const RED: Color32 = Color32::from_rgb(255, 0, 0);
const PINK: Color32 = Color32::from_rgb(255, 0, 255);
const GRAY: Color32 = Color32::from_rgb(192, 192, 192);
const BLACK: Color32 = Color32::BLACK;

/// Các control thuộc về một kiểu kết nối.
struct Spec {
    chan: Chan,
    page: usize,
    rx: &'static str,
    tx: &'static str,
    open: &'static str,
    labels: [&'static str; 2],
    prefix: &'static str,
    /// Bị khóa khi đang mở.
    locked: &'static [&'static str],
    /// panel, bytes, tên file
    log: [&'static str; 3],
    /// panel, tên file, bộ đếm, thanh tiến trình
    file: Option<[&'static str; 4]>,
}

const SPECS: [Spec; 5] = [
    Spec {
        chan: Chan::Serial,
        page: 1,
        rx: "SerialRichEdit",
        tx: "SerialRichEdit",
        open: "SerialOpenCloseBitBtn",
        labels: ["Open", "Close"],
        prefix: "SerialSend",
        locked: &["ComPortNameComboBox", "ComPortBaudComboBox", "ComPortDataSizeComboBox", "ComPortParityComboBox", "ComPortHandshakeComboBox", "HWgFWUpdateButton"],
        log: ["LogFilePanel", "Label22", "Label23"],
        file: Some(["Panel2", "Label31", "Label30", "ProgressBar1"]),
    },
    Spec {
        chan: Chan::Client,
        page: 2,
        rx: "TCPClientRichEdit",
        tx: "TCPClientRichEdit",
        open: "TCPClientConnectDisconnectBitBtn",
        labels: ["&Connect", "Disconnect"],
        prefix: "TCPClientSend",
        locked: &["TCPClientIPAddressEdit", "TCPClientIPAddressEditLabel", "TCPClientPortEdit", "TCPClientPortEditLabel"],
        log: ["Panel4", "Label27", "Label28"],
        file: Some(["TCPSendFilePanel", "TCPSendFileNameLabel", "TCPSendFileCountLabel", "TCPSendFileProgressBar"]),
    },
    Spec {
        chan: Chan::Server,
        page: 3,
        rx: "TCPServerRecievedRichEdit",
        tx: "TCPServerSentRichEdit",
        open: "TCPServerListenCloseBitBtn",
        labels: ["&Listen", "&Close"],
        prefix: "TCPServerSend",
        locked: &["TCPServerPortEdit", "TCPServerPortEditLabel"],
        log: ["Panel5", "Label29", "Label37"],
        file: None,
    },
    Spec {
        chan: Chan::Udp,
        page: 4,
        rx: "UDPServerRecievedRichEdit",
        tx: "UDPServerSentRichEdit",
        open: "UDPServerOpenCloseBitBtn",
        labels: ["Listen", "Close"],
        prefix: "UDPServerSend",
        locked: &["UDPServerLocalPortEdit", "UDPServerLocalPortEditLabel"],
        log: ["Panel6", "Label38", "Label39"],
        file: None,
    },
    Spec {
        chan: Chan::Test,
        page: 5,
        rx: "TestRecievedRichEdit",
        tx: "TestSentRichEdit",
        open: "TestConnectDisconnectBitBtn",
        labels: ["Connect", "Disconnect"],
        prefix: "TestSend",
        locked: &["TestIPAddressEdit", "TestIPAddressEditLabel", "TestPortEdit", "TestPortEditLabel"],
        log: ["Panel7", "Label40", "Label41"],
        file: None,
    },
];
const STATUS: &str = "TCPServerStatusRichEdit";

struct Sending {
    done: Arc<AtomicUsize>,
    total: usize,
    abort: Arc<AtomicBool>,
}

#[derive(Default)]
struct Conn {
    link: Option<Arc<Link>>,
    gen: u32,
    nvt: Nvt,
    log: Option<File>,
    log_path: Option<PathBuf>,
    log_bytes: usize,
    sent_file: Option<PathBuf>,
    sending: Option<Sending>,
    clients: usize,
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct Cfg {
    text: HashMap<String, String>,
    check: HashMap<String, bool>,
    opt: HashMap<String, Opt>,
    hide_license: bool,
    max_kb: Option<usize>,
}

struct App {
    form: Form,
    cfg: Cfg,
    conns: Vec<Conn>,
    opts: HashMap<String, Opt>,
    hidden: HashMap<String, bool>,
    tx: Sender<(Chan, u32, Msg)>,
    rx: Receiver<(Chan, u32, Msg)>,
    menu: MenuState,
    menu_for: String,
    msg: Option<MsgBox>,
    license: Option<Form>,
    props: Option<Form>,
    broadcast: Option<Vec<u8>>,
}

fn text_asset(name: &str, fallback: &str) -> String {
    std::fs::read_to_string(assets::data_dir().join("text").join(name)).unwrap_or_else(|_| fallback.into())
}
const LICENSE_NOTE: &str = "Hercules SETUP utility is FreeWare by HW group: www.HW-group.com\n\nThis is an independent Linux re-implementation of its user interface.\nRun stm32-setup with your own copy of the installer to show the original text here.\n";

/// Mã lỗi Winsock tương ứng, vì bản gốc in ra số này.
fn winsock(e: &std::io::Error) -> i32 {
    match e.raw_os_error() {
        Some(libc::ECONNREFUSED) => 10061,
        Some(libc::EHOSTUNREACH) => 10065,
        Some(libc::ENETUNREACH) => 10051,
        Some(libc::ECONNRESET) => 10054,
        Some(libc::EADDRINUSE) => 10048,
        Some(libc::EACCES) => 10013,
        Some(n) => n,
        None => 11001,
    }
}

fn clock() -> String {
    // SAFETY: localtime_r chỉ ghi vào biến tm cục bộ.
    let tm = unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    let h = tm.tm_hour;
    format!("{}:{:02}:{:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, tm.tm_min, tm.tm_sec, if h < 12 { "AM" } else { "PM" })
}

impl App {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let cfg: Cfg = assets::load_config("hercules.json");
        let mut form = Form::new(include_str!("../layout/main.json"), Skin::Classic, "hercules");
        form.memo_font = egui::FontId::proportional(13.0);
        form.ctl("ComPortNameComboBox").editable = true;
        form.ctl("Image2").glyph = Some("logo".into());
        form.ctl(STATUS).font = 10.0;
        for l in ["VersionLabel", "VersionNumber"] {
            form.s(l).color = Some(Color32::from_rgb(0, 0, 160));
        }
        let ports = net::serial_ports();
        form.items("ComPortNameComboBox", ports, 0);
        for (k, v) in &cfg.text {
            if let Some(s) = form.st.get_mut(k) {
                if let Some(i) = s.items.iter().position(|x| x == v) {
                    s.sel = Some(i);
                } else if !s.items.is_empty() && k != "ComPortNameComboBox" {
                    continue;
                }
                s.text = v.clone();
            }
        }
        for (k, v) in &cfg.check {
            if let Some(s) = form.st.get_mut(k) {
                s.checked = *v;
            }
        }
        form.set("StatusLabel", "0 devices were found");
        form.log("RichEdit8", &text_asset("hercules_help.txt", LICENSE_NOTE), BLACK);
        let mut opts = HashMap::new();
        for s in &SPECS {
            for m in [s.rx, s.tx] {
                opts.insert(m.to_string(), cfg.opt.get(m).cloned().unwrap_or_default());
            }
        }
        for m in ["RichEdit8", STATUS] {
            form.s(m).wrap = m == "RichEdit8";
        }
        for (m, o) in &opts {
            form.s(m).wrap = o.wrap;
        }
        let (tx, rx) = channel();
        let mut app = App {
            form,
            conns: (0..5).map(|_| Conn::default()).collect(),
            opts,
            hidden: HashMap::new(),
            tx,
            rx,
            menu: MenuState::default(),
            menu_for: String::new(),
            msg: None,
            license: None,
            props: None,
            broadcast: None,
            cfg,
        };
        if !app.cfg.hide_license {
            app.show_license();
        }
        app
    }

    fn show_license(&mut self) {
        let mut f = Form::new(include_str!("../layout/license.json"), Skin::Classic, "hercules");
        f.memo_font = egui::FontId::proportional(13.0);
        f.s("RichEdit1").wrap = true;
        f.log("RichEdit1", &text_asset("hercules_license.txt", LICENSE_NOTE), BLACK);
        f.check("NeverShowCheckBox", self.cfg.hide_license);
        self.license = Some(f);
    }

    fn idx(chan: Chan) -> usize {
        SPECS.iter().position(|s| s.chan == chan).unwrap()
    }
    fn error(&mut self, title: &str, text: impl Into<String>) {
        self.msg = Some(MsgBox::new(MsgIcon::Error, title, text));
    }
    fn unsupported(&mut self) {
        self.msg = Some(MsgBox::new(
            MsgIcon::Info,
            "Hercules",
            "Chức năng này chỉ dùng với bộ chuyển đổi Ethernet của HW group nên bản Linux chưa hỗ trợ.\nCác tab Serial, TCP Client, TCP Server và UDP dùng bình thường.",
        ));
    }

    fn show_bytes(&mut self, memo: &str, data: &[u8], col: Color32) {
        if self.hidden.get(memo).copied().unwrap_or(false) {
            return;
        }
        let o = self.opts[memo].clone();
        for p in codec::render(data, &o) {
            match p {
                Piece::Text(t) => self.form.log(memo, &t, col),
                Piece::Ctrl(t) => self.form.log(memo, &t, GRAY),
                Piece::Back => self.form.log_back(memo),
            }
        }
        if let Some(kb) = self.cfg.max_kb {
            if self.form.log_text(memo).len() > kb * 1024 {
                self.form.clear_log(memo);
                self.form.log(memo, "The oldest data was removed. Continue...\n", GREEN);
            }
        }
    }
    /// Dòng trạng thái: luôn bắt đầu ở đầu dòng.
    fn note(&mut self, memo: &str, t: &str, col: Color32) {
        let cur = self.form.log_text(memo);
        let nl = if cur.is_empty() || cur.ends_with('\n') { "" } else { "\n" };
        self.form.log(memo, &format!("{nl}{t}\n"), col);
    }

    fn set_open(&mut self, i: usize, on: bool) {
        let s = &SPECS[i];
        self.form.set(s.open, s.labels[on as usize]);
        self.form.ctl(s.open).glyph = Some(if on { "close".into() } else { s.open.to_string() });
        for l in s.locked {
            self.form.enable(l, !on);
        }
        self.enable_send(i, on && !matches!(s.chan, Chan::Client | Chan::Test));
        if s.chan == Chan::Serial {
            for c in ["DTRCheck", "RTSCheck"] {
                self.form.enable(c, on);
            }
            if !on {
                self.set_lines([false; 4]);
            }
        }
    }
    fn enable_send(&mut self, i: usize, on: bool) {
        let s = &SPECS[i];
        for n in ["Button", "Button1", "Button2", "Button3"] {
            let id = format!("{}{n}", s.prefix);
            if self.form.st.contains_key(&id) {
                self.form.enable(&id, on);
            }
        }
        if s.chan == Chan::Udp {
            let has = self.broadcast.is_some();
            self.form.enable("UDPBroadcastSendButton", on && has);
        }
        for id in match s.chan {
            Chan::Client => ["TCPClientAutEdit", "TCPClientAutEditLabel", "TCPClientTEAStartBitBtn"].as_slice(),
            Chan::Test => &["TestAutEdit", "TestAutEditLabel", "TestTEAStartSpeedButton"],
            _ => &[],
        } {
            self.form.enable(id, on);
        }
    }
    fn set_lines(&mut self, v: [bool; 4]) {
        for (n, on) in ["RLSD", "RI", "DSR", "CTS"].iter().zip(v) {
            self.form.show_ctl(&format!("{n}on"), on);
            self.form.show_ctl(&format!("{n}off"), !on);
        }
    }

    fn port(&mut self, id: &str) -> Option<u16> {
        let r = self.form.text(id).trim().parse().ok();
        if r.is_none() {
            self.error("Error", format!("'{}' is not a valid integer value", self.form.text(id)));
        }
        r
    }

    fn toggle(&mut self, i: usize, ctx: &egui::Context) {
        let s = &SPECS[i];
        if self.conns[i].link.is_some() {
            self.close(i, true);
            return;
        }
        self.conns[i].gen += 1;
        self.conns[i].nvt = Nvt::default();
        let out = Out { tx: self.tx.clone(), ctx: ctx.clone(), chan: s.chan, gen: self.conns[i].gen };
        let link = match s.chan {
            Chan::Serial => {
                let cfg = SerialCfg {
                    name: self.form.text("ComPortNameComboBox").trim().into(),
                    baud: self.form.text("ComPortBaudComboBox").parse().unwrap_or(9600),
                    bits: self.form.text("ComPortDataSizeComboBox").parse().unwrap_or(8),
                    parity: self.form.text("ComPortParityComboBox").into(),
                    flow: self.form.text("ComPortHandshakeComboBox").into(),
                };
                let r = if cfg.name.is_empty() { Err(std::io::ErrorKind::NotFound.into()) } else { net::open_serial(&cfg, out) };
                match r {
                    Ok(l) => {
                        self.note(s.rx, &format!("Serial port {} opened", cfg.name), GREEN);
                        l
                    }
                    Err(e) => {
                        self.note(s.rx, &format!("Serial port {} opening error", cfg.name), RED);
                        if e.kind() == std::io::ErrorKind::PermissionDenied {
                            self.error("Hercules", "Linux không cho mở cổng này. Chạy lệnh sau rồi đăng xuất và đăng nhập lại:\n\nsudo usermod -aG dialout $USER");
                        }
                        return;
                    }
                }
            }
            Chan::Client | Chan::Test => {
                let (h, p) = if s.chan == Chan::Client { ("TCPClientIPAddressEdit", "TCPClientPortEdit") } else { ("TestIPAddressEdit", "TestPortEdit") };
                let Some(port) = self.port(p) else { return };
                let host = self.form.text(h).trim().to_string();
                self.note(s.rx, &format!("Connecting to {host} ..."), GREEN);
                net::connect(host, port, out)
            }
            Chan::Server => {
                let Some(port) = self.port("TCPServerPortEdit") else { return };
                match net::listen(port, out) {
                    Ok(l) => l,
                    Err(e) => return self.error("Error", format!("TCP Server listen failed!\n\n{e}")),
                }
            }
            Chan::Udp => {
                let Some(port) = self.port("UDPServerLocalPortEdit") else { return };
                match net::udp(port, out) {
                    Ok(l) => {
                        self.note(s.rx, "UDP socket created", GREEN);
                        l
                    }
                    Err(e) => return self.error("Error", format!("Error bind socket\n\n{e}")),
                }
            }
        };
        self.conns[i].link = Some(Arc::new(link));
        self.set_open(i, true);
        if s.chan == Chan::Serial {
            self.serial_lines();
        }
    }

    fn close(&mut self, i: usize, by_user: bool) {
        let s = &SPECS[i];
        self.conns[i].link = None;
        self.conns[i].gen += 1;
        if let Some(f) = self.conns[i].sending.take() {
            f.abort.store(true, Ordering::Relaxed);
        }
        self.set_open(i, false);
        match s.chan {
            Chan::Serial => {
                let n = self.form.text("ComPortNameComboBox").to_string();
                self.note(s.rx, &format!("Serial port {n} closed"), GREEN);
            }
            Chan::Client | Chan::Test if by_user => self.note(s.rx, "Connection closed", GREEN),
            Chan::Server => {
                self.conns[i].clients = 0;
                self.form.set("TCPServerClientsCountLabel", "0");
                self.note(STATUS, &format!("{}:  All connections closed", clock()), GREEN);
            }
            Chan::Udp => self.note(s.rx, "UDP socket deleted", GREEN),
            _ => {}
        }
    }

    fn serial_lines(&mut self) {
        let mode = self.form.text("ComPortModeComboBox").to_string();
        if mode == "Data" || mode == "Setup" {
            self.form.check("DTRCheck", mode == "Data");
        }
        if let Some(l) = &self.conns[0].link {
            // khi bắt tay RTS/CTS thì driver giữ chân RTS
            let rts = self.form.checked("RTSCheck") || self.form.text("ComPortHandshakeComboBox") == "RTS/CTS";
            l.lines(self.form.checked("DTRCheck"), rts);
        }
    }

    fn udp_dest(&self) -> Option<(String, u16)> {
        Some((self.form.text("UDPServerIPAddressEdit").trim().into(), self.form.text("UDPServerModulePortEdit").trim().parse().ok()?))
    }

    /// Gửi dữ liệu; show = có hiện trong cửa sổ hay không.
    fn send(&mut self, i: usize, d: &[u8], show: bool) {
        let s = &SPECS[i];
        let Some(l) = self.conns[i].link.clone() else { return };
        if show {
            let col = if s.rx == s.tx { PINK } else { BLACK };
            self.show_bytes(s.tx, d, col);
        }
        let mut data = d.to_vec();
        if self.opts[s.tx].double_ff {
            data = d.iter().flat_map(|&b| if b == 0xff { vec![b, b] } else { vec![b] }).collect();
        }
        if let Err(e) = l.send(&data, self.udp_dest()) {
            self.note(s.rx, &format!("TCP connection error :{}", winsock(&e)), RED);
        }
    }

    fn send_macro(&mut self, i: usize, n: &str) {
        let p = SPECS[i].prefix;
        if !self.form.st.get(&format!("{p}Button{n}")).is_some_and(|b| b.enabled) {
            return;
        }
        let t = self.form.text(&format!("{p}Edit{n}")).to_string();
        let r = if self.form.checked(&format!("{p}CheckBox{n}")) { codec::parse_hex(&t) } else { codec::parse_macro(&t) };
        match r {
            Ok(d) if d.is_empty() => {}
            Ok(d) => self.send(i, &d, true),
            Err(e) => self.error(e.0, e.1),
        }
    }

    fn received(&mut self, i: usize, raw: Vec<u8>) {
        let s = &SPECS[i];
        let tcp = matches!(s.chan, Chan::Client | Chan::Server | Chan::Test);
        let off = s.chan == Chan::Client && self.form.checked("TestWithNVTCheckBox");
        let d = if tcp && self.opts[s.rx].nvt && !off { self.conns[i].nvt.feed(&raw) } else { raw };
        if d.is_empty() {
            return;
        }
        if let Some(f) = &mut self.conns[i].log {
            if f.write_all(&d).is_ok() {
                self.conns[i].log_bytes += d.len();
                let t = format!("{} bytes", self.conns[i].log_bytes);
                self.form.set(s.log[1], t);
            }
        }
        self.show_bytes(s.rx, &d, BLACK);
        let f = |a: &App, id: &str| a.form.checked(id);
        match s.chan {
            Chan::Client if f(self, "RedirectC2UDPCheckBox") => self.send(3, &d, true),
            Chan::Server => {
                let b = *d.last().unwrap();
                self.form.set("TCPServerDecodeHexEdit", format!("{b:02X}"));
                self.form.set("TCPServerDecodeDecimalEdit", b.to_string());
                if f(self, "TCPServerEchoCheckBox") {
                    self.send(2, &d, true);
                }
                if f(self, "RedirectS2UDPCheckBox") {
                    self.send(3, &d, true);
                }
            }
            Chan::Udp => {
                if f(self, "UDPServerEchoCheckBox") {
                    self.send(3, &d, true);
                }
                if f(self, "TCPServerRedirectCheckBox") {
                    self.send(2, &d, true);
                }
                if f(self, "TCPClientRedirectCheckBox") {
                    self.send(1, &d, true);
                }
            }
            _ => {}
        }
    }

    fn pump(&mut self) {
        while let Ok((chan, gen, m)) = self.rx.try_recv() {
            let i = Self::idx(chan);
            let s = &SPECS[i];
            if let Msg::Ping(ok) = m {
                self.note(s.rx, if ok { "Received ICMP ECHO REPLY" } else { "Ping timeout" }, if ok { GREEN } else { RED });
                continue;
            }
            if gen != self.conns[i].gen {
                continue;
            }
            match m {
                Msg::Rx(d) => self.received(i, d),
                Msg::Connected => {
                    let h = self.form.text(if s.chan == Chan::Client { "TCPClientIPAddressEdit" } else { "TestIPAddressEdit" }).to_string();
                    self.note(s.rx, &format!("Connected to {h}"), GREEN);
                    self.enable_send(i, true);
                }
                Msg::Closed => self.close(i, true),
                Msg::Failed(e) => {
                    if chan != Chan::Serial {
                        let t = if e.kind() == std::io::ErrorKind::TimedOut { "TCP connection timeout".into() } else { format!("TCP connection error :{}", winsock(&e)) };
                        self.note(s.rx, &t, RED);
                    }
                    self.close(i, false);
                }
                Msg::ClientIn(a) | Msg::ClientOut(a) => {
                    let inn = matches!(m, Msg::ClientIn(_));
                    let c = &mut self.conns[i].clients;
                    *c = if inn { *c + 1 } else { c.saturating_sub(1) };
                    let n = c.to_string();
                    self.form.set("TCPServerClientsCountLabel", n);
                    self.note(STATUS, &format!("{}:  {} Client {}", clock(), a.ip(), if inn { "connected" } else { "closed connection" }), GREEN);
                }
                Msg::Lines(v) => self.set_lines(v),
                Msg::Ping(_) => {}
            }
        }
        for (i, s) in SPECS.iter().enumerate() {
            let Some(f) = &self.conns[i].sending else { continue };
            let done = f.done.load(Ordering::Relaxed);
            let (total, end) = (f.total, done >= f.total || f.abort.load(Ordering::Relaxed));
            if let Some([panel, _, count, bar]) = s.file {
                self.form.show_ctl(panel, !end);
                self.form.set(count, format!("{done}/{total}"));
                self.form.s(bar).progress = done as f32 / total.max(1) as f32;
            }
            if end {
                self.conns[i].sending = None;
            }
        }
    }

    fn send_file(&mut self, i: usize, path: PathBuf, ctx: &egui::Context) {
        let s = &SPECS[i];
        let Some(link) = self.conns[i].link.clone() else {
            let t = if s.chan == Chan::Serial { "Serial port was closed. File not send" } else { "TCP Conection was closed. File not send" };
            return self.error("Send file", t);
        };
        let Ok(data) = std::fs::read(&path) else {
            return self.error("Send File...", format!("Can't open file '{}'", path.display()));
        };
        let (done, abort) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        if let Some([_, name, ..]) = s.file {
            self.form.set(name, path.file_name().unwrap_or_default().to_string_lossy());
        }
        self.conns[i].sending = Some(Sending { done: done.clone(), total: data.len(), abort: abort.clone() });
        self.conns[i].sent_file = Some(path);
        let (dest, ff, ctx) = (self.udp_dest(), self.opts[s.tx].double_ff, ctx.clone());
        std::thread::spawn(move || {
            for ch in data.chunks(512) {
                let buf: Vec<u8> = ch.iter().flat_map(|&b| if ff && b == 0xff { vec![b, b] } else { vec![b] }).collect();
                if abort.load(Ordering::Relaxed) || link.send(&buf, dest.clone()).is_err() {
                    abort.store(true, Ordering::Relaxed);
                    break;
                }
                done.fetch_add(ch.len(), Ordering::Relaxed);
                ctx.request_repaint();
            }
            ctx.request_repaint();
        });
    }

    fn memo_menu(&self, memo: &str) -> Vec<MenuItem> {
        if memo == "page" {
            return vec![
                MenuItem::new("clear_all", "Clear All Windows"),
                MenuItem::sep(),
                MenuItem::new("defaults", "Set Default Settings an (Clear Windows Register)"),
                MenuItem::new("props", "Properties..."),
            ];
        }
        if memo == STATUS {
            return vec![MenuItem::new("clear", "Clear Status Window")];
        }
        if !self.opts.contains_key(memo) {
            return vec![MenuItem::new("copy", "Copy to Clipboard\tCtrl+C")];
        }
        let o = &self.opts[memo];
        let c = &self.conns[self.conn_of(memo)];
        let text = o.special == Special::Text;
        let sp = |id: &str, l: &str, v: Special| MenuItem::new(id, l).check(o.special == v);
        let eol = |id: &str, l: &str, v: Eol| MenuItem::new(id, l).check(o.eol == v);
        vec![
            MenuItem::new("hex", "&HEX Enable").check(o.hex).on(!text),
            MenuItem::new("crlf", "&CR/LF Enable").check(o.crlf).on(text),
            MenuItem::new("echo", "&Local Echo").check(o.echo),
            MenuItem::new("deol", "&Delete EOL").check(true).on(false),
            MenuItem::new("nvt", "&NVT Enable").check(o.nvt),
            MenuItem::sep(),
            MenuItem::sub(
                "&Special Chars",
                vec![
                    sp("sp0", "&ASCII Names", Special::Names),
                    sp("sp1", "&Dots", Special::Dots),
                    sp("sp2", "&Hexadecimal", Special::Hex),
                    sp("sp3", "&Decimal", Special::Dec),
                    MenuItem::sep(),
                    sp("sp4", "&Text Mode", Special::Text),
                ],
            ),
            MenuItem::sub("&Transmit EOL", vec![eol("eol0", "&CRLF (DOS/Windows)", Eol::CrLf), eol("eol1", "&LF (Unix)", Eol::Lf), eol("eol2", "C&R (Mac)", Eol::Cr)]),
            MenuItem::new("wrap", "&Word-Wrap Enable").check(o.wrap),
            MenuItem::sep(),
            MenuItem::sub(
                "Log to &File",
                vec![
                    MenuItem::new("log", "&Log Enable\tCtrl+L").check(c.log.is_some()).on(c.log_path.is_some()),
                    MenuItem::new("logover", "&Overwrite LOG File").check(o.log_over).on(c.log_path.is_some() && c.log.is_none()),
                    MenuItem::new("logfile", "Log &File..."),
                ],
            ),
            MenuItem::sub(
                "Send &File",
                vec![
                    MenuItem::new("sendfile", "&Send File...\tCtrl+O"),
                    MenuItem::new("sendagain", "Send File A&gain\tCtrl+S").on(c.sent_file.is_some()),
                    MenuItem::new("abort", "&Abort\tCtrl+Q"),
                    MenuItem::new("ff", "&Double \"FF\" Enable").check(o.double_ff),
                    MenuItem::sep(),
                    MenuItem::new("testfile", "&Test File Generator..."),
                ],
            ),
            MenuItem::new("hide", "Hide Recieved Data\tCtrl+H").check(self.hidden.get(memo).copied().unwrap_or(false)),
            MenuItem::sep(),
            MenuItem::new("copy", "Co&py to Clipboard\tCtrl+C"),
            MenuItem::new("paste", "Send Cl&ipboard As Text (max. 1024 Bytes)\tCtrl+V"),
            MenuItem::sep(),
            MenuItem::new("clear", "Clea&r Window"),
        ]
    }
    fn conn_of(&self, memo: &str) -> usize {
        SPECS.iter().position(|s| s.rx == memo || s.tx == memo).unwrap_or(0)
    }

    fn command(&mut self, memo: &str, id: &str, ctx: &egui::Context) {
        let i = self.conn_of(memo);
        match id {
            "clear_all" => {
                let all: Vec<String> = self.opts.keys().cloned().chain([STATUS.to_string()]).collect();
                all.iter().for_each(|m| self.form.clear_log(m));
            }
            "defaults" => self.msg = Some(MsgBox::ask("Hercules", "Delete register records and exit program?", "defaults")),
            "props" => {
                let mut f = Form::new(include_str!("../layout/properties.json"), Skin::Classic, "hercules/props");
                if let Some(k) = self.cfg.max_kb {
                    f.set("WindowMaxLengthCSpinEdit", k.to_string());
                }
                self.props = Some(f);
            }
            "clear" => self.form.clear_log(memo),
            "copy" => ctx.copy_text(self.form.log_text(memo)),
            "paste" => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
            "hide" => {
                let h = self.hidden.entry(memo.into()).or_default();
                *h = !*h;
            }
            "abort" => {
                if let Some(f) = &self.conns[i].sending {
                    f.abort.store(true, Ordering::Relaxed);
                }
            }
            "sendfile" => {
                if let Some(p) = rfd::FileDialog::new().set_title("Send File...").pick_file() {
                    self.send_file(i, p, ctx);
                }
            }
            "sendagain" => {
                if let Some(p) = self.conns[i].sent_file.clone() {
                    self.send_file(i, p, ctx);
                }
            }
            "logfile" => {
                if let Some(p) = rfd::FileDialog::new().set_title("Log File...").add_filter("Log files (*.log)", &["log"]).set_file_name("hercules.log").save_file() {
                    self.form.set(SPECS[i].log[2], format!("Logfile: {}", p.file_name().unwrap_or_default().to_string_lossy()));
                    self.conns[i].log_path = Some(p);
                    self.conns[i].log = None;
                    self.command(memo, "log", ctx);
                }
            }
            "log" => {
                if self.conns[i].log.take().is_none() {
                    let Some(p) = self.conns[i].log_path.clone() else { return };
                    let over = self.opts[memo].log_over;
                    match File::options().create(true).write(true).append(!over).truncate(over).open(&p) {
                        Ok(f) => self.conns[i].log = Some(f),
                        Err(_) => return self.error("Log to File...", "Log file can not open"),
                    }
                    self.conns[i].log_bytes = 0;
                    self.form.set(SPECS[i].log[1], "0 bytes");
                }
                let on = self.conns[i].log.is_some();
                self.form.show_ctl(SPECS[i].log[0], on);
            }
            "testfile" => {
                if let Some(p) = rfd::FileDialog::new().set_title("Test file").add_filter("Test file (*.tst)", &["tst"]).set_file_name("test.tst").save_file() {
                    let d: Vec<u8> = (0..=255u8).cycle().take(64 * 1024).collect();
                    if std::fs::write(&p, d).is_err() {
                        self.error("Test file", format!("Can't create file '{}'", p.display()));
                    }
                }
            }
            _ => {
                let Some(o) = self.opts.get_mut(memo) else { return };
                match id {
                    "hex" => o.hex = !o.hex,
                    "crlf" => o.crlf = !o.crlf,
                    "echo" => o.echo = !o.echo,
                    "nvt" => o.nvt = !o.nvt,
                    "wrap" => o.wrap = !o.wrap,
                    "ff" => o.double_ff = !o.double_ff,
                    "logover" => o.log_over = !o.log_over,
                    "sp0" => o.special = Special::Names,
                    "sp1" => o.special = Special::Dots,
                    "sp2" => o.special = Special::Hex,
                    "sp3" => o.special = Special::Dec,
                    "sp4" => o.special = Special::Text,
                    "eol0" => o.eol = Eol::CrLf,
                    "eol1" => o.eol = Eol::Lf,
                    "eol2" => o.eol = Eol::Cr,
                    _ => {}
                }
                let w = o.wrap;
                self.form.s(memo).wrap = w;
            }
        }
    }

    /// Gõ phím khi con trỏ nằm trong cửa sổ terminal: gửi ngay từng ký tự.
    fn typing(&mut self, memo: &str, ctx: &egui::Context) {
        if !self.opts.contains_key(memo) {
            return;
        }
        let i = self.conn_of(memo);
        let mut out: Vec<u8> = vec![];
        let mut cmds = vec![];
        for e in ctx.input(|k| k.events.clone()) {
            match e {
                egui::Event::Text(t) => out.extend(t.chars().map(codec::to_ansi)),
                egui::Event::Paste(t) => out.extend(t.chars().map(codec::to_ansi).take(1024)),
                egui::Event::Copy => {}
                egui::Event::Key { key, pressed: true, modifiers, .. } if modifiers.command => match key {
                    Key::H => cmds.push("hide"),
                    Key::L => cmds.push("log"),
                    Key::O => cmds.push("sendfile"),
                    Key::S => cmds.push("sendagain"),
                    Key::Q => cmds.push("abort"),
                    _ => {}
                },
                egui::Event::Key { key, pressed: true, .. } => match key {
                    Key::Enter => out.extend(self.opts[memo].eol.bytes()),
                    Key::Backspace => out.push(8),
                    Key::Tab => out.push(9),
                    Key::Escape => out.push(27),
                    _ => {}
                },
                _ => {}
            }
        }
        for c in cmds {
            self.command(memo, c, ctx);
        }
        if !out.is_empty() {
            if self.conns[i].link.is_some() {
                let echo = self.opts[memo].echo;
                self.send(i, &out, echo);
            } else {
                self.show_bytes(memo, &out, BLACK);
            }
        }
    }

    fn click(&mut self, id: &str, ctx: &egui::Context) {
        if let Some(i) = SPECS.iter().position(|s| s.open == id) {
            return self.toggle(i, ctx);
        }
        for (i, s) in SPECS.iter().enumerate() {
            if let Some(n) = id.strip_prefix(s.prefix).and_then(|r| r.strip_prefix("Button")) {
                return self.send_macro(i, n);
            }
        }
        match id {
            "LicenseButton" => self.show_license(),
            "TCPClientPingButton" => {
                let h = self.form.text("TCPClientIPAddressEdit").trim().to_string();
                self.note("TCPClientRichEdit", "Sending ICMP ECHO REQUEST to module", GREEN);
                net::ping(h, Out { tx: self.tx.clone(), ctx: ctx.clone(), chan: Chan::Client, gen: 0 });
            }
            "UDPBroadcastLoadFileButton" => {
                if let Some(p) = rfd::FileDialog::new().add_filter("Broadcast file (*.brf)", &["brf"]).add_filter("All files (*.*)", &["*"]).pick_file() {
                    match std::fs::read(&p) {
                        Ok(d) => {
                            self.broadcast = Some(d);
                            self.form.set("UDPBrodcastFileName", p.file_name().unwrap_or_default().to_string_lossy());
                            let on = self.conns[3].link.is_some();
                            self.form.enable("UDPBroadcastSendButton", on);
                        }
                        Err(_) => self.error("Error", "File load error"),
                    }
                }
            }
            "UDPBroadcastSendButton" => {
                if let (Some(d), Some(l), Some((_, port))) = (self.broadcast.clone(), self.conns[3].link.clone(), self.udp_dest()) {
                    match l.send(&d, Some(("255.255.255.255".into(), port))) {
                        Ok(()) => self.show_bytes("UDPServerSentRichEdit", &d, BLACK),
                        Err(e) => self.error("Error", e.to_string()),
                    }
                }
            }
            "WriteValueBtn" | "ReadValueBtn" if self.conns[4].link.is_none() => self.error("Error", "Not connected"),
            _ => self.unsupported(),
        }
    }

    fn change(&mut self, id: &str) {
        match id {
            "DTRCheck" | "RTSCheck" | "ComPortModeComboBox" => self.serial_lines(),
            "TCPServerDecodeDecInputEdit" => {
                if let Some(b) = self.form.text(id).chars().last().map(codec::to_ansi) {
                    self.form.set("TCPServerDecodeHexEdit", format!("{b:02X}"));
                    self.form.set("TCPServerDecodeDecimalEdit", b.to_string());
                }
            }
            _ => {}
        }
    }

    fn store(&mut self) {
        let keep = |k: &str| {
            !k.starts_with("TCPServerDecode") && (k.contains("Edit") && !k.contains("Label") && !k.contains("RichEdit") || k.starts_with("ComPort") && k.ends_with("ComboBox"))
        };
        self.cfg.text = self.form.st.iter().filter(|(k, _)| keep(k)).map(|(k, s)| (k.clone(), s.text.clone())).collect();
        let chk = |k: &str| k.contains("SendCheckBox") || k.contains("Redirect") || k.contains("Echo") || k == "TestKeepConCheckBox";
        self.cfg.check = self.form.st.iter().filter(|(k, _)| chk(k)).map(|(k, s)| (k.clone(), s.checked)).collect();
        self.cfg.opt = self.opts.clone();
        assets::save_config("hercules.json", &self.cfg);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _f: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.pump();
        let modal = self.msg.is_some() || self.license.is_some() || self.props.is_some();
        let menu_open = self.menu.is_open();
        let full = Rect::from_min_size(pos2(0.0, 0.0), ctx.content_rect().size());

        if !modal {
            const KEYS: [Key; 7] = [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7];
            for (n, k) in KEYS.into_iter().enumerate() {
                if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k)) {
                    self.form.s("PageControl1").sel = Some(n);
                } else if n < 3 && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k)) {
                    let page = self.form.sel("PageControl1");
                    if let Some(i) = SPECS.iter().position(|s| s.page == page) {
                        let one = SPECS[i].chan == Chan::Server;
                        if !one || n == 0 {
                            self.send_macro(i, &if one { String::new() } else { (n + 1).to_string() });
                        }
                    }
                }
            }
        }

        let evs = self.form.show(ui, full, !modal);
        let mut ctx_done = false;
        for e in evs {
            match e {
                Ev::Click(id) => self.click(&id, &ctx),
                Ev::Change(id) => self.change(&id),
                Ev::Enter(id) => {
                    // Enter trong ô gửi = bấm Send
                    if let Some((p, n)) = id.split_once("SendEdit") {
                        self.click(&format!("{p}SendButton{n}"), &ctx);
                    }
                }
                Ev::Context(id, p) => {
                    self.menu_for = id;
                    self.menu.popup_at(p);
                    ctx_done = true;
                }
                Ev::DoubleClick(_) => {}
            }
        }
        if !modal && !ctx_done && !menu_open && ctx.input(|i| i.pointer.secondary_clicked()) {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                self.menu_for = "page".into();
                self.menu.popup_at(p);
            }
        }
        let logo = self.form.rect("Image2");
        if !modal && ui.interact(logo, egui::Id::unique("logo"), egui::Sense::click()).on_hover_text("Open web site www.HW-group.com").clicked() {
            winkit::open_external("https://www.hw-group.com");
        }
        if assets::icon(&ctx, "hercules/logo").is_none() {
            let p = ui.painter();
            winkit::skin::text(p, pos2(logo.center().x, logo.top() + 22.0), egui::Align2::CENTER_CENTER, "HW group", winkit::skin::bold(18.0), Color32::from_rgb(0, 64, 128));
            winkit::skin::text(p, pos2(logo.center().x, logo.top() + 48.0), egui::Align2::CENTER_CENTER, "www.HW-group.com", winkit::skin::bold(10.0), Color32::from_rgb(0, 64, 128));
            winkit::skin::text(p, pos2(logo.center().x, logo.top() + 68.0), egui::Align2::CENTER_CENTER, "Hercules SETUP utility", winkit::skin::bold(9.5), Color32::from_rgb(0, 64, 128));
        }
        if self.menu.is_open() {
            let memo = self.menu_for.clone();
            let items = self.memo_menu(&memo);
            if let Some(id) = self.menu.popup(&ctx, &items, Skin::Classic) {
                self.command(&memo, &id, &ctx);
            }
        }
        if let (false, Some(m)) = (modal, self.form.focus_memo.clone()) {
            self.typing(&m, &ctx);
        }

        if let Some(mut f) = self.license.take() {
            let size = vec2(f.root.w, f.root.h);
            let (evs, close) = winkit::modal(&ctx, "license", "License information", size, |ui| f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), size), true));
            self.cfg.hide_license = f.checked("NeverShowCheckBox");
            if !close && !evs.contains(&Ev::Click("CloseButton".into())) {
                self.license = Some(f);
            }
        }
        if let Some(mut f) = self.props.take() {
            let size = f.size();
            let (evs, close) = winkit::modal(&ctx, "props", "Properties", size, |ui| f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), size), true));
            let hit = |id: &str| evs.contains(&Ev::Click(id.into()));
            if hit("OKBitBtn") || hit("ApplyBitBtn") {
                self.cfg.max_kb = f.text("WindowMaxLengthCSpinEdit").trim().parse().ok().map(|k: usize| k.clamp(1, 1000));
            }
            if !close && !hit("OKBitBtn") && !hit("CancelBitBtn") {
                self.props = Some(f);
            }
        }
        if let Some((tag, a)) = message_box(&ctx, &mut self.msg) {
            if tag == "defaults" && a == Answer::Yes {
                let _ = std::fs::remove_file(assets::config_dir().join("hercules.json"));
                std::process::exit(0);
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.store();
        }
    }
}

fn main() -> eframe::Result {
    winkit::run("Hercules SETUP utility by HW-group.com", "hercules", vec2(621.0, 514.0), vec2(621.0, 514.0), App::new)
}
