//! STM32 ST-LINK Utility cho Linux: cùng menu, hộp thoại và nhật ký với bản 4.1.0 của ST.
mod dialogs;
mod grid;
mod ops;

use dialogs::Dialogs;
use egui::{pos2, vec2, Align2, Color32, Id, Key, Modifiers, Rect, Sense, Stroke};
use ops::{Msg, Worker, ERR, GONE, INFO, NOTE, OK, WARN};
use std::path::{Path, PathBuf};
use stm32_core::{ConnectCfg, Image, Info, Mode};
use winkit::{assets, message_box, Answer, Buttons, Ev, Form, MenuItem, MenuState, MsgBox, MsgIcon, Skin};

pub const TITLE: &str = "STM32 ST-LINK Utility";

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Cfg {
    pub width: usize,
    pub serial: Option<String>,
    pub mode: Mode,
    pub khz: u32,
    pub jtag: bool,
    pub low_power: bool,
    pub reset: usize,
    pub trace: bool,
}
impl Default for Cfg {
    fn default() -> Self {
        Cfg { width: 2, serial: None, mode: Mode::Normal, khz: 4000, jtag: false, low_power: true, reset: 0, trace: true }
    }
}
impl Cfg {
    pub fn link(&self) -> ConnectCfg {
        ConnectCfg { serial: self.serial.clone(), mode: self.mode, khz: self.khz, jtag: self.jtag, chip: None }
    }
}

#[derive(Clone)]
pub struct Doc {
    pub path: PathBuf,
    pub name: String,
    pub img: Image,
    pub bin: bool,
    pub dirty: bool,
}
impl Doc {
    pub fn open(p: &Path, base: u32) -> anyhow::Result<Doc> {
        let bin = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin"));
        Ok(Doc { path: p.into(), name: p.file_name().unwrap_or_default().to_string_lossy().into(), img: Image::load(p, base)?, bin, dirty: false })
    }
    fn label(&self) -> String {
        if self.bin {
            format!("[{}], File size: {} Bytes", self.name, self.img.len())
        } else {
            format!("[{}], Address range: [0x{:08X} 0x{:08X}]", self.name, self.img.start(), self.img.end())
        }
    }
}

struct Cmp {
    a: Doc,
    b: Doc,
}

pub struct App {
    form: Form,
    pub cfg: Cfg,
    menu: MenuState,
    ctx_menu: MenuState,
    popup: Option<egui::Pos2>,
    menu_for: usize,
    pub work: Worker,
    pub msg: Option<MsgBox>,
    pub info: Option<Info>,
    pub rev: String,
    pub halted: bool,
    mem: Option<(u32, Vec<u8>)>,
    flashed: Option<String>,
    pub file: Option<Doc>,
    cmp: Option<Cmp>,
    views: [grid::View; 4],
    pub dlg: Dialogs,
    /// Hộp Download đang mở bằng "Program & Verify".
    pub dlg_verify: bool,
    live_at: std::time::Instant,
    /// Việc chờ người dùng đồng ý.
    pub pending: Option<Box<dyn FnOnce(&mut App) + Send>>,
    pub find: Option<(Vec<Vec<u8>>, bool)>,
    trace: Option<PathBuf>,
}

pub fn hex(s: &str) -> Option<u32> {
    let t = s.trim();
    t.strip_prefix("0x").or(t.strip_prefix("0X")).map_or_else(|| u32::from_str_radix(t, 16).ok(), |h| u32::from_str_radix(h, 16).ok())
}
pub fn pick_open(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).add_filter("Supported Files (*.bin *.hex *.srec *.s19)", &["bin", "hex", "srec", "s19", "BIN", "HEX", "S19"]).add_filter("All Files (*.*)", &["*"]).pick_file()
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        let cfg: Cfg = assets::load_config("stlink.json");
        let mut form = Form::new(include_str!("../layout/main.json"), Skin::Win10, "stlink-utility");
        form.select("1055", cfg.width.min(2));
        form.set("1119", "0x08000000");
        form.memo_font = winkit::skin::ui_font();
        let mut a = App {
            form,
            cfg,
            menu: MenuState::default(),
            ctx_menu: MenuState::default(),
            popup: None,
            menu_for: 9,
            work: Worker::new(&cc.egui_ctx),
            msg: None,
            info: None,
            rev: String::new(),
            halted: true,
            mem: None,
            flashed: None,
            file: None,
            cmp: None,
            views: Default::default(),
            dlg: Dialogs::default(),
            dlg_verify: false,
            live_at: std::time::Instant::now(),
            pending: None,
            find: None,
            trace: None,
        };
        if let Some(p) = open {
            a.open_file(&p, 0);
        }
        a
    }

    pub fn log(&mut self, kind: u8, t: &str) {
        let c = match kind {
            INFO => Color32::from_rgb(0x00, 0x45, 0xff),
            OK => Color32::from_rgb(0x45, 0x8b, 0x00),
            NOTE => Color32::from_rgb(0xa0, 0x20, 0xf0),
            WARN => Color32::from_rgb(0xff, 0x7f, 0x50),
            ERR => Color32::from_rgb(0xff, 0x0a, 0x0a),
            GONE => Color32::from_rgb(0xee, 0x82, 0xee),
            _ => Color32::BLACK,
        };
        let [y, mo, d, h, m, s] = winkit::now();
        let line = format!("{h:02}:{m:02}:{s:02} : {}\n", t.replace('\n', " "));
        if self.cfg.trace {
            use std::io::Write;
            let p = self.trace.get_or_insert_with(|| trace_dir().join(format!("trace_{y}-{mo:02}-{d:02}_{h:02}-{m:02}-{s:02}.log")));
            if std::fs::create_dir_all(trace_dir()).is_ok() {
                if let Ok(mut f) = std::fs::File::options().create(true).append(true).open(p) {
                    let _ = f.write_all(line.as_bytes());
                }
            }
        }
        self.form.log("1088", &line, c);
    }
    /// Ghi nhật ký và hiện hộp thông báo.
    pub fn pop(&mut self, kind: u8, t: &str) {
        self.log(kind, t);
        self.boxed(kind, t);
    }
    pub fn boxed(&mut self, kind: u8, t: &str) {
        let (i, title) = match kind {
            WARN => (MsgIcon::Warning, "Warning"),
            ERR | GONE => (MsgIcon::Error, "Error"),
            _ => (MsgIcon::Info, "Information"),
        };
        self.msg = Some(MsgBox::new(i, title, t));
    }
    pub fn confirm(&mut self, t: &str, f: impl FnOnce(&mut App) + Send + 'static) {
        self.pending = Some(Box::new(f));
        self.msg = Some(MsgBox::new(MsgIcon::Warning, TITLE, t).buttons(Buttons::OkCancel, "pending"));
    }

    fn tab(&self) -> usize {
        self.form.sel("1085")
    }
    fn addr(&self) -> u32 {
        hex(self.form.text("1119")).unwrap_or(0x0800_0000)
    }
    fn width(&self) -> u32 {
        1 << self.form.sel("1055").min(2)
    }
    fn tabs(&mut self, sel: usize) {
        let dev = match &self.mem {
            Some((a, _)) => format!("Device Memory @ 0x{a:08X} :{}", self.flashed.as_ref().map(|f| format!(" Binary File : {f}")).unwrap_or_default()),
            None => "Device Memory".into(),
        };
        let mut v = vec![dev, self.file.as_ref().map_or("Binary File".into(), |f| format!("File : {}", f.name))];
        if let Some(c) = &self.cmp {
            v.push(format!("Comparing [{}] and [{}]:", c.a.name, c.b.name));
        }
        let s = sel.min(v.len() - 1);
        self.form.items("1085", v, s);
    }

    // ---- file
    pub fn open_file(&mut self, p: &Path, base: u32) -> bool {
        match Doc::open(p, base) {
            Ok(d) => {
                self.log(INFO, &format!("[{}] opened successfully.", d.name));
                if d.img.segs.len() > 1 {
                    for (a, s) in &d.img.segs {
                        self.log(INFO, &format!("     [0x{a:08X} 0x{:08X}]", *a as usize + s.len()));
                    }
                }
                self.log(INFO, &format!("[{}] checksum : 0x{:08X} ", d.name, d.img.checksum()));
                self.file = Some(d);
                self.views[1] = Default::default();
                self.tabs(1);
                true
            }
            Err(e) => {
                self.pop(ERR, &e.to_string());
                false
            }
        }
    }
    fn save(&mut self) {
        let (img, name) = match self.tab() {
            0 => match &self.mem {
                Some((a, d)) => (Image { segs: vec![(*a, d.clone())] }, "memory.bin".to_string()),
                None => return self.boxed(WARN, "No memory loaded!"),
            },
            1 => match &self.file {
                Some(f) => (f.img.clone(), f.name.clone()),
                None => return self.boxed(WARN, "There's no loaded Binary File to save."),
            },
            _ => return self.boxed(INFO, "Please select 'Device Memory tab' to save target memory content into a file or 'Binary File tab' to save the file content."),
        };
        let d = rfd::FileDialog::new().set_title("Save As").set_file_name(name).add_filter("Binary Files (*.bin)", &["bin"]).add_filter("Hex Files (*.hex)", &["hex"]).add_filter("Srec Files (*.srec *.s19)", &["srec", "s19"]);
        if let Some(p) = d.save_file() {
            match img.save(&p) {
                Ok(()) => {
                    self.log(INFO, &format!("File saved as {}", p.display()));
                    if self.tab() == 1 {
                        if let Some(f) = &mut self.file {
                            f.dirty = false;
                        }
                    }
                }
                Err(_) => self.pop(ERR, &format!("Unable to save \"{}\" !", p.display())),
            }
        }
    }
    fn compare_docs(&mut self, a: Doc, b: Doc) {
        let (sa, sb) = (a.img.start(), b.img.start());
        self.log(
            INFO,
            &format!("Comparison: [{}] with address range [0x{sa:08X} 0x{:08X}] Vs [{}] with address range [0x{sb:08X} 0x{:08X}]", a.name, a.img.end(), b.name, b.img.end()),
        );
        let first = (sa..a.img.end()).find(|&x| match (a.img.get(x), b.img.get(x - sa + sb)) {
            (Some(p), Some(q)) => p != q,
            _ => false,
        });
        let (la, lb) = (a.img.end() - sa, b.img.end() - sb);
        if la != lb {
            self.log(WARN, "The sizes of the two files are different!");
            let (x, y, s) = if la > lb { (sa + lb, a.img.end(), &b) } else { (sb + la, b.img.end(), &a) };
            let t = format!("Address range [0x{x:08X} 0x{y:08X}] (purple colored) is not available in [{}]", s.name);
            self.log(GONE, &t);
        }
        match first {
            Some(x) => self.boxed(ERR, &format!("1st difference found @: 0x{x:08X}\nAll the different data blocks are red colored in [{}].", a.name)),
            None if la == lb => {
                let t = format!("[{}] and [{}] have the same content.", a.name, b.name);
                self.pop(OK, &t);
            }
            None => {}
        }
        self.cmp = Some(Cmp { a, b });
        self.views[2] = Default::default();
        self.views[3] = Default::default();
        self.tabs(2);
    }

    // ---- chip
    pub fn connect(&mut self) {
        let (cfg, lp) = (self.cfg.link(), self.cfg.low_power);
        let (a, n) = (self.addr(), self.size());
        self.tabs(0);
        self.work.run(move |t, out| {
            if ops::connect(t, out, &cfg, lp) {
                let t = t.as_mut().unwrap();
                if matches!(stm32_core::flash::read_protection(&mut *t.link, &t.info), Ok(0)) || a >= 0x2000_0000 {
                    ops::ram_dump(t, out, a, n);
                } else {
                    out.send(Msg::Log("Can not read memory!\nDisable Read Out Protection and retry.".into(), ERR, true));
                }
                ops::state(t, out);
            }
        });
    }
    fn disconnect(&mut self) {
        if self.info.is_none() {
            return;
        }
        self.work.run(|t, out| {
            // thả cho chương trình chạy tiếp như khi rút ST-LINK
            if let Some(mut t) = t.take() {
                let _ = t.link.run();
            }
            out.log(INFO, "Disconnected from device.");
            out.send(Msg::Lost);
        });
    }
    fn size(&self) -> usize {
        (hex(self.form.text("1024")).unwrap_or(0x1000) as usize).clamp(1, 16 << 20)
    }
    /// Chạy một việc cần chip; chưa nối thì nối trước, như bản gốc.
    pub fn with_target(&mut self, f: impl FnOnce(&mut stm32_core::Target, &ops::Out) + Send + 'static) {
        if self.info.is_none() {
            self.connect();
        }
        self.work.run(move |t, out| {
            if let Some(t) = t {
                f(t, out);
                ops::state(t, out);
            }
        });
    }
    pub fn reload(&mut self) {
        let (a, n) = (self.addr(), self.size());
        if self.info.is_some() {
            self.work.run(move |t, out| {
                if let Some(t) = t {
                    ops::ram_dump(t, out, a, n);
                    ops::state(t, out);
                }
            });
        }
    }
    fn erase_chip(&mut self) {
        self.confirm("A full chip erase will be performed. Do you want to continue?", |a| {
            a.with_target(|t, out| {
                if !ops::guard(t, out) {
                    return;
                }
                match t.erase_all() {
                    Ok(()) => out.log(INFO, "Flash memory erased."),
                    Err(e) => {
                        out.log(ERR, e.root_cause().to_string());
                        out.pop(ERR, "Error occured during flash mass erase!");
                    }
                }
            });
            a.flashed = None;
            a.reload();
        });
    }

    fn pump(&mut self) {
        while let Ok(m) = self.work.rx.try_recv() {
            match m {
                Msg::Log(t, k, b) => {
                    if b { self.pop(k, &t) } else { self.log(k, &t) }
                }
                Msg::Step(s, f) => self.dlg.step(s, f),
                Msg::Connected(i, rev) => {
                    self.info = Some(*i);
                    self.rev = rev;
                    self.form.enable("1136", true);
                }
                Msg::Lost => {
                    self.info = None;
                    self.mem = None;
                    self.flashed = None;
                    self.form.enable("1136", false);
                    self.form.check("1136", false);
                    let s = self.tab();
                    self.tabs(s);
                }
                Msg::Mem(a, d) => {
                    if self.mem.as_ref().is_none_or(|m| m.0 != a) {
                        self.views[0] = Default::default();
                    }
                    self.mem = (!d.is_empty()).then_some((a, d));
                    let s = self.tab();
                    self.tabs(s);
                }
                Msg::State(h) => self.halted = h,
                Msg::Core(r, h) => {
                    self.halted = h;
                    self.dlg.core_regs(&r, h);
                }
                Msg::Options(o) => self.options_ready(o),
                Msg::Programmed(ok) => {
                    self.dlg.programmed(ok);
                    if ok {
                        self.flashed = self.file.as_ref().map(|f| f.name.clone());
                        self.form.set("1119", format!("0x{:08X}", self.file.as_ref().map_or(0x0800_0000, |f| f.img.start())));
                        self.tabs(0);
                        self.reload();
                    }
                }
                Msg::Compared(segs) => {
                    if let Some(f) = self.file.clone() {
                        let dev = Doc { path: PathBuf::new(), name: "Device Memory".into(), img: Image { segs }, bin: false, dirty: false };
                        if dev.img.segs == f.img.segs {
                            self.boxed(INFO, "No difference found.\n This file is already downloaded.");
                        } else {
                            self.compare_docs(dev, f);
                        }
                    }
                }
                Msg::NeedUnlock => {
                    self.dlg.programmed(false);
                    self.log(WARN, "Read out protection is activated.");
                    self.confirm("Read out protection is activated.\nDo you want to disable it and program the chip?", |a| {
                        a.with_target(|t, out| {
                            if ops::unlock(t, out) {
                                out.log(OK, "Read out protection disabled.");
                            }
                        });
                        a.reload();
                    });
                }
                Msg::AutoStopped => self.dlg.auto_stopped(),
                Msg::End => self.work.busy = self.work.busy.saturating_sub(1),
            }
        }
    }

    // ---- menu
    fn menus(&self) -> Vec<(&'static str, Vec<MenuItem>)> {
        let i = MenuItem::new;
        let f = self.file.as_ref().map(|f| f.name.clone());
        let with = |a: &str, b: &str| f.as_ref().map_or(b.to_string(), |n| a.replace("%s", n));
        vec![
            (
                "File",
                vec![
                    i("open", "Open file...\tCTRL+O"),
                    i("save", "Save file as...\tCTRL+S"),
                    i("close", "Close File"),
                    MenuItem::sep(),
                    i("cmp2", &with("Compare [%s] with another file", "Compare two files")),
                    MenuItem::sep(),
                    i("exit", "Exit"),
                ],
            ),
            ("Edit", vec![i("cut", "Cut\tCtrl+X"), i("copy", "Copy\tCtrl+C"), i("paste", "Paste\tCtrl+V"), i("del", "Delete\tDel"), i("find", "Find Data\tCtrl+F"), i("fill", "Fill Memory\tCtrl+M")]),
            ("View", vec![i("v1", "Binary File"), i("v0", "Device Memory"), i("vext", "External Memory")]),
            (
                "Target",
                vec![
                    i("connect", "Connect"),
                    i("disconnect", "Disconnect\tCTRL+D"),
                    MenuItem::sep(),
                    i("erase", "Erase Chip\tCTRL+E"),
                    i("b1", "Erase Bank1").on(false),
                    i("b2", "Erase Bank2").on(false),
                    i("sectors", "Erase Sectors..."),
                    MenuItem::sep(),
                    i("program", "Program..."),
                    i("verify", "Program && Verify...\tCTRL+P"),
                    MenuItem::sep(),
                    i("blank", "Blank Check"),
                    i("sum", "Memory Checksum"),
                    i("cmpdev", &with("Compare device memory with [%s]", "Compare device memory with a file")),
                    MenuItem::sep(),
                    i("options", "Option Bytes...\tCTRL+B"),
                    MenuItem::sep(),
                    i("core", "MCU Core..."),
                    MenuItem::sep(),
                    i("auto", "Automatic Mode..."),
                    MenuItem::sep(),
                    i("settings", "Settings..."),
                ],
            ),
            ("ST-LINK", vec![i("fw", "Firmware update"), i("swv", "Printf via SWO viewer")]),
            ("External Loader", vec![i("loader", "Add External Loader")]),
            ("Help", vec![i("manual", "ST-LINK Utility User Manual"), MenuItem::sep(), i("about", "About...")]),
        ]
    }

    pub fn command(&mut self, id: &str, ctx: &egui::Context) {
        match id {
            "open" => {
                if let Some(p) = pick_open("Open") {
                    self.open_file(&p, 0);
                }
            }
            "save" => self.save(),
            "close" => {
                if self.file.take().is_some() {
                    self.log(INFO, "Binary File closed.");
                } else {
                    self.boxed(WARN, "No file loaded!");
                }
                self.cmp = None;
                self.tabs(1);
            }
            "cmp2" => {
                let a = match self.file.clone() {
                    Some(f) => Some(f),
                    None => pick_open("Open").and_then(|p| self.load(&p)),
                };
                if let (Some(a), Some(p)) = (a, pick_open("Open")) {
                    if let Some(b) = self.load(&p) {
                        self.compare_docs(a, b);
                    }
                }
            }
            "exit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "copy" | "cut" => {
                if let Some(t) = self.selected() {
                    ctx.copy_text(t);
                }
            }
            "paste" => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
            "del" => {
                if let Some(a) = self.view().and_then(|v| v.sel) {
                    let w = self.width() as usize;
                    self.write(a, vec![0xff; w]);
                }
            }
            "find" => self.dlg.open_find(),
            "fill" => self.dlg.open_fill(if self.tab() == 1 { self.file.as_ref().map_or(0, |f| f.img.start()) } else { self.addr() }),
            "v0" | "v1" => self.form.select("1085", (id == "v1") as usize),
            "vext" => self.boxed(WARN, "No external memory loaded!"),
            "connect" => self.connect(),
            "disconnect" => self.disconnect(),
            "erase" => self.erase_chip(),
            "sectors" => self.need(|a| a.open_mapping()),
            "program" | "verify" => {
                if self.file.is_none() {
                    let Some(p) = pick_open("Open") else { return };
                    if !self.open_file(&p, 0) {
                        return;
                    }
                }
                if self.file.as_ref().is_some_and(|f| f.dirty) {
                    return self.boxed(INFO, "File is modified.\nPlease save it before start programming.");
                }
                let v = id == "verify";
                self.need(move |a| a.open_download(v));
            }
            "blank" => self.with_target(|t, out| match t.blank_check() {
                Ok(None) => out.pop(OK, "Flash memory is blank."),
                Ok(Some(a)) => out.pop(WARN, format!("Blanck check failed at 0x{a:08X}.")),
                Err(e) => out.pop(ERR, e.to_string()),
            }),
            "sum" => match self.tab() {
                1 if self.file.is_some() => {
                    let f = self.file.as_ref().unwrap();
                    let t = format!("[{}] checksum : 0x{:08X} ", f.name, f.img.checksum());
                    self.pop(NOTE, &t);
                }
                _ => self.with_target(|t, out| ops::checksum(t, out, true)),
            },
            "cmpdev" => {
                if self.file.is_none() {
                    let Some(p) = pick_open("Open") else { return };
                    if !self.open_file(&p, 0) {
                        return;
                    }
                }
                let Some(f) = &self.file else { return };
                let mut segs: Vec<(u32, usize)> = f.img.segs.iter().map(|s| (s.0, s.1.len())).collect();
                if f.bin && f.img.start() < 0x0800_0000 {
                    let a = self.addr();
                    segs = vec![(a, f.img.len())];
                    let d = f.img.segs[0].1.clone();
                    self.file.as_mut().unwrap().img.segs = vec![(a, d)];
                }
                self.with_target(move |t, out| {
                    let r: anyhow::Result<Vec<_>> = segs.into_iter().map(|(a, n)| Ok((a, t.read_vec(a, n)?))).collect();
                    match r {
                        Ok(v) => out.send(Msg::Compared(v)),
                        Err(e) => out.pop(ERR, e.to_string()),
                    }
                });
            }
            "options" => {
                self.dlg.for_auto = false;
                self.read_options();
            }
            "core" => {
                self.dlg.open_core();
                self.with_target(|t, out| {
                    if let Err(e) = ops::core(t, out) {
                        out.pop(ERR, e.to_string());
                    }
                });
            }
            "auto" => self.dlg.open_auto(self.file.as_ref().map(|f| f.path.display().to_string())),
            "settings" => self.open_settings(),
            "fw" => self.boxed(INFO, "Bản Linux không nạp firmware cho ST-LINK.\nHãy dùng STM32CubeProgrammer hoặc STSW-LINK007 của ST (có bản cho Linux)."),
            "swv" => {
                if self.cfg.jtag {
                    self.pop(ERR, "SWV is not supported on JTAG!\nPlease select SWD from Target>Settings menu.");
                } else {
                    self.need(|a| {
                        let i = a.info.as_ref().unwrap();
                        if i.dev.fpec == stm32_core::device::Fpec::V1 && i.dev.dbg_cr() == 0x4001_5804 {
                            let t = format!("{} doesn't support SWV! ", i.dev.family);
                            a.pop(ERR, &t);
                        } else {
                            a.dlg.open_swv();
                        }
                    });
                }
            }
            "loader" => self.dlg.open_loader(),
            "manual" => winkit::open_external("https://www.st.com/resource/en/user_manual/um0892-stm32-stlink-utility-software-description-stmicroelectronics.pdf"),
            "about" => self.dlg.open_about(),
            _ => {}
        }
    }
    fn load(&mut self, p: &Path) -> Option<Doc> {
        Doc::open(p, 0).map_err(|e| self.pop(ERR, &e.to_string())).ok()
    }
    /// Cần đang nối với chip. Nếu chưa thì nối và chờ.
    pub fn need(&mut self, f: impl FnOnce(&mut App) + Send + 'static) {
        if self.info.is_some() {
            return f(self);
        }
        self.connect();
        self.dlg.after_connect = Some(Box::new(f));
    }

    fn view(&mut self) -> Option<&mut grid::View> {
        let t = self.tab();
        match t {
            0 if self.mem.is_some() => Some(&mut self.views[0]),
            1 if self.file.is_some() => Some(&mut self.views[1]),
            _ => None,
        }
    }
    fn byte(&self, a: u32) -> Option<u8> {
        match self.tab() {
            0 => self.mem.as_ref().and_then(|(b, d)| d.get(a.wrapping_sub(*b) as usize).copied()),
            _ => self.file.as_ref().and_then(|f| f.img.get(a)),
        }
    }
    fn selected(&mut self) -> Option<String> {
        let a = self.view()?.sel?;
        let w = self.width();
        (0..w).rev().map(|i| self.byte(a + i).map(|b| format!("{b:02X}"))).collect()
    }
    /// Ghi vào tab đang xem: file thì sửa trong bộ nhớ máy, chip thì ghi thẳng xuống chip.
    pub fn write(&mut self, a: u32, d: Vec<u8>) {
        if self.tab() == 1 {
            if let Some(f) = &mut self.file {
                for (i, b) in d.iter().enumerate() {
                    f.img.set(a + i as u32, *b);
                }
                f.dirty = true;
            }
        } else {
            self.work.run(move |t, out| {
                if let Some(t) = t {
                    if let Err(e) = t.patch(a, &d) {
                        out.log(ERR, e.root_cause().to_string());
                        out.pop(ERR, format!("Failed to write memory @{a:08X}!"));
                    }
                }
            });
            self.reload();
        }
    }
    pub fn find_next(&mut self) {
        let Some((pats, nocase)) = self.find.clone() else { return };
        let (start, end) = match self.tab() {
            0 => self.mem.as_ref().map_or((0, 0), |m| (m.0, m.0 + m.1.len() as u32)),
            _ => self.file.as_ref().map_or((0, 0), |f| (f.img.start(), f.img.end())),
        };
        let from = self.view().and_then(|v| v.sel).map_or(start, |s| s + 1);
        let eq = |a: Option<u8>, b: u8| a.is_some_and(|x| if nocase { x.eq_ignore_ascii_case(&b) } else { x == b });
        let hit = (from..end).find(|&a| pats.iter().any(|p| !p.is_empty() && p.iter().enumerate().all(|(i, &b)| eq(self.byte(a + i as u32), b))));
        match hit {
            Some(a) => {
                let base = start & !15;
                if let Some(v) = self.view() {
                    v.sel = Some(a);
                    v.y = ((a - base) / 16).saturating_sub(3) as f32;
                }
            }
            None => self.boxed(INFO, "Data not found!"),
        }
    }

    // ---- vẽ
    fn toolbar(&mut self, ui: &mut egui::Ui, y: f32, live: bool) -> Option<&'static str> {
        let p = ui.painter().clone();
        let mut hit = None;
        const B: [(&str, &str, &str, f32); 8] = [
            ("open", "172", "Open file...", 0.0),
            ("save", "171", "Save file as...", 31.0),
            ("connect", "174", "Connect to the target.", 70.0),
            ("disconnect", "188", "Disconnect", 101.0),
            ("erase", "179", "Erase chip", 132.0),
            ("verify", "173", "Program & verify.", 163.0),
            ("settings", "175", "Settings", 201.0),
            ("swv", "200", "Printf via SWO viewer", 233.0),
        ];
        for x in [64.0, 196.0] {
            p.vline(x, y + 5.0..=y + 28.0, Stroke::new(1.0, Color32::from_rgb(160, 160, 160)));
        }
        for (id, ic, tip, x) in B {
            let r = Rect::from_min_size(pos2(x, y + 1.0), vec2(31.0, 30.0));
            let q = ui.interact(r, Id::unique(("tb", id)), Sense::click());
            if live && q.hovered() {
                p.rect_filled(r, 0.0, Color32::from_rgb(229, 241, 251));
                winkit::skin::border(&p, r, Color32::from_rgb(153, 209, 255));
            }
            match assets::icon_px(ui.ctx(), &format!("stlink-utility/{ic}"), 24) {
                Some(t) => {
                    let s = t.resolution_vec2().min(vec2(24.0, 24.0));
                    p.image(t.id(), Rect::from_center_size(r.center(), s).round(), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    winkit::skin::text(&p, r.center(), Align2::CENTER_CENTER, &tip[..1], winkit::skin::bold(15.0), Color32::from_rgb(0, 70, 140));
                }
            }
            if live && q.on_hover_text(tip).clicked() {
                hit = Some(id);
            }
        }
        hit
    }

    fn paint(&mut self, ui: &mut egui::Ui, live: bool) {
        let p = ui.painter().clone();
        let f = winkit::skin::ui_font();
        // bảng thông tin chip
        let r = self.form.rect("1039");
        p.rect_filled(r, 0.0, Color32::WHITE);
        let g = Stroke::new(1.0, Color32::from_rgb(240, 240, 240));
        let v = match &self.info {
            Some(i) => [i.dev.family.to_string(), format!("0x{:03X}", i.dev_id), self.rev.clone(), format!("{}KBytes", i.flash_kb)],
            None => Default::default(),
        };
        p.vline(r.left() + 75.5, r.y_range(), g);
        for (k, t) in ["Device", "Device ID", "Revision ID", "Flash size"].iter().enumerate() {
            let y = r.top() + 13.0 * k as f32;
            winkit::skin::text(&p, pos2(r.left() + 7.0, y + 6.5), Align2::LEFT_CENTER, t, f.clone(), winkit::skin::TEXT);
            winkit::skin::text(&p, pos2(r.left() + 81.0, y + 6.5), Align2::LEFT_CENTER, &v[k], f.clone(), winkit::skin::TEXT);
            p.hline(r.x_range(), y + 12.5, g);
        }
        // thanh trạng thái
        let st = [
            (if self.info.is_none() { "Disconnected".into() } else if self.cfg.low_power { "Debug in Low Power mode enabled.".to_string() } else { "Connected via SWD.".into() }, winkit::skin::TEXT),
            (self.info.as_ref().map_or("Device ID : ----------".into(), |i| format!("Device ID:0x{:03X}", i.dev_id)), winkit::skin::TEXT),
            (
                match (self.tab(), &self.info) {
                    (0, None) => " Core State : No Memory Loaded".into(),
                    (0, Some(_)) if !self.form.checked("1136") => " Core State : Live Update Disabled".into(),
                    (0, Some(_)) => format!(" Core State : {}", if self.halted { "Halted" } else { "Running" }),
                    _ => " Core State : No Memory Grid Selected".into(),
                },
                Color32::from_rgb(109, 109, 109),
            ),
        ];
        for (id, (t, c)) in ["1001", "1002", "1006"].iter().zip(st) {
            let r = self.form.rect(id);
            p.rect_filled(r, 0.0, winkit::skin::FACE);
            let (d, l) = (Color32::from_rgb(166, 166, 166), Color32::WHITE);
            p.hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, d));
            p.vline(r.left() + 0.5, r.y_range(), Stroke::new(1.0, d));
            p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, l));
            p.vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0, l));
            p.with_clip_rect(r).text(pos2(r.left() + 5.0, r.center().y), Align2::LEFT_CENTER, t.trim_start(), f.clone(), c);
        }
        // nhãn và bảng dữ liệu
        let (lr, gr, w, tab) = (self.form.rect("1121"), self.form.rect("1071"), self.width(), self.tab());
        let label = |r: Rect, t: &str| {
            p.rect_filled(r, 0.0, winkit::skin::FACE);
            p.hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, Color32::from_rgb(200, 200, 200)));
            p.with_clip_rect(r).text(pos2(r.left() + 2.0, r.center().y), Align2::LEFT_CENTER, t, f.clone(), winkit::skin::TEXT);
        };
        let none = |_: u32| None;
        let mut write = None;
        match tab {
            0 => match &self.mem {
                Some((a, d)) => {
                    label(lr, &format!("Target memory, Address range: [0x{a:08X} 0x{:08X}]", *a as usize + d.len()));
                    let get = |x: u32| d.get(x.wrapping_sub(*a) as usize).copied();
                    write = grid::show(ui, "dev", gr, &grid::Data { start: *a, end: a.saturating_add(d.len() as u32), get: &get, mark: &none }, w, &mut self.views[0], live);
                }
                None => {
                    label(lr, "Device Memory");
                    grid::empty(ui, gr);
                }
            },
            1 => match &self.file {
                Some(doc) => {
                    label(lr, &doc.label());
                    let get = |x: u32| doc.img.get(x);
                    write = grid::show(ui, "file", gr, &grid::Data { start: doc.img.start(), end: doc.img.end(), get: &get, mark: &none }, w, &mut self.views[1], live);
                }
                None => {
                    label(lr, "Binary File");
                    grid::empty(ui, gr);
                }
            },
            _ => {
                if let Some(c) = &self.cmp {
                    let half = |r: Rect, k: f32| Rect::from_min_size(pos2(r.left() + k * (r.width() / 2.0 + 1.0), r.top()), vec2(r.width() / 2.0 - 1.0, r.height())).round();
                    for (k, (x, y)) in [(&c.a, &c.b), (&c.b, &c.a)].into_iter().enumerate() {
                        label(half(lr, k as f32), &x.label());
                        let get = |q: u32| x.img.get(q);
                        let mark = |q: u32| {
                            let v = x.img.get(q)?;
                            match y.img.get(q - x.img.start() + y.img.start()) {
                                None => Some(grid::PURPLE),
                                Some(o) if o != v && k == 0 => Some(grid::RED),
                                _ => None,
                            }
                        };
                        grid::show(ui, ["cmpa", "cmpb"][k], half(gr, k as f32), &grid::Data { start: x.img.start(), end: x.img.end(), get: &get, mark: &mark }, w, &mut self.views[2 + k], live);
                    }
                }
            }
        }
        if let Some((a, d)) = write {
            self.write(a, d);
        }
    }
}

pub fn trace_dir() -> PathBuf {
    assets::data_dir().join("stlink-log")
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _f: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.pump();
        if self.work.busy == 0 {
            if let Some(f) = self.dlg.after_connect.take() {
                if self.info.is_some() {
                    f(self);
                }
            }
        }
        let modal = self.msg.is_some() || self.dlg.any();
        let live = !modal && self.work.busy == 0;
        let full = Rect::from_min_size(pos2(0.0, 0.0), ctx.content_rect().size());
        ui.painter().rect_filled(full, 0.0, winkit::skin::FACE);
        let bar = Rect::from_min_size(full.min, vec2(full.width(), 20.0));
        let menu_open = self.menu.is_open();

        let mut cmd: Option<String> = None;
        if live {
            const K: [(Modifiers, Key, &str); 14] = [
                (Modifiers::COMMAND, Key::O, "open"),
                (Modifiers::COMMAND, Key::S, "save"),
                (Modifiers::COMMAND, Key::D, "disconnect"),
                (Modifiers::COMMAND, Key::E, "erase"),
                (Modifiers::COMMAND, Key::P, "verify"),
                (Modifiers::COMMAND, Key::B, "options"),
                (Modifiers::COMMAND, Key::F, "find"),
                (Modifiers::COMMAND, Key::M, "fill"),
                (Modifiers::ALT, Key::S, "settings"),
                (Modifiers::NONE, Key::F3, "next"),
                (Modifiers::NONE, Key::F5, "reload"),
                (Modifiers::NONE, Key::Delete, "del"),
                (Modifiers::COMMAND, Key::C, "copy"),
                (Modifiers::COMMAND, Key::X, "cut"),
            ];
            let typing = ctx.egui_wants_keyboard_input();
            for (m, k, id) in K {
                if typing && matches!(id, "del" | "copy" | "cut") {
                    continue;
                }
                if ctx.input_mut(|i| i.consume_key(m, k)) {
                    cmd = Some(id.into());
                }
            }
            if !typing {
                for e in ctx.input(|i| i.events.clone()) {
                    match e {
                        egui::Event::Copy => cmd = Some("copy".into()),
                        egui::Event::Paste(t) => {
                            let w = self.width() as usize;
                            if let (Some(a), Some(x)) = (self.view().and_then(|v| v.sel), hex(&t)) {
                                self.write(a, x.to_le_bytes()[..w].to_vec());
                            }
                        }
                        _ => {}
                    }
                }
            }
            if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
                self.open_file(&p, 0);
            }
        }
        let body = Rect::from_min_max(pos2(0.0, 20.0), full.max);
        self.form.show_ctl("1136", self.tab() == 0);
        let evs = self.form.show(ui, body, live && !menu_open);
        ui.painter().hline(body.x_range(), body.top() + 0.5, Stroke::new(1.0, Color32::from_rgb(215, 215, 215)));
        if let Some(id) = self.toolbar(ui, body.top(), live && !menu_open) {
            cmd = Some(id.into());
        }
        self.paint(ui, live && !menu_open);
        let menus = self.menus();
        if let Some(id) = self.menu.bar(ui, bar, &menus, live) {
            cmd = Some(id);
        }
        // chuột phải trên tab
        let tr = self.form.rect("1085");
        if live && ctx.input(|i| i.pointer.secondary_clicked()) {
            if let Some(q) = ctx.input(|i| i.pointer.interact_pos()).filter(|q| tr.contains(*q)) {
                self.menu_for = self.tab();
                self.menu.close();
                self.popup = Some(q);
            }
        }
        if let Some(q) = self.popup {
            let i = MenuItem::new;
            let items = if self.menu_for == 0 {
                vec![i("connect", "Connect"), i("disconnect", "Disconnect"), i("save", "Save to file")]
            } else {
                vec![i("open", "Open file"), i("save", "Save as"), i("close", "Close file")]
            };
            if !self.ctx_menu.is_open() {
                self.ctx_menu.popup_at(q);
            }
            let hit = self.ctx_menu.popup(&ctx, &items, Skin::Win10);
            if !self.ctx_menu.is_open() {
                self.popup = None;
                self.menu_for = 9;
            }
            cmd = hit.or(cmd);
        }
        for e in evs {
            match e {
                Ev::Change(id) if id == "1055" => self.cfg.width = self.form.sel("1055"),
                Ev::Enter(id) if id == "1119" || id == "1024" => {
                    let a = self.addr();
                    self.form.set("1119", format!("0x{a:08X}"));
                    let has = self.form.s("1119").items.iter().any(|x| hex(x) == Some(a));
                    if !has {
                        self.form.s("1119").items.push(format!("0x{a:08X}"));
                    }
                    if self.tab() == 0 {
                        self.reload();
                    } else if let Some(v) = self.file.as_ref().map(|f| f.img.start() & !15) {
                        self.views[1].y = (a.saturating_sub(v) / 16) as f32;
                    }
                }
                Ev::Change(id) if id == "1119" && self.form.st["1119"].sel.is_some() => self.reload(),
                _ => {}
            }
        }
        match cmd.as_deref() {
            Some("next") => self.find_next(),
            Some("reload") => self.reload(),
            Some(c) => {
                let c = c.to_string();
                self.command(&c, &ctx);
            }
            None => {}
        }
        // cập nhật trực tiếp
        if self.form.checked("1136") && self.info.is_some() && self.work.busy == 0 {
            if self.live_at.elapsed().as_millis() > 500 {
                self.live_at = std::time::Instant::now();
                self.reload();
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        if self.msg.is_none() {
            self.dialogs(&ctx);
        }
        if let Some((tag, a)) = message_box(&ctx, &mut self.msg) {
            if tag == "pending" {
                if let (Answer::Yes, Some(f)) = (a, self.pending.take()) {
                    f(self);
                }
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            assets::save_config("stlink.json", &self.cfg);
            self.work.finish();
        }
    }
}

fn main() -> eframe::Result {
    let mut open = None;
    for a in std::env::args().skip(1) {
        if a == "--chip-ao" {
            std::env::set_var("STM32_CHIP_AO", "1");
        } else {
            open = Some(PathBuf::from(a));
        }
    }
    winkit::run(TITLE, "stlink-utility", vec2(816.0, 527.0), vec2(640.0, 440.0), move |cc| App::new(cc, open))
}
