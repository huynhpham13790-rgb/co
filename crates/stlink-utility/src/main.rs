//! STM32 ST-LINK Utility cho Linux: cùng menu, hộp thoại và nhật ký với bản 4.1.0 của ST.
mod dialogs;
mod grid;
mod ops;

use dialogs::Dialogs;
use egui::{pos2, vec2, Align2, Color32, Id, Key, Modifiers, Rect, Sense, Stroke, ViewportCommand};
use ops::{Msg, Worker, ERR, GONE, INFO, NOTE, OK, WARN};
use std::path::{Path, PathBuf};
use stm32_core::{ConnectCfg, Image, Info, Mode, ResetKind};
use winkit::{assets, message_box, Answer, Buttons, Ev, Form, MenuItem, MenuState, MsgBox, MsgIcon, Skin};

pub const TITLE: &str = "STM32 ST-LINK Utility";
const TOPS: [&str; 7] = ["File", "Edit", "View", "Target", "ST-LINK", "External Loader", "Help"];
const BAD_VALUE: &str = "Please enter a correct value!";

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
    /// Mục Reset Mode trong Settings.
    pub fn reset_kind(&self) -> ResetKind {
        [ResetKind::System, ResetKind::Hardware, ResetKind::Core][self.reset.min(2)]
    }
}

/// Giờ sửa và cỡ của file trên đĩa.
type Stamp = Option<(std::time::SystemTime, u64)>;
fn stamp(p: &Path) -> Stamp {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Các ô dán vào: số hex cách nhau bằng khoảng trắng. Số dài hơn ô thì trải ra nhiều ô.
fn cells(t: &str, w: u32) -> Option<Vec<u8>> {
    let mut v = vec![];
    for x in t.split_whitespace() {
        let d = x.strip_prefix("0x").or(x.strip_prefix("0X")).unwrap_or(x);
        let n = (d.len().div_ceil(2) as u32).next_multiple_of(w) as usize;
        v.extend(&u32::from_str_radix(d, 16).ok()?.to_le_bytes()[..n.min(4)]);
    }
    (!v.is_empty()).then_some(v)
}

/// Địa chỉ khớp đầu tiên kể từ from, hết dữ liệu thì tìm lại từ đầu.
fn search(segs: &[(u32, Vec<u8>)], pats: &[Vec<u8>], nocase: bool, from: u32) -> Option<u32> {
    let at = |d: &[u8]| pats.iter().any(|p| !p.is_empty() && d.get(..p.len()).is_some_and(|x| if nocase { x.eq_ignore_ascii_case(p) } else { x == p }));
    let hits = |lo: u32| segs.iter().find_map(|(a, d)| (lo.saturating_sub(*a) as usize..d.len()).find(|&i| at(&d[i..])).map(|i| a + i as u32));
    hits(from).or_else(|| hits(0))
}

#[derive(Clone)]
pub struct Doc {
    pub path: PathBuf,
    pub name: String,
    pub img: Image,
    pub bin: bool,
    pub dirty: bool,
    stamp: Stamp,
}
impl Doc {
    pub fn open(p: &Path, base: u32) -> anyhow::Result<Doc> {
        // lấy trước khi đọc: file bị ghi giữa chừng thì lần kiểm tra sau vẫn thấy khác
        let stamp = stamp(p);
        let bin = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin"));
        Ok(Doc { path: p.into(), name: p.file_name().unwrap_or_default().to_string_lossy().into(), img: Image::load(p, base)?, bin, dirty: false, stamp })
    }
    /// File trên đĩa khác lúc mở. File đã bị xóa thì dùng tiếp bản đang có.
    fn changed(&self) -> bool {
        let s = stamp(&self.path);
        s.is_some() && s != self.stamp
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
    /// Dữ liệu trước lần đọc mới nhất của LiveUpdate, để tô đỏ chỗ vừa đổi.
    old: Vec<u8>,
    flashed: Option<String>,
    pub file: Option<Doc>,
    cmp: Option<Cmp>,
    views: [grid::View; 4],
    /// Bảng đang chọn ở tab so sánh: 0 bên trái, 1 bên phải.
    side: usize,
    pub dlg: Dialogs,
    /// Hộp Download đang mở bằng "Program & Verify".
    pub dlg_verify: bool,
    live_at: std::time::Instant,
    /// Việc chờ người dùng đồng ý.
    pub pending: Option<Box<dyn FnOnce(&mut App, bool) + Send>>,
    /// Đóng chương trình khi việc đang chạy xong.
    quit: bool,
    /// Đã đồng ý bỏ các sửa đổi chưa lưu khi thoát.
    leave: bool,
    pub find: Option<(Vec<Vec<u8>>, bool)>,
    trace: Option<PathBuf>,
}

pub fn hex(s: &str) -> Option<u32> {
    let t = s.trim();
    t.strip_prefix("0x").or(t.strip_prefix("0X")).map_or_else(|| u32::from_str_radix(t, 16).ok(), |h| u32::from_str_radix(h, 16).ok())
}
pub fn pick_open(title: &str) -> Option<PathBuf> {
    winkit::FileDialog::new().set_title(title).add_filter("Supported Files (*.bin *.hex *.srec *.s19)", &["bin", "hex", "srec", "s19", "BIN", "HEX", "S19"]).add_filter("All Files (*.*)", &["*"]).pick_file()
}

impl App {
    fn new(ctx: &egui::Context, cfg: Cfg, open: Option<PathBuf>) -> Self {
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
            work: Worker::new(ctx),
            msg: None,
            info: None,
            rev: String::new(),
            halted: true,
            mem: None,
            old: vec![],
            flashed: None,
            file: None,
            cmp: None,
            views: Default::default(),
            side: 0,
            dlg: Dialogs::default(),
            dlg_verify: false,
            live_at: std::time::Instant::now(),
            pending: None,
            quit: false,
            leave: false,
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
        // không đè lên câu hỏi đang chờ trả lời
        if self.msg.is_some() && self.pending.is_some() {
            return;
        }
        let (i, title) = match kind {
            WARN => (MsgIcon::Warning, "Warning"),
            ERR | GONE => (MsgIcon::Error, "Error"),
            _ => (MsgIcon::Info, "Information"),
        };
        self.msg = Some(MsgBox::new(i, title, t));
    }
    pub fn confirm(&mut self, t: &str, f: impl FnOnce(&mut App) + Send + 'static) {
        self.pending = Some(Box::new(|a, yes| if yes { f(a) }));
        self.msg = Some(MsgBox::new(MsgIcon::Warning, TITLE, t).buttons(Buttons::OkCancel, "pending"));
    }
    /// Câu hỏi Yes/No mà trả lời No cũng có việc phải làm.
    pub fn ask(&mut self, t: &str, f: impl FnOnce(&mut App, bool) + Send + 'static) {
        self.pending = Some(Box::new(f));
        self.msg = Some(MsgBox::new(MsgIcon::Warning, TITLE, t).buttons(Buttons::YesNo, "pending"));
    }
    /// Hỏi trước khi bỏ các sửa đổi chưa lưu của file đang mở.
    pub fn drop_edits(&mut self, f: impl FnOnce(&mut App) + Send + 'static) {
        match &self.file {
            Some(d) if d.dirty => {
                let t = format!("[{}] is modified.\nDo you want to continue without saving it?", d.name);
                self.confirm(&t, f)
            }
            _ => f(self),
        }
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
    /// Nạp lại nếu file trên đĩa mới hơn bản đang mở, ví dụ vừa dịch lại. false nếu đọc không được.
    pub fn sync_file(&mut self) -> bool {
        let Some(f) = self.file.as_ref().filter(|f| f.changed()) else { return true };
        match Doc::open(&f.path, f.img.start()) {
            Ok(d) => {
                self.log(INFO, &format!("[{}] was changed on the disk and has been reloaded.", d.name));
                self.log(INFO, &format!("[{}] checksum : 0x{:08X} ", d.name, d.img.checksum()));
                self.file = Some(d);
                true
            }
            Err(e) => {
                self.pop(ERR, &e.to_string());
                false
            }
        }
    }
    /// Làm f với nội dung mới nhất của file. File vừa bị sửa ở đây vừa đổi trên đĩa thì hỏi.
    fn fresh(&mut self, f: impl FnOnce(&mut App) + Send + 'static) {
        match &self.file {
            Some(d) if d.dirty && d.changed() => {
                let t = format!("[{}] was changed on the disk.\nDo you want to reload it and lose your modifications?", d.name);
                self.ask(&t, move |a, yes| {
                    if let (false, Some(d)) = (yes, &mut a.file) {
                        d.stamp = stamp(&d.path);
                    }
                    if a.sync_file() {
                        f(a);
                    }
                });
            }
            _ => {
                if self.sync_file() {
                    f(self);
                }
            }
        }
    }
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
                // dữ liệu thô mang tên .elf thì lần sau mở ra sẽ báo file hỏng
                Some(f) if f.path.extension().is_some_and(|e| ["elf", "axf", "out"].iter().any(|x| e.eq_ignore_ascii_case(x))) => (f.img.clone(), Path::new(&f.name).with_extension("bin").display().to_string()),
                Some(f) => (f.img.clone(), f.name.clone()),
                None => return self.boxed(WARN, "There's no loaded Binary File to save."),
            },
            _ => return self.boxed(INFO, "Please select 'Device Memory tab' to save target memory content into a file or 'Binary File tab' to save the file content."),
        };
        let mut d = winkit::FileDialog::new().set_title("Save As").set_file_name(name).add_filter("Binary Files (*.bin)", &["bin"]).add_filter("Hex Files (*.hex)", &["hex"]).add_filter("Srec Files (*.srec *.s19)", &["srec", "s19"]);
        let is_file = self.tab() == 1;
        if let Some(dir) = self.file.as_ref().and_then(|f| f.path.parent()).filter(|_| is_file) {
            d = d.set_directory(dir);
        }
        let Some(p) = d.save_file() else { return };
        let flat = (img.end() - img.start()) as usize;
        let text = p.extension().is_some_and(|e| ["hex", "s19", "srec"].iter().any(|x| e.eq_ignore_ascii_case(x)));
        if !text && flat > img.len() + (1 << 20) {
            let t = format!("There are gaps between the data segments.\nThe binary file will be {} MBytes. Do you want to continue?", flat >> 20);
            self.confirm(&t, move |a| a.save_to(&p, &img, is_file));
        } else {
            self.save_to(&p, &img, is_file);
        }
    }
    fn save_to(&mut self, p: &Path, img: &Image, is_file: bool) {
        if img.save(p).is_err() {
            return self.pop(ERR, &format!("Unable to save \"{}\" !", p.display()));
        }
        self.log(INFO, &format!("File saved as {}", p.display()));
        if is_file {
            // từ đây tab này là file vừa lưu
            match Doc::open(p, img.start()) {
                Ok(d) => self.file = Some(d),
                Err(_) => self.file.iter_mut().for_each(|f| f.dirty = false),
            }
            self.tabs(1);
        }
    }
    fn compare_docs(&mut self, a: Doc, b: Doc) {
        let (sa, sb) = (a.img.start(), b.img.start());
        self.log(
            INFO,
            &format!("Comparison: [{}] with address range [0x{sa:08X} 0x{:08X}] Vs [{}] with address range [0x{sb:08X} 0x{:08X}]", a.name, a.img.end(), b.name, b.img.end()),
        );
        let first = a.img.segs.iter().find_map(|(at, d)| (0..d.len()).find(|&i| b.img.get((at - sa + i as u32).wrapping_add(sb)).is_some_and(|q| q != d[i])).map(|i| at + i as u32));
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
        let (cfg, kind, lp) = (self.cfg.link(), self.cfg.reset_kind(), self.cfg.low_power);
        let (a, n) = (self.addr(), self.size());
        self.tabs(0);
        self.work.run(move |slot, out| {
            if ops::connect(slot, out, &cfg, kind, lp) {
                let t = slot.as_mut().unwrap();
                if matches!(stm32_core::flash::read_protection(&mut *t.link, &t.info), Ok(0)) || a >= 0x2000_0000 {
                    ops::ram_dump(t, out, a, n);
                } else {
                    out.send(Msg::Log("Can not read memory!\nDisable Read Out Protection and retry.".into(), ERR, true));
                }
                ops::state(slot, out);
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
    /// Vùng nhớ ghi ở hai ô Address và Size; ghi sai thì báo.
    fn zone(&mut self) -> Option<(u32, usize)> {
        let z = hex(self.form.text("1119")).zip(hex(self.form.text("1024"))).filter(|(a, n)| (1..=16 << 20).contains(n) && *a as u64 + *n as u64 <= 1 << 32);
        if z.is_none() {
            self.boxed(WARN, BAD_VALUE);
        }
        z.map(|(a, n)| (a, n as usize))
    }
    /// Người dùng bấm Enter ở ô Address, Size hoặc F5.
    fn refresh(&mut self) {
        if self.zone().is_none() {
            return;
        }
        if self.info.is_some() {
            self.reload();
        } else if self.tab() == 0 {
            self.connect();
        }
    }
    /// Chạy một việc cần chip; chưa nối thì nối trước, như bản gốc.
    pub fn with_target(&mut self, f: impl FnOnce(&mut stm32_core::Target, &ops::Out) + Send + 'static) {
        if self.info.is_none() {
            self.connect();
        }
        self.work.run(move |slot, out| {
            match slot {
                Some(t) => f(t, out),
                // hộp Download đang chờ kết quả
                None => out.send(Msg::Programmed(false)),
            }
            ops::state(slot, out);
        });
    }
    /// Việc ghi flash: chip đang khóa thì hỏi rồi mới làm.
    pub fn with_flash(&mut self, zones: impl FnOnce(&stm32_core::Target) -> Vec<(u32, u32)> + Send + 'static, f: impl FnOnce(&mut stm32_core::Target, &ops::Out) + Send + 'static) {
        self.with_target(move |t, out| {
            let z = zones(t);
            ops::guarded(t, out, &z, Box::new(f));
        });
    }
    pub fn reload(&mut self) {
        let (a, n) = (self.addr(), self.size());
        if self.info.is_some() {
            self.work.run(move |slot, out| {
                if let Some(t) = slot {
                    ops::ram_dump(t, out, a, n);
                }
                ops::state(slot, out);
            });
        }
    }
    fn erase_chip(&mut self) {
        self.confirm("A full chip erase will be performed. Do you want to continue?", |a| {
            a.with_flash(|t| vec![ops::whole(t)], |t, out| match t.erase_all() {
                Ok(()) => out.log(INFO, "Flash memory erased."),
                Err(e) => {
                    out.log(ERR, e.root_cause().to_string());
                    out.pop(ERR, "Error occured during flash mass erase!");
                }
            });
            a.flashed = None;
            a.reload();
        });
    }

    fn pump(&mut self) {
        loop {
            let m = match self.work.rx.try_recv() {
                Ok(m) => m,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    // luồng làm việc chết thì không còn gì để chờ, nếu không cửa sổ không đóng được
                    self.work.busy = 0;
                    self.info = None;
                    break;
                }
            };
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
                    self.old.clear();
                    let s = self.tab();
                    self.tabs(s);
                }
                Msg::Live(a, d) => {
                    if let Some(m) = self.mem.as_mut().filter(|m| m.0 == a) {
                        self.old = std::mem::replace(&mut m.1, d);
                    }
                }
                Msg::LiveOff => self.form.check("1136", false),
                Msg::Firmware(serial, v) => self.dlg.firmware(&serial, v),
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
                        let dev = Doc { path: PathBuf::new(), name: "Device Memory".into(), img: Image { segs }, bin: false, dirty: false, stamp: None };
                        if dev.img.segs == f.img.segs {
                            self.boxed(INFO, "No difference found.\n This file is already downloaded.");
                        } else {
                            self.compare_docs(dev, f);
                        }
                    }
                }
                Msg::NeedUnlock(read, act) => {
                    let (t, q) = if read {
                        ("Read out protection is activated.", "Do you want to disable it and continue?\nAll the flash memory will be erased.")
                    } else {
                        ("Some flash pages are write protected.", "Do you want to disable the write protection and continue?\nIt will be restored at the end.")
                    };
                    self.log(WARN, t);
                    self.ask(&format!("{t}\n{q}"), |a, yes| {
                        if yes {
                            a.with_target(move |t, out| ops::unlocked(t, out, act));
                            a.reload();
                        } else {
                            a.dlg.programmed(false);
                        }
                    });
                }
                Msg::AutoStopped => self.dlg.auto_stopped(),
                Msg::End(true) => self.work.quiet = false,
                Msg::End(false) => self.work.busy = self.work.busy.saturating_sub(1),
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
            "open" => self.drop_edits(|a| {
                if let Some(p) = pick_open("Open") {
                    a.open_file(&p, 0);
                }
            }),
            "save" => self.save(),
            "close" => self.drop_edits(|a| {
                if a.file.take().is_some() {
                    a.log(INFO, "Binary File closed.");
                } else {
                    a.boxed(WARN, "No file loaded!");
                }
                a.cmp = None;
                a.tabs(1);
            }),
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
            "exit" => ctx.send_viewport_cmd(ViewportCommand::Close),
            "copy" | "cut" | "del" => {
                if let Some(t) = self.selected().filter(|_| id != "del") {
                    ctx.copy_text(t);
                }
                let w = self.width();
                if let Some((a, n)) = self.view().and_then(|v| v.range(w)).filter(|_| id != "copy") {
                    self.write(a, vec![0xff; n as usize]);
                }
            }
            "paste" => ctx.send_viewport_cmd(ViewportCommand::RequestPaste),
            "find" => self.dlg.open_find(),
            "fill" if self.tab() > 1 => self.boxed(INFO, "Please select 'Device Memory tab' or 'Binary File tab' first."),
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
                let v = id == "verify";
                self.fresh(move |a| {
                    if a.file.as_ref().is_some_and(|f| f.dirty) {
                        return a.boxed(INFO, "File is modified.\nPlease save it before start programming.");
                    }
                    a.need(move |a| a.open_download(v));
                });
            }
            "blank" => self.with_target(|t, out| match t.blank_check() {
                Ok(None) => out.pop(OK, "Flash memory is blank."),
                Ok(Some(a)) => out.pop(WARN, format!("Blanck check failed at 0x{a:08X}.")),
                Err(e) => out.pop(ERR, e.to_string()),
            }),
            // vùng cần tính là hai ô Address và Size, dù đang xem tab nào
            "sum" => {
                if let Some(z) = self.zone() {
                    self.with_target(move |t, out| ops::checksum(t, out, Some(z)));
                }
            }
            "cmpdev" => {
                if self.file.is_none() {
                    let Some(p) = pick_open("Open") else { return };
                    if !self.open_file(&p, 0) {
                        return;
                    }
                }
                self.fresh(App::compare_device);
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
    fn compare_device(&mut self) {
        let a = self.addr();
        let Some(f) = &mut self.file else { return };
        if f.bin && f.img.start() < 0x0800_0000 {
            f.img.segs[0].0 = a;
        }
        let segs: Vec<(u32, usize)> = f.img.segs.iter().map(|s| (s.0, s.1.len())).collect();
        self.with_target(move |t, out| {
            let r: anyhow::Result<Vec<_>> = segs.into_iter().map(|(a, n)| Ok((a, t.read_vec(a, n)?))).collect();
            match r {
                Ok(v) => out.send(Msg::Compared(v)),
                Err(e) => out.pop(ERR, e.to_string()),
            }
        });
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
            2 if self.cmp.is_some() => Some(&mut self.views[2 + self.side]),
            _ => None,
        }
    }
    /// Dữ liệu của bảng đang xem.
    fn segs(&self) -> &[(u32, Vec<u8>)] {
        match self.tab() {
            0 => self.mem.as_slice(),
            1 => self.file.as_ref().map_or(&[], |f| &f.img.segs),
            _ => self.cmp.as_ref().map_or(&[], |c| if self.side == 0 { &c.a.img.segs } else { &c.b.img.segs }),
        }
    }
    fn byte(&self, a: u32) -> Option<u8> {
        self.segs().iter().find_map(|s| s.1.get(a.checked_sub(s.0)? as usize).copied())
    }
    /// Chữ của các ô đang chọn: ô cách nhau bằng tab, mỗi hàng của bảng một dòng.
    fn selected(&mut self) -> Option<String> {
        let w = self.width();
        let (a, n) = self.view()?.range(w)?;
        let mut s = String::new();
        for c in (a..a.saturating_add(n)).step_by(w as usize) {
            if c != a {
                s.push(if c % 16 == 0 { '\n' } else { '\t' });
            }
            s.extend((0..w).rev().filter_map(|i| self.byte(c + i)).map(|b| format!("{b:02X}")));
        }
        (!s.trim().is_empty()).then_some(s)
    }
    fn paste(&mut self, t: &str) {
        let w = self.width();
        let end = self.segs().last().map_or(0, |s| s.0 as u64 + s.1.len() as u64);
        let Some((a, _)) = self.view().and_then(|v| v.range(w)) else { return };
        match cells(t, w) {
            Some(mut d) => {
                d.truncate(end.saturating_sub(a as u64) as usize);
                self.write(a, d);
            }
            None => self.boxed(WARN, BAD_VALUE),
        }
    }
    /// Ghi vào tab đang xem: file thì sửa trong bộ nhớ máy, chip thì ghi thẳng xuống chip.
    pub fn write(&mut self, a: u32, d: Vec<u8>) {
        if d.is_empty() {
            return;
        }
        if self.tab() == 1 {
            if let Some(f) = &mut self.file {
                for (i, b) in d.iter().enumerate() {
                    f.img.set(a + i as u32, *b);
                }
                f.dirty = true;
            }
        } else if self.tab() == 0 {
            let z = (a, d.len() as u32);
            self.with_flash(
                move |_| vec![z],
                move |t, out| {
                    if let Err(e) = t.patch(a, &d) {
                        out.log(ERR, e.root_cause().to_string());
                        out.pop(ERR, format!("Failed to write memory @{a:08X}!"));
                    }
                },
            );
            self.reload();
        }
    }
    /// Điền dữ liệu vào tab đang xem. false nếu vùng cần điền không hợp lệ.
    pub fn fill(&mut self, a: u32, d: Vec<u8>) -> bool {
        let ok = match (self.tab(), &self.file, &self.info) {
            (1, None, _) => {
                self.boxed(WARN, "No file loaded!");
                return false;
            }
            (1, Some(f), _) => a >= f.img.start() && a as u64 + d.len() as u64 <= f.img.end() as u64,
            (_, _, Some(i)) => ops::can_fill(i.flash_kb, a, d.len()),
            // chưa nối thì chưa biết flash bao nhiêu, nối xong mới kiểm tra được
            _ => {
                self.need(move |app| {
                    app.fill(a, d);
                });
                return true;
            }
        };
        if ok {
            self.write(a, d);
        } else {
            self.boxed(WARN, "The memory range to fill is not valid!");
        }
        ok
    }
    /// Tìm từ sau ô đang chọn, hết thì quay lại từ đầu. restart: tìm từ đầu.
    pub fn find_next(&mut self, restart: bool) {
        let Some((pats, nocase)) = self.find.clone() else { return };
        let sel = self.view().and_then(|v| v.sel).filter(|_| !restart);
        let from = sel.map_or(0, |s| s.saturating_add(1));
        match search(self.segs(), &pats, nocase, from) {
            Some(a) => {
                let base = self.segs()[0].0 & !15;
                if let Some(v) = self.view() {
                    v.go(a);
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
            (if self.info.is_none() { "Disconnected".into() } else if self.cfg.low_power { "Debug in Low Power mode enabled.".to_string() } else if self.cfg.jtag { "Connected via JTAG.".into() } else { "Connected via SWD.".into() }, winkit::skin::TEXT),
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
                    let mark = |x: u32| {
                        let i = x.wrapping_sub(*a) as usize;
                        self.old.get(i).is_some_and(|o| d.get(i).is_some_and(|n| n != o)).then_some(grid::RED)
                    };
                    write = grid::show(ui, "dev", gr, &grid::Data { start: *a, end: a.saturating_add(d.len() as u32), get: &get, mark: &mark }, w, &mut self.views[0], live);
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
                        let was = self.views[2 + k].range(w);
                        grid::show(ui, ["cmpa", "cmpb"][k], half(gr, k as f32), &grid::Data { start: x.img.start(), end: x.img.end(), get: &get, mark: &mark }, w, &mut self.views[2 + k], live);
                        if self.views[2 + k].range(w) != was {
                            self.side = k;
                        }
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
        self.frame(ui);
    }
}

impl App {
    fn frame(&mut self, ui: &mut egui::Ui) {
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
            const K: [(Modifiers, Key, &str); 12] = [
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
            ];
            // đang gõ trong ô nhập hoặc chọn chữ trong nhật ký thì phím sửa không thuộc về bảng
            let log = self.form.focus_memo.is_some() || ctx.plugin_opt::<egui::text_selection::LabelSelectionState>().is_some_and(|p| p.lock().has_selection());
            let typing = log || ctx.text_edit_focused();
            for (m, k, id) in K {
                if typing && id == "del" {
                    continue;
                }
                if ctx.input_mut(|i| i.consume_key(m, k)) {
                    cmd = Some(id.into());
                }
            }
            if cmd.as_deref() == Some("settings") {
                ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_))));
            }
            self.menu.accel(&ctx, &TOPS);
            if !typing {
                for e in ctx.input(|i| i.events.clone()) {
                    match e {
                        // egui đổi Ctrl+C, X, V thành sự kiện riêng, không phải phím
                        egui::Event::Copy => cmd = Some("copy".into()),
                        egui::Event::Cut => cmd = Some("cut".into()),
                        egui::Event::Paste(t) => self.paste(&t),
                        _ => {}
                    }
                }
            }
            if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())) {
                self.drop_edits(move |a| {
                    a.open_file(&p, 0);
                });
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
                Ev::Change(id) if id == "1136" => self.old.clear(),
                Ev::Change(id) if id == "1119" && (self.form.st["1119"].sel.is_none() || self.tab() == 0 && self.info.is_none()) => {}
                Ev::Change(id) if id == "1024" => {} // gõ xong bấm Enter mới đọc lại
                Ev::Enter(id) | Ev::Change(id) if id == "1119" || id == "1024" => {
                    let Some((a, _)) = self.zone() else { continue };
                    self.form.set("1119", format!("0x{a:08X}"));
                    let has = self.form.s("1119").items.iter().any(|x| hex(x) == Some(a));
                    if !has {
                        self.form.s("1119").items.push(format!("0x{a:08X}"));
                    }
                    if self.tab() == 0 {
                        self.refresh();
                    } else if let Some(v) = self.file.as_ref().map(|f| f.img.start() & !15) {
                        self.views[1].y = (a.saturating_sub(v) / 16) as f32;
                    }
                }
                _ => {}
            }
        }
        match cmd.as_deref() {
            Some("next") => self.find_next(false),
            Some("reload") => self.refresh(),
            Some(c) => {
                let c = c.to_string();
                self.command(&c, &ctx);
            }
            None => {}
        }
        // cập nhật trực tiếp
        if self.form.checked("1136") && self.info.is_some() && self.msg.is_none() && self.work.busy == 0 && !self.work.quiet {
            if self.live_at.elapsed().as_millis() > 500 {
                self.live_at = std::time::Instant::now();
                if let Some((a, n)) = self.mem.as_ref().map(|m| (m.0, m.1.len())) {
                    self.work.run_quiet(move |t, out| ops::live(t, out, a, n));
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        self.dialogs(&ctx);
        if let Some((tag, a)) = message_box(&ctx, &mut self.msg) {
            if tag == "pending" {
                if let Some(f) = self.pending.take() {
                    f(self, a == Answer::Yes);
                }
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.may_close() {
                assets::save_config("stlink.json", &self.cfg);
                self.work.finish();
            } else {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
        } else if self.quit && self.work.busy == 0 {
            // có thông báo mới thì ở lại cho người dùng đọc
            self.quit = false;
            if self.msg.is_none() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
    /// Đóng giữa lúc đang ghi flash thì chip hỏng dở: chờ xong đã.
    fn may_close(&mut self) -> bool {
        if self.work.busy > 0 {
            if !self.quit {
                self.log(NOTE, "Closing after the current operation is finished...");
            }
            self.quit = true;
            self.dlg.stop_auto();
            return false;
        }
        if !self.leave && self.file.as_ref().is_some_and(|f| f.dirty) {
            if self.pending.is_none() {
                self.drop_edits(|a| (a.leave, a.quit) = (true, true));
            }
            return false;
        }
        true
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
    winkit::run(TITLE, "stlink-utility", vec2(816.0, 527.0), vec2(640.0, 440.0), move |cc| App::new(&cc.egui_ctx, assets::load_config("stlink.json"), open))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, Pos2};
    use ops::tests::{chip, lock, FLASH};

    /// Chạy cả giao diện không cần màn hình. Sự kiện của `child` tới cửa sổ con trên cùng.
    struct Ui {
        ctx: egui::Context,
        app: App,
    }
    thread_local!(static CHILD: std::cell::RefCell<(Vec<Event>, usize, Vec<String>)> = Default::default());

    impl Ui {
        fn new(open: Option<PathBuf>) -> Ui {
            let ctx = egui::Context::default();
            ctx.set_embed_viewports(false);
            egui::Context::set_immediate_viewport_renderer(|ctx, mut v| {
                let title = v.builder.title.clone().unwrap_or_default();
                let events = CHILD.with_borrow_mut(|c| {
                    c.2.push(title);
                    if c.2.len() == c.1 { std::mem::take(&mut c.0) } else { vec![] }
                });
                let size = v.builder.inner_size.unwrap();
                let mut i = egui::RawInput { viewport_id: v.ids.this, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), events, focused: true, ..Default::default() };
                i.viewports.insert(v.ids.this, Default::default());
                ctx.run_ui(i, |ui| (v.viewport_ui_cb)(ui)).textures_delta.clear();
            });
            winkit::skin::install(&ctx);
            let app = App::new(&ctx, Cfg { trace: false, ..Default::default() }, open);
            let mut u = Ui { ctx, app };
            u.frame(vec![]);
            u.frame(vec![]);
            u
        }
        /// Nối với chip ảo mà không tìm ST-LINK trên USB.
        fn chip(mut self, t: stm32_core::Target) -> Ui {
            self.app.work.run(move |s, out| {
                out.send(Msg::Connected(Box::new(t.info.clone()), t.rev_name()));
                *s = Some(t);
            });
            self.wait();
            self.app.reload();
            self.wait();
            self
        }
        fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
            CHILD.with_borrow_mut(|c| c.2.clear());
            let i = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(816.0, 527.0))), events, focused: true, ..Default::default() };
            let app = &mut self.app;
            let mut o = self.ctx.clone().run_ui(i, |ui| app.frame(ui));
            o.textures_delta.clear();
            o
        }
        fn child(&mut self, events: Vec<Event>) {
            self.frame(vec![]);
            CHILD.with_borrow_mut(|c| (c.0, c.1) = (events, c.2.len()));
            self.frame(vec![]);
        }
        fn windows(&self) -> Vec<String> {
            CHILD.with_borrow(|c| c.2.clone())
        }
        fn wait(&mut self) {
            for _ in 0..2000 {
                self.frame(vec![]);
                if self.app.work.busy == 0 && !self.app.work.quiet {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            panic!("việc không xong");
        }
        fn answer(&mut self, k: Key) {
            assert!(self.app.msg.is_some(), "phải có hộp hỏi");
            self.child(key(k));
            self.wait();
        }
        /// Bấm vào ô thứ (hàng, cột) của bảng, rộng 32 bit.
        fn click(&mut self, row: usize, col: usize, times: usize) {
            let p = self.app.form.rect("1071").min + vec2(1.0 + 104.0 + 80.0 * col as f32 + 20.0, 1.0 + 18.0 * (row + 1) as f32 + 9.0);
            self.frame(vec![Event::PointerMoved(p)]);
            for _ in 0..times {
                self.frame(vec![press(p, true)]);
                self.frame(vec![press(p, false)]);
            }
            self.frame(vec![]);
        }
    }
    fn press(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
    }
    fn key(key: Key) -> Vec<Event> {
        [true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }).to_vec()
    }
    fn text(t: &str) -> Vec<Event> {
        t.chars().map(|c| Event::Text(c.into())).collect()
    }
    fn tmp(name: &str, d: &[u8]) -> PathBuf {
        let p = std::env::temp_dir().join(format!("stlink-{}-{name}", std::process::id()));
        std::fs::write(&p, d).unwrap();
        p
    }

    #[test]
    fn search_wraps_and_skips_gaps() {
        let s = [(0x100, vec![1, 2, 3, 1, 2]), (0xf000_0000, b"Abc".to_vec())];
        let go = |p: &[u8], from| search(&s, &[p.to_vec()], false, from);
        assert_eq!((go(&[1, 2], 0), go(&[1, 2], 0x101), go(&[1, 2], 0x104)), (Some(0x100), Some(0x103), Some(0x100)));
        assert_eq!((go(b"bc", 0x101), go(b"BC", 0), go(&[9], 0)), (Some(0xf000_0001), None, None));
        assert_eq!(search(&s, &[b"aBC".to_vec()], true, 0), Some(0xf000_0000));
    }

    #[test]
    fn pasted_cells() {
        assert_eq!(cells("12345678\t0x1\n", 4), Some(vec![0x78, 0x56, 0x34, 0x12, 1, 0, 0, 0]));
        assert_eq!(cells("12345678 A", 1), Some(vec![0x78, 0x56, 0x34, 0x12, 10]));
        assert_eq!((cells("xyz", 1), cells("", 1)), (None, None));
    }

    #[test]
    fn double_click_replaces_the_cell() {
        let p = tmp("edit.bin", &[0; 64]);
        let mut u = Ui::new(Some(p.clone()));
        u.click(0, 1, 2);
        u.frame(text("12345678"));
        u.frame(key(Key::Enter));
        u.frame(vec![]);
        assert_eq!(u.app.file.as_ref().unwrap().img.segs[0].1[..8], [0, 0, 0, 0, 0x78, 0x56, 0x34, 0x12]);
        // phím mũi tên, copy, cut, paste sau khi sửa xong
        let out = u.frame(vec![Event::Copy]);
        assert!(out.platform_output.commands.contains(&egui::OutputCommand::CopyText("12345678".into())), "{:?}", out.platform_output.commands);
        u.frame(key(Key::ArrowDown));
        u.frame(vec![Event::Paste("AABBCCDD 1".into())]);
        assert_eq!(u.app.file.as_ref().unwrap().img.segs[0].1[0x14..0x1c], [0xdd, 0xcc, 0xbb, 0xaa, 1, 0, 0, 0]);
        u.frame(vec![Event::Cut]);
        assert_eq!(u.app.file.as_ref().unwrap().img.segs[0].1[0x14..0x18], [0xff; 4]);
        // chưa lưu mà đóng file thì phải hỏi
        let ctx = u.ctx.clone();
        u.app.command("close", &ctx);
        u.answer(Key::Escape);
        assert!(u.app.file.is_some());
        u.app.command("close", &ctx);
        u.answer(Key::Enter);
        assert!(u.app.file.is_none());
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn typing_a_size_waits_for_enter() {
        let mut u = Ui::new(None).chip(chip());
        let p = u.app.form.rect("1024").center();
        u.frame(vec![Event::PointerMoved(p)]);
        u.frame(vec![press(p, true)]);
        u.frame(vec![press(p, false)]);
        u.frame(vec![Event::Key { key: Key::A, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND }]);
        for c in "0x40".chars() {
            u.frame(text(&c.to_string()));
            assert!(u.app.msg.is_none(), "chưa gõ xong đã báo lỗi");
        }
        assert_eq!(u.app.mem.as_ref().unwrap().1.len(), 0x1000);
        u.frame(key(Key::Enter));
        u.wait();
        assert_eq!((u.app.form.text("1024"), u.app.mem.as_ref().unwrap().1.len()), ("0x40", 0x40));
    }

    #[test]
    fn stale_file_is_reloaded() {
        let p = tmp("stale.bin", &[1, 2, 3]);
        let mut u = Ui::new(Some(p.clone()));
        let sum = |u: &Ui| u.app.file.as_ref().unwrap().img.checksum();
        std::fs::write(&p, [9; 8]).unwrap();
        assert!(u.app.sync_file());
        assert_eq!(sum(&u), 72);
        // đang sửa dở thì hỏi: No giữ bản đang sửa, Yes lấy bản trên đĩa
        u.app.write(0, vec![0]);
        std::fs::write(&p, [1; 4]).unwrap();
        u.app.fresh(|_| {});
        u.answer(Key::Escape);
        assert_eq!(sum(&u), 63);
        std::fs::write(&p, [1; 5]).unwrap();
        u.app.fresh(|_| {});
        u.answer(Key::Enter);
        assert_eq!((sum(&u), u.app.file.as_ref().unwrap().dirty), (5, false));
        // file bị xóa thì vẫn dùng bản đang mở
        std::fs::remove_file(p).unwrap();
        assert!(u.app.sync_file());
        assert_eq!(sum(&u), 5);
    }

    #[test]
    fn dialog_survives_a_message_box() {
        let p = tmp("find.bin", &[0; 32]);
        let mut u = Ui::new(Some(p.clone()));
        let ctx = u.ctx.clone();
        u.app.command("find", &ctx);
        u.frame(vec![]);
        u.child(text("AB"));
        u.child(key(Key::Enter));
        assert!(u.app.msg.is_some());
        u.frame(vec![]);
        assert_eq!(u.windows(), ["Find Data", "Information"]);
        // Enter chỉ đóng hộp thông báo; con trỏ về lại ô cũ và chữ được chọn sẵn để gõ mẫu khác
        u.child(key(Key::Enter));
        u.frame(vec![]);
        assert_eq!((u.windows().len(), u.app.dlg.find_text()), (1, Some("AB".into())));
        u.child(text("00"));
        u.child(key(Key::Enter));
        assert!(u.app.msg.is_none());
        assert_eq!((u.app.views[1].sel, u.app.dlg.find_text()), (Some(0), Some("00".into())));
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn download_uses_the_newest_file_and_survives_no() {
        let p = tmp("nap.bin", &[1; 16]);
        let mut t = chip();
        lock(&mut t, 0, 0xfe);
        let mut u = Ui::new(Some(p.clone())).chip(t);
        let ctx = u.ctx.clone();
        u.app.command("verify", &ctx);
        u.wait();
        assert_eq!(u.windows().len(), 1);
        std::fs::write(&p, [2; 16]).unwrap();
        u.child(key(Key::Enter));
        u.wait();
        // No: hộp Download còn đó để bấm Start lại
        u.answer(Key::Escape);
        assert_eq!((u.windows().len(), u.app.mem.as_ref().unwrap().1[0]), (1, 0xff));
        u.child(key(Key::Enter));
        u.wait();
        u.answer(Key::Enter);
        assert!(u.windows().is_empty() && u.app.msg.is_none());
        assert_eq!((u.app.tab(), u.app.byte(FLASH), u.app.byte(FLASH + 16)), (0, Some(2), Some(0xff)));
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn writes_to_a_protected_chip_after_asking() {
        let mut t = chip();
        lock(&mut t, 0, 0xfe);
        let mut u = Ui::new(None).chip(t);
        assert!(!u.app.fill(FLASH, vec![0; 0x1_0001]), "quá dung lượng flash");
        u.app.msg = None;
        assert!(u.app.fill(FLASH + 8, vec![0x5a; 4]));
        u.wait();
        u.answer(Key::Enter);
        assert_eq!(u.app.byte(FLASH + 8), Some(0x5a));
        assert_eq!(u.app.byte(FLASH + 12), Some(0xff));
    }

    #[test]
    fn live_update_marks_changes_and_keeps_the_ui_free() {
        let mut u = Ui::new(None).chip(chip());
        u.app.form.set("1119", "0x20000000");
        u.app.reload();
        u.wait();
        u.app.work.run_quiet(|t, out| {
            t.as_mut().unwrap().link.write32(0x2000_0004, 7).unwrap();
            ops::live(t, out, 0x2000_0000, 0x1000);
        });
        assert_eq!(u.app.work.busy, 0);
        u.wait();
        assert_eq!((u.app.byte(0x2000_0004), u.app.old[4]), (Some(7), 0));
        // rút board: một thông báo rồi về trạng thái chưa nối
        u.app.form.check("1136", true);
        u.app.work.run_quiet(|_, out| ops::live(&mut Some(stm32_core::Target { link: Box::new(Gone), info: chip().info }), out, 0x2000_0000, 16));
        u.wait();
        assert!(u.app.info.is_none() && !u.app.form.checked("1136") && u.app.msg.is_some());
    }

    /// ST-LINK đã rút.
    struct Gone;
    fn no<T>() -> anyhow::Result<T> {
        anyhow::bail!("mất kết nối")
    }
    #[rustfmt::skip]
    impl stm32_core::Link for Gone {
        fn read(&mut self, _: u32, _: &mut [u8]) -> anyhow::Result<()> { no() }
        fn write(&mut self, _: u32, _: &[u8]) -> anyhow::Result<()> { no() }
        fn read32(&mut self, _: u32) -> anyhow::Result<u32> { no() }
        fn write32(&mut self, _: u32, _: u32) -> anyhow::Result<()> { no() }
        fn write16(&mut self, _: u32, _: u16) -> anyhow::Result<()> { no() }
        fn halt(&mut self) -> anyhow::Result<()> { no() }
        fn run(&mut self) -> anyhow::Result<()> { no() }
        fn step(&mut self) -> anyhow::Result<()> { no() }
        fn halted(&mut self) -> anyhow::Result<bool> { no() }
        fn reset(&mut self, _: ResetKind, _: bool) -> anyhow::Result<()> { no() }
        fn reg(&mut self, _: u8) -> anyhow::Result<u32> { no() }
        fn set_reg(&mut self, _: u8, _: u32) -> anyhow::Result<()> { no() }
        fn bp_slots(&mut self) -> anyhow::Result<u32> { no() }
        fn set_bp(&mut self, _: usize, _: Option<u32>) -> anyhow::Result<()> { no() }
    }

    #[test]
    fn closing_waits_for_work_and_asks_about_edits() {
        let p = tmp("close.bin", &[0; 16]);
        let mut u = Ui::new(Some(p.clone())).chip(chip());
        u.app.work.run(|_, _| std::thread::sleep(std::time::Duration::from_millis(50)));
        assert!(!u.app.may_close() && u.app.quit);
        u.wait();
        u.app.quit = false;
        u.app.tabs(1);
        u.app.write(0, vec![1]);
        assert!(!u.app.may_close());
        u.answer(Key::Enter);
        assert!(u.app.may_close());
        std::fs::remove_file(p).unwrap();
    }
}
