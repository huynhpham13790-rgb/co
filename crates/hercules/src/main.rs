//! Hercules SETUP utility cho Linux: cùng tab, cùng nút, cùng thông báo với bản 3.2.8 của HW group.
mod codec;
mod net;

use codec::{Eol, Nvt, Opt, Piece, Special};
use egui::{pos2, vec2, Color32, Key, Modifiers, Rect};
use net::{Chan, Link, Msg, Out, SendFile, SerialCfg};
use std::{
    collections::HashMap,
    fs::File,
    io::{ErrorKind, Write},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc,
    },
    time::{Duration, Instant},
};
use winkit::{assets, message_box, Answer, Ev, Form, MenuItem, MenuState, MsgBox, MsgIcon, Skin};

const GREEN: Color32 = Color32::from_rgb(0, 128, 0);
const RED: Color32 = Color32::from_rgb(255, 0, 0);
const PINK: Color32 = Color32::from_rgb(255, 0, 255);
const GRAY: Color32 = Color32::from_rgb(192, 192, 192);
const BLACK: Color32 = Color32::BLACK;
/// Maximal length (kB) mặc định trong Properties.
const MAX_KB: usize = 5;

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
        locked: &["ComPortNameComboBox", "ComPortBaudComboBox", "ComPortDataSizeComboBox", "ComPortParityComboBox", "ComPortHandshakeComboBox", "ComPortModeComboBox", "SerialNameLabel", "SerialBaudLabel", "SerialParityLabel", "SerialHandshakeLabel", "SerialModeLabel", "HWgFWUpdateButton"],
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
/// Bốn ô mà combobox Mode đổi hộ người dùng.
const MODE_SETS: [&str; 4] = ["ComPortBaudComboBox", "ComPortParityComboBox", "ComPortHandshakeComboBox", "ComPortDataSizeComboBox"];

struct Sending {
    done: Arc<AtomicUsize>,
    total: usize,
    abort: Arc<AtomicBool>,
}

#[derive(Default)]
struct Conn {
    link: Option<Link>,
    gen: u32,
    /// TCP đã nối xong.
    up: bool,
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
    /// Số byte nhận còn nằm trong kênh rx.
    queued: Arc<AtomicUsize>,
    /// Đoạn đang chọn lúc nhấn chuột phải: egui bỏ chọn ngay khi nhấn.
    picked: Option<(usize, usize)>,
    /// Chỗ nhấn chuột lần cuối, để biết đoạn đang chọn thuộc cửa sổ nào.
    pick_at: egui::Pos2,
    /// Đầu cố định của đoạn đang quét trong cửa sổ nhận của TCP Server.
    decode_from: Option<usize>,
    /// Sel của MODE_SETS trước khi Mode ghi đè.
    mode_saved: Option<[usize; 4]>,
    mode_note: Option<Form>,
    hide_mode_note: bool,
    /// Đang đếm dữ liệu thử ở TCP Client.
    test: Option<codec::TestData>,
    keep_at: Option<Instant>,
}

/// Đoạn chữ đang chọn trong các cửa sổ (chỉ số ký tự). egui 0.38 không cho đọc trạng thái này,
/// chỉ in ra được qua Debug; test copy_takes_only_the_selection sẽ báo nếu bản egui mới đổi cách in.
fn selected(ctx: &egui::Context) -> Option<(usize, usize)> {
    let t = format!("{:?}", *ctx.plugin::<egui::text_selection::LabelSelectionState>().lock());
    let end = |name: &str| t.split_once(name)?.1.split_once("CharIndex(")?.1.split_once(')')?.0.parse::<usize>().ok();
    let (a, b) = (end(" primary: ")?, end(" secondary: ")?);
    (a != b).then_some((a.min(b), a.max(b)))
}

/// Vị trí ký tự dưới chuột trong cửa sổ r đang hiện text.
fn caret_at(ui: &egui::Ui, r: Rect, text: &str, pos: egui::Pos2) -> Option<usize> {
    ui.ctx().graphics(|g| {
        g.get(ui.layer_id())?.all_entries().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if r.contains_rect(s.clip_rect) && t.galley.text() == text => Some(t.galley.cursor_from_pos(pos - t.pos).index.into()),
            _ => None,
        })
    })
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
        Some(libc::ETIMEDOUT) => 10060,
        Some(libc::ECONNABORTED | libc::EPIPE) => 10053,
        Some(n) => n,
        None if e.kind() == ErrorKind::NotConnected => 10057,
        None => 11001,
    }
}
fn tcp_error(e: &std::io::Error) -> String {
    match winsock(e) {
        _ if e.kind() == ErrorKind::TimedOut => "TCP connection timeout".into(),
        10053 => "Connection refused by remote host".into(),
        n => format!("TCP connection error :{n}"),
    }
}
fn send_error(chan: Chan, e: &std::io::Error) -> String {
    match chan {
        Chan::Serial => format!("Serial port write error: {e}"),
        Chan::Udp => format!("UDP socket error :{}", winsock(e)),
        _ => tcp_error(e),
    }
}

fn clock() -> String {
    let [_, _, _, h, m, s] = winkit::now();
    format!("{}:{m:02}:{s:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}

impl App {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self::build(assets::load_config("hercules.json"))
    }

    fn build(cfg: Cfg) -> Self {
        let mut form = Form::new(include_str!("../layout/main.json"), Skin::Classic, "hercules");
        form.memo_font = egui::FontId::proportional(13.0);
        form.ctl("ComPortNameComboBox").editable = true;
        form.ctl("Image2").glyph = Some("logo".into());
        form.ctl(STATUS).font = 10.0;
        for l in ["VersionLabel", "VersionNumber"] {
            form.s(l).color = Some(Color32::from_rgb(0, 0, 160));
        }
        for (k, v) in &cfg.text {
            if let Some(s) = form.st.get_mut(k) {
                if let Some(i) = s.items.iter().position(|x| x == v) {
                    s.sel = Some(i);
                } else if !s.items.is_empty() {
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
        let ports = net::serial_ports();
        let name = net::choose_port(&ports, form.text("ComPortNameComboBox"));
        set_ports(&mut form, ports, name);
        // Data và PortStore test luôn bật DTR
        let mode = form.sel("ComPortModeComboBox");
        form.check("DTRCheck", mode == 1 || mode == 2);
        for (l, t) in ["LIPLabel", "LNetmaskLabel", "LGatewayLabel"].iter().zip(net::pc_network()) {
            form.set(l, t);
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
            form.s(m).from_top = m == "RichEdit8";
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
            queued: Default::default(),
            picked: None,
            pick_at: pos2(-1.0, -1.0),
            decode_from: None,
            mode_saved: None,
            mode_note: None,
            hide_mode_note: false,
            test: None,
            keep_at: None,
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
        f.s("RichEdit1").from_top = true;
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
        codec::trim(&mut self.form.s(memo).runs, self.cfg.max_kb.unwrap_or(MAX_KB));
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
            // bắt tay RTS/CTS thì driver giữ chân RTS, bản gốc giấu ô này đi
            if on {
                let hw = self.form.text("ComPortHandshakeComboBox") == "RTS/CTS";
                self.form.show_ctl("RTSCheck", !hw);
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

    fn out(&self, chan: Chan, gen: u32, ctx: &egui::Context) -> Out {
        Out { tx: self.tx.clone(), ctx: ctx.clone(), chan, gen, queued: self.queued.clone(), stop: Default::default() }
    }

    fn toggle(&mut self, i: usize, ctx: &egui::Context) {
        let s = &SPECS[i];
        if self.conns[i].link.is_some() {
            self.close(i, true);
            return;
        }
        self.conns[i].gen += 1;
        self.conns[i].nvt = Nvt::default();
        let out = self.out(s.chan, self.conns[i].gen, ctx);
        let link = match s.chan {
            Chan::Serial => {
                let cfg = SerialCfg {
                    name: self.form.text("ComPortNameComboBox").trim().into(),
                    baud: self.form.text("ComPortBaudComboBox").parse().unwrap_or(9600),
                    bits: self.form.text("ComPortDataSizeComboBox").parse().unwrap_or(8),
                    parity: self.form.text("ComPortParityComboBox").into(),
                    flow: self.form.text("ComPortHandshakeComboBox").into(),
                    dtr: self.form.checked("DTRCheck"),
                    rts: self.rts(),
                };
                let r = if cfg.name.is_empty() { Err(ErrorKind::NotFound.into()) } else { net::open_serial(&cfg, out) };
                match r {
                    Ok(l) => {
                        self.note(s.rx, &format!("Serial port {} opened", cfg.name), GREEN);
                        l
                    }
                    Err(e) => {
                        self.note(s.rx, &format!("Serial port {} opening error", cfg.name), RED);
                        let t = serial_error(&cfg.name, &e, net::port_exists(&cfg.name), &net::serial_ports());
                        return self.error("Hercules", t);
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
                    Err(e) => return self.error("Error", format!("TCP Server listen failed!\n\n{}", bind_error(&e, port))),
                }
            }
            Chan::Udp => {
                let Some(port) = self.port("UDPServerLocalPortEdit") else { return };
                match net::udp(port, out) {
                    Ok(l) => {
                        self.note(s.rx, "UDP socket created", GREEN);
                        l
                    }
                    Err(e) => return self.error("Error", format!("Error bind socket\n\n{}", bind_error(&e, port))),
                }
            }
        };
        self.conns[i].link = Some(link);
        self.set_open(i, true);
    }

    fn close(&mut self, i: usize, by_user: bool) {
        let s = &SPECS[i];
        self.conns[i].link = None;
        self.conns[i].gen += 1;
        self.conns[i].up = false;
        self.file_failed(i);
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

    /// Đang gửi file mà kết nối hỏng hoặc bị đóng.
    fn file_failed(&mut self, i: usize) {
        let s = &SPECS[i];
        let Some(f) = self.conns[i].sending.take() else { return };
        f.abort.store(true, Ordering::Relaxed);
        if let Some([panel, ..]) = s.file {
            self.form.show_ctl(panel, false);
        }
        if s.chan != Chan::Udp && f.done.load(Ordering::Relaxed) < f.total {
            self.error("Send file", not_sent(s.chan));
        }
    }

    fn rts(&self) -> bool {
        self.form.checked("RTSCheck") || self.form.text("ComPortHandshakeComboBox") == "RTS/CTS"
    }

    /// Đổi Mode: PortStore test và Setup ghi đè bốn thông số, Free và Data trả lại như cũ.
    fn mode(&mut self) {
        let mode = self.form.sel("ComPortModeComboBox");
        if mode > 0 {
            self.form.check("DTRCheck", mode != 3);
        }
        self.form.enable("DTRCheck", mode == 0);
        let now = MODE_SETS.map(|c| self.form.sel(c));
        let new = match mode {
            1 => Some([10, 0, 1, 1]),
            3 => Some([4, 0, 0, 1]),
            _ => self.mode_saved,
        };
        self.mode_saved = matches!(mode, 1 | 3).then_some(now);
        for (c, v) in MODE_SETS.iter().zip(new.into_iter().flatten()) {
            self.form.select(c, v);
        }
        if mode > 1 && !self.hide_mode_note {
            self.mode_note = Some(Form::new(include_str!("../layout/message.json"), Skin::Classic, "hercules/message"));
        }
    }

    fn udp_dest(&self) -> Option<(String, u16)> {
        Some((self.form.text("UDPServerIPAddressEdit").trim().into(), self.form.text("UDPServerModulePortEdit").trim().parse().ok()?))
    }

    /// Gửi dữ liệu; show = có hiện trong cửa sổ hay không.
    fn send(&mut self, i: usize, d: &[u8], show: bool) {
        let s = &SPECS[i];
        if self.conns[i].link.is_none() {
            return;
        }
        if show {
            let col = if s.rx == s.tx { PINK } else { BLACK };
            self.show_bytes(s.tx, d, col);
        }
        if let Some(l) = &self.conns[i].link {
            l.send(codec::double_ff(d, self.opts[s.tx].double_ff), self.udp_dest());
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
        if let (Chan::Client, Some(t)) = (s.chan, &mut self.test) {
            t.feed(&raw, off);
            return self.show_test();
        }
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

    fn show_test(&mut self) {
        let Some(t) = &self.test else { return };
        for (l, n) in [("Label5", t.bytes), ("Label14", t.good), ("Label19", t.lost), ("Label15", t.bad_crc)] {
            self.form.set(l, n.to_string());
        }
        self.form.s("PatternProgressBar").progress = (t.bytes as f32 / codec::TEST_SIZE as f32).min(1.0);
    }

    /// Keep Connection ở tab Test Mode: 10 giây gửi một lệnh NVT NOP.
    fn keep_alive(&mut self, ctx: &egui::Context) {
        const EVERY: Duration = Duration::from_secs(10);
        let Some(l) = self.conns[4].link.as_ref().filter(|_| self.conns[4].up && self.form.checked("TestKeepConCheckBox")) else {
            self.keep_at = None;
            return;
        };
        let at = self.keep_at.get_or_insert_with(Instant::now);
        if at.elapsed() >= EVERY {
            *at = Instant::now();
            l.send(vec![0xff, 0xf1], None);
        }
        ctx.request_repaint_after(EVERY.saturating_sub(at.elapsed()));
    }

    fn pump(&mut self, ctx: &egui::Context) {
        let t0 = Instant::now();
        loop {
            // dữ liệu dồn dập thì chia ra nhiều khung hình, để nút bấm vẫn ăn
            if t0.elapsed() > Duration::from_millis(8) {
                ctx.request_repaint();
                break;
            }
            let Ok((chan, gen, m)) = self.rx.try_recv() else { break };
            if let Msg::Rx(d) = &m {
                self.queued.fetch_sub(d.len(), Ordering::Relaxed);
            }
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
                    self.conns[i].up = true;
                    self.note(s.rx, &format!("Connected to {h}"), GREEN);
                    self.enable_send(i, true);
                }
                Msg::Closed => self.close(i, true),
                Msg::Failed(e) => {
                    if chan != Chan::Serial {
                        self.note(s.rx, &tcp_error(&e), RED);
                    }
                    self.close(i, false);
                }
                Msg::SendFailed(e, file) => {
                    self.note(s.rx, &send_error(chan, &e), RED);
                    if file {
                        self.file_failed(i);
                    }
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

    fn send_file(&mut self, i: usize, path: PathBuf) {
        let s = &SPECS[i];
        if self.conns[i].link.is_none() {
            return self.error("Send file", not_sent(s.chan));
        }
        let Ok(data) = std::fs::read(&path) else {
            return self.error("Send File...", format!("Can't open file '{}'", path.display()));
        };
        let (done, abort) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        if let Some([_, name, ..]) = s.file {
            self.form.set(name, path.file_name().unwrap_or_default().to_string_lossy());
        }
        if let Some(old) = self.conns[i].sending.take() {
            old.abort.store(true, Ordering::Relaxed);
        }
        self.conns[i].sending = Some(Sending { done: done.clone(), total: data.len(), abort: abort.clone() });
        self.conns[i].sent_file = Some(path);
        let f = SendFile { data, double_ff: self.opts[s.tx].double_ff, dest: self.udp_dest(), done, abort };
        if let Some(l) = &self.conns[i].link {
            l.send_file(f);
        }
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
                f.set("WindowMaxLengthCSpinEdit", self.cfg.max_kb.unwrap_or(MAX_KB).to_string());
                self.props = Some(f);
            }
            "clear" => self.form.clear_log(memo),
            // như bản gốc: chỉ chép đoạn đang chọn
            "copy" => {
                if let Some((a, b)) = self.picked.filter(|_| self.form.rect(memo).contains(self.pick_at)) {
                    ctx.copy_text(self.form.log_text(memo).chars().skip(a).take(b - a).collect());
                }
            }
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
                if let Some(p) = winkit::FileDialog::new().set_title("Send File...").pick_file() {
                    self.send_file(i, p);
                }
            }
            "sendagain" => {
                if let Some(p) = self.conns[i].sent_file.clone() {
                    self.send_file(i, p);
                }
            }
            "logfile" => {
                if let Some(p) = winkit::FileDialog::new().set_title("Log File...").add_filter("Log files (*.log)", &["log"]).set_file_name("hercules.log").save_file() {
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
                if let Some(p) = winkit::FileDialog::new().set_title("Test file").add_filter("Test file (*.tst)", &["tst"]).set_file_name("test.tst").save_file() {
                    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
                    if std::fs::write(&p, codec::test_file(seed)).is_err() {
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
                egui::Event::Paste(t) => out.extend(codec::pasted(&t)),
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
                net::ping(h, self.out(Chan::Client, 0, ctx));
            }
            "UDPBroadcastLoadFileButton" => {
                if let Some(p) = winkit::FileDialog::new().add_filter("Broadcast file (*.brf)", &["brf"]).add_filter("All files (*.*)", &["*"]).pick_file() {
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
                if let (Some(d), Some(l), Some((_, port))) = (self.broadcast.clone(), &self.conns[3].link, self.udp_dest()) {
                    l.send(d.clone(), Some(("255.255.255.255".into(), port)));
                    self.show_bytes("UDPServerSentRichEdit", &d, BLACK);
                }
            }
            "ReceivedTestDataButton" => {
                self.test = Some(Default::default());
                self.show_test();
                self.form.show_ctl("Panel3", true);
                self.form.enable(id, false);
                if self.conns[1].link.is_none() {
                    self.toggle(1, ctx);
                }
            }
            // nút Close của khung đếm dữ liệu thử
            "Button2" => {
                self.test = None;
                self.form.show_ctl("Panel3", false);
                self.form.enable("ReceivedTestDataButton", true);
                if self.conns[1].link.is_some() {
                    self.close(1, true);
                }
            }
            "WriteValueBtn" | "ReadValueBtn" if self.conns[4].link.is_none() => self.error("Error", "Not connected"),
            _ => self.unsupported(),
        }
    }

    /// Nhấn hoặc quét chuột trong cửa sổ nhận của TCP Server: giải mã ký tự trước con trỏ.
    fn decode_caret(&mut self, ui: &egui::Ui, press: bool) {
        const MEMO: &str = "TCPServerRecievedRichEdit";
        let r = self.form.rect(MEMO);
        let (down, pos) = ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));
        if press {
            self.decode_from = None;
        }
        let Some(p) = pos.filter(|p| self.form.sel("PageControl1") == 3 && r.contains(*p) && (press || down && self.decode_from.is_some())) else { return };
        let text = self.form.log_text(MEMO);
        let Some(at) = caret_at(ui, r, &text, p) else { return };
        let from = *self.decode_from.get_or_insert(at);
        if let Some((h, d)) = codec::decode_before(&text, from.min(at)) {
            self.form.set("TCPServerDecodeHexEdit", h);
            self.form.set("TCPServerDecodeDecimalEdit", d);
        }
    }

    fn change(&mut self, id: &str) {
        match id {
            "ComPortModeComboBox" => self.mode(),
            "DTRCheck" | "RTSCheck" => {
                if let Some(l) = &self.conns[0].link {
                    l.lines(self.form.checked("DTRCheck"), self.rts());
                }
            }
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
        self.pump(&ctx);
        self.keep_alive(&ctx);
        let modal = self.msg.is_some() || self.license.is_some() || self.props.is_some() || self.mode_note.is_some();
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

        let press = ctx.input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten());
        if let (Some(p), false) = (press, menu_open) {
            self.pick_at = p;
        }
        if !menu_open && ctx.input(|i| i.pointer.secondary_pressed()) {
            self.picked = selected(&ctx);
        }
        // không chọn gì mà bấm Ctrl+C thì egui chép cả cửa sổ, bản gốc không chép gì
        if self.form.focus_memo.is_some() && selected(&ctx).is_none() {
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Copy)));
        }
        let evs = self.form.show(ui, full, !modal);
        if !modal && !menu_open {
            self.decode_caret(ui, press.is_some());
        }
        let mut ctx_done = false;
        for e in evs {
            match e {
                Ev::Click(id) => self.click(&id, &ctx),
                Ev::Change(id) => self.change(&id),
                // cắm mạch sau khi mở chương trình: thả danh sách xuống là thấy cổng mới
                Ev::Open(id) if id == "ComPortNameComboBox" => {
                    let t = self.form.text(&id).to_string();
                    set_ports(&mut self.form, net::serial_ports(), t);
                }
                Ev::Context(id, p) => {
                    self.menu_for = id;
                    self.menu.popup_at(p);
                    ctx_done = true;
                }
                // Enter trong ô gửi không gửi gì, giống bản gốc
                Ev::Open(_) | Ev::DoubleClick(_) | Ev::Enter(_) => {}
            }
        }
        if !modal && !ctx_done && !menu_open && ctx.input(|i| i.pointer.secondary_clicked()) {
            // menu trang chỉ mở trên dải tab
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()).filter(|p| p.y <= full.top() + 24.0) {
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
                // bấm vào menu làm cửa sổ mất con trỏ; trả lại để lệnh dán và phím gõ tiếp vẫn vào đây
                if self.opts.contains_key(&memo) {
                    ctx.memory_mut(|m| m.request_focus(self.form.wid(&memo)));
                }
            }
        }
        // menu đang mở thì Esc, Enter là của menu, không gửi xuống board
        if let (false, Some(m)) = (modal || menu_open, self.form.focus_memo.clone()) {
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
        if let Some(mut f) = self.mode_note.take() {
            let size = f.size();
            let title = f.title().to_string();
            let (evs, close) = winkit::modal(&ctx, "mode", &title, size, |ui| f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), size), true));
            self.hide_mode_note = f.checked("CheckBox1");
            if !close && !evs.contains(&Ev::Click("Button1".into())) {
                self.mode_note = Some(f);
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

fn set_ports(form: &mut Form, ports: Vec<String>, name: String) {
    let s = form.s("ComPortNameComboBox");
    s.sel = ports.iter().position(|p| *p == name);
    s.items = ports;
    s.text = name;
}

fn not_sent(chan: Chan) -> &'static str {
    if chan == Chan::Serial { "Serial port was closed. File not send" } else { "TCP Conection was closed. File not send" }
}

/// Bản gốc chỉ ghi "opening error"; trên Linux nguyên nhân hay gặp khác Windows nên nói rõ cách sửa.
fn serial_error(name: &str, e: &std::io::Error, exists: bool, ports: &[String]) -> String {
    let have = if ports.is_empty() { "Máy chưa thấy cổng nào: kiểm tra dây USB và mạch USB-UART.".into() } else { format!("Các cổng đang có: {}", ports.join(", ")) };
    match e.kind() {
        _ if name.is_empty() => format!("Chưa chọn cổng ở ô Name.\n{have}"),
        ErrorKind::PermissionDenied => "Linux không cho mở cổng này. Chạy lệnh sau rồi đăng xuất và đăng nhập lại (đã chạy rồi thì chỉ cần đăng xuất và đăng nhập lại):\n\nsudo usermod -aG dialout $USER".into(),
        _ if !exists => format!("Không có cổng {name}.\n{have}"),
        // serialport báo NotFound cả khi cổng đang bị chương trình khác giữ
        ErrorKind::NotFound => format!("Cổng {name} đang có chương trình khác dùng.\nHãy đóng chương trình đó rồi bấm Open lại."),
        _ => format!("Không mở được cổng {name}:\n{e}"),
    }
}

/// Windows cho mở mọi cổng, Linux thì không: nói rõ cách sửa thay vì chỉ báo mã lỗi.
fn bind_error(e: &std::io::Error, port: u16) -> String {
    match e.kind() {
        ErrorKind::PermissionDenied if port < 1024 => {
            format!("Linux không cho chương trình thường mở cổng {port}, chỉ cho từ 1024 trở lên.\nHãy đổi Port, ví dụ 2323. Bên Client cũng phải nhập đúng số đó.")
        }
        ErrorKind::AddrInUse => format!("Cổng {port} đang có chương trình khác dùng."),
        _ => e.to_string(),
    }
}

fn main() -> eframe::Result {
    winkit::run("Hercules SETUP utility by HW-group.com", "hercules", vec2(621.0, 514.0), vec2(621.0, 514.0), App::new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Error;

    #[test]
    fn error_texts() {
        let os = Error::from_raw_os_error;
        assert_eq!(tcp_error(&os(libc::ECONNREFUSED)), "TCP connection error :10061");
        assert_eq!(tcp_error(&os(libc::ECONNRESET)), "TCP connection error :10054");
        assert_eq!(tcp_error(&os(libc::EPIPE)), "Connection refused by remote host");
        assert_eq!(tcp_error(&ErrorKind::TimedOut.into()), "TCP connection timeout");
        assert_eq!(send_error(Chan::Udp, &os(libc::ENETUNREACH)), "UDP socket error :10051");
        assert!(send_error(Chan::Serial, &os(libc::EIO)).starts_with("Serial port write error"));
    }

    /// Chạy cửa sổ chính không cần màn hình: mỗi step là một khung hình.
    struct Ui {
        app: App,
        ctx: egui::Context,
        time: f64,
        shapes: Vec<egui::epaint::ClippedShape>,
    }
    impl Ui {
        fn new(page: usize) -> Self {
            let ctx = egui::Context::default();
            let mut app = App::build(Cfg { hide_license: true, ..Default::default() });
            app.form.s("PageControl1").sel = Some(page);
            let mut u = Ui { app, ctx, time: 0.0, shapes: vec![] };
            u.step(vec![]);
            u.step(vec![]);
            u
        }
        fn step(&mut self, events: Vec<egui::Event>) -> Vec<egui::OutputCommand> {
            self.time += 0.05;
            let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(621.0, 514.0));
            let raw = egui::RawInput { screen_rect: Some(screen), time: Some(self.time), focused: true, events, ..Default::default() };
            let mut frame = eframe::Frame::_new_kittest();
            let app = &mut self.app;
            let mut out = self.ctx.run_ui(raw, |ui| eframe::App::ui(app, ui, &mut frame));
            out.textures_delta.clear();
            self.shapes = out.shapes;
            out.platform_output.commands
        }
        fn mouse(&mut self, p: egui::Pos2, button: egui::PointerButton, pressed: bool) {
            let e = egui::Event::PointerButton { pos: p, button, pressed, modifiers: Modifiers::NONE };
            self.step(vec![egui::Event::PointerMoved(p), e]);
        }
        fn click(&mut self, p: egui::Pos2, b: egui::PointerButton) {
            self.time += 1.0;
            self.step(vec![egui::Event::PointerMoved(p)]);
            self.mouse(p, b, true);
            self.mouse(p, b, false);
        }
        fn key(&mut self, key: Key) -> Vec<egui::OutputCommand> {
            let e = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
            self.step(vec![e(true), e(false)])
        }
        /// Vị trí chữ thứ n trong cửa sổ log (ngay mép trái của nó).
        fn at(&self, memo: &str, n: usize) -> egui::Pos2 {
            let text = self.app.form.log_text(memo);
            self.find(|t| t == text, |t| t.pos + t.galley.pos_from_cursor(egui::text::CCursor::new(n)).center().to_vec2())
        }
        fn find(&self, is: impl Fn(&str) -> bool, at: impl Fn(&egui::epaint::TextShape) -> egui::Pos2) -> egui::Pos2 {
            let hit = self.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if is(t.galley.text()) => Some(at(t)),
                _ => None,
            });
            hit.expect("không thấy chữ này trên cửa sổ")
        }
        /// Mở tab Serial với cổng giả, trả về đầu bên board.
        fn serial() -> (Self, serialport::TTYPort) {
            let (board, cfg) = net::tests::pty();
            let mut u = Self::new(1);
            u.app.form.set("ComPortNameComboBox", cfg.name);
            let ctx = u.ctx.clone();
            u.app.click("SerialOpenCloseBitBtn", &ctx);
            assert!(u.app.conns[0].link.is_some(), "{:?}", u.app.msg.map(|m| m.text));
            u.step(vec![]);
            (u, board)
        }
    }
    use egui::PointerButton::{Primary, Secondary};

    fn expect(board: &mut serialport::TTYPort, want: &[u8]) {
        let mut b = vec![0; want.len()];
        std::io::Read::read_exact(board, &mut b).unwrap();
        assert_eq!(b, want);
    }

    #[test]
    fn enter_in_send_box_does_not_send() {
        let (mut u, mut board) = Ui::serial();
        u.app.form.set("SerialSendEdit1", "A");
        let p = u.app.form.rect("SerialSendEdit1").center();
        u.click(p, Primary);
        u.key(Key::Enter);
        u.step(vec![egui::Event::Text("B".into())]);
        assert_eq!(u.app.form.text("SerialSendEdit1").len(), 2, "ô phải giữ con trỏ sau Enter");
        u.app.form.set("SerialSendEdit1", "ok");
        u.key(Key::F1);
        expect(&mut board, b"ok");
    }

    #[test]
    fn tab_key_follows_the_original_order() {
        let walk = |page: usize, ids: &[&str]| {
            let mut u = Ui::new(page);
            let p = u.app.form.rect(ids[0]).left_center() + vec2(6.0, 0.0);
            u.click(p, Primary);
            for id in ids {
                let wid = u.app.form.wid(id);
                assert!(u.ctx.memory(|m| m.has_focus(wid)), "{id} phải đang giữ bàn phím");
                u.key(Key::Tab);
                u.step(vec![]);
            }
        };
        walk(2, &["TCPClientIPAddressEdit", "TCPClientPortEdit", "TCPClientConnectDisconnectBitBtn", "TCPClientPingButton"]);
        walk(4, &["UDPServerIPAddressEdit", "UDPServerModulePortEdit", "UDPServerOpenCloseBitBtn", "UDPServerLocalPortEdit"]);
        walk(3, &["TCPServerPortEdit", "TCPServerListenCloseBitBtn"]);
        // sang ô mới thì cả ô được bôi đen, gõ là thay
        let mut u = Ui::new(2);
        let p = u.app.form.rect("TCPClientIPAddressEdit").center();
        u.click(p, Primary);
        u.key(Key::Tab);
        u.step(vec![]);
        u.step(vec![egui::Event::Text("2323".into())]);
        assert_eq!(u.app.form.text("TCPClientPortEdit"), "2323");
    }

    #[test]
    fn page_menu_only_on_tab_strip() {
        let mut u = Ui::new(1);
        let p = u.app.form.rect("SerialSendEdit1").center();
        u.click(p, Secondary);
        assert!(!u.app.menu.is_open());
        u.click(pos2(600.0, 10.0), Secondary);
        assert!(u.app.menu.is_open() && u.app.menu_for == "page");
    }

    #[test]
    fn terminal_menu_keeps_focus() {
        let (mut u, mut board) = Ui::serial();
        let p = u.app.form.rect("SerialRichEdit").center();
        u.click(p, Secondary);
        assert!(u.app.menu.is_open());
        u.step(vec![]);
        // Esc đầu đóng menu, Esc sau mới là phím gửi xuống board
        u.key(Key::Escape);
        assert!(!u.app.menu.is_open());
        u.key(Key::Escape);
        expect(&mut board, &[27]);

        u.click(p, Secondary);
        let item = u.find(|t| t.starts_with("Send Clipboard"), |t| t.pos + t.galley.size() / 2.0);
        u.click(item, Primary);
        (0..3).for_each(|_| drop(u.step(vec![])));
        assert!(!u.app.menu.is_open());
        u.step(vec![egui::Event::Paste("a\nb".into())]);
        expect(&mut board, b"a\r\nb");
    }

    #[test]
    fn copy_takes_only_the_selection() {
        let mut u = Ui::new(1);
        u.app.show_bytes("SerialRichEdit", b"hello world", BLACK);
        u.step(vec![]);
        let copied = |u: &mut Ui| {
            u.click(u.at("SerialRichEdit", 9), Secondary);
            assert!(u.app.menu.is_open());
            u.app.menu.close();
            let ctx = u.ctx.clone();
            u.app.command("SerialRichEdit", "copy", &ctx);
            let out = u.step(vec![]);
            out.into_iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t) } else { None })
        };
        assert_eq!(copied(&mut u), None);
        let (a, b) = (u.at("SerialRichEdit", 6), u.at("SerialRichEdit", 11));
        u.time += 1.0;
        u.step(vec![egui::Event::PointerMoved(a)]);
        u.mouse(a, Primary, true);
        u.step(vec![egui::Event::PointerMoved(b)]);
        u.mouse(b, Primary, false);
        assert_eq!(copied(&mut u).as_deref(), Some("world"));
        // vừa bấm chuột phải nên không còn đoạn chọn: Ctrl+C không được chép cả cửa sổ
        assert!(!u.step(vec![egui::Event::Copy]).iter().any(|c| matches!(c, egui::OutputCommand::CopyText(_))));
        // cửa sổ khác thì không chép nhầm đoạn này
        let ctx = u.ctx.clone();
        u.app.command("TCPClientRichEdit", "copy", &ctx);
        assert!(u.step(vec![]).is_empty());
    }

    #[test]
    fn click_decodes_char_before_caret() {
        let mut u = Ui::new(3);
        let memo = "TCPServerRecievedRichEdit";
        u.app.show_bytes(memo, b"AZ\r\nxyz", BLACK);
        u.step(vec![]);
        u.click(u.at(memo, 2), Primary);
        assert_eq!((u.app.form.text("TCPServerDecodeHexEdit"), u.app.form.text("TCPServerDecodeDecimalEdit")), ("5A", "90"));
        // con trỏ ở đầu: giữ kết quả cũ
        u.click(u.at(memo, 0), Primary);
        assert_eq!(u.app.form.text("TCPServerDecodeHexEdit"), "5A");
    }

    #[test]
    fn mode_overrides_and_restores() {
        let mut u = Ui::new(1);
        let now = |u: &Ui| MODE_SETS.map(|c| u.app.form.text(c).to_string());
        u.app.form.select(MODE_SETS[0], 6);
        u.app.form.select(MODE_SETS[1], 1);
        let old = now(&u);
        let set = |u: &mut Ui, i| {
            u.app.form.select("ComPortModeComboBox", i);
            u.app.change("ComPortModeComboBox");
        };
        set(&mut u, 1);
        assert_eq!(now(&u), ["115200", "none", "RTS/CTS", "8"]);
        assert!(u.app.form.checked("DTRCheck") && u.app.mode_note.is_none());
        set(&mut u, 0);
        assert_eq!(now(&u), old);
        set(&mut u, 3);
        assert_eq!(now(&u), ["9600", "none", "OFF", "8"]);
        assert!(!u.app.form.checked("DTRCheck") && u.app.mode_note.is_some());
        u.step(vec![]);
        set(&mut u, 2);
        assert_eq!(now(&u), old);
        assert!(u.app.form.checked("DTRCheck"));
    }

    #[test]
    fn unplug_hides_sending_panel() {
        let (mut u, board) = Ui::serial();
        let path = std::env::temp_dir().join(format!("hercules-test-{}", std::process::id()));
        std::fs::write(&path, vec![b'x'; 1 << 20]).unwrap();
        u.app.send_file(0, path.clone());
        u.step(vec![]);
        assert!(u.app.form.st["Panel2"].visible);
        drop(board);
        let t = Instant::now();
        while u.app.conns[0].link.is_some() {
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
            u.step(vec![]);
        }
        let _ = std::fs::remove_file(path);
        assert!(!u.app.form.st["Panel2"].visible && u.app.conns[0].sending.is_none());
        assert_eq!(u.app.msg.map(|m| m.text).as_deref(), Some("Serial port was closed. File not send"));
    }

    #[test]
    fn serial_error_causes() {
        let ports = ["ttyUSB0".to_string()];
        let t = |n, k: ErrorKind, x| serial_error(n, &k.into(), x, &ports);
        assert!(t("", ErrorKind::NotFound, false).contains("Chưa chọn cổng"));
        assert!(t("ttyUSB1", ErrorKind::NotFound, false).contains("Các cổng đang có: ttyUSB0"));
        assert!(t("ttyUSB0", ErrorKind::NotFound, true).contains("chương trình khác"));
        assert!(t("ttyUSB0", ErrorKind::PermissionDenied, true).contains("dialout"));
        assert!(serial_error("ttyUSB1", &ErrorKind::NotFound.into(), false, &[]).contains("chưa thấy cổng nào"));
    }
}
