//! Các hộp thoại của ST-LINK Utility.
use crate::{
    grid, hex,
    ops::{self, Msg, Plan, ERR, INFO, NOTE, OK, WARN},
    trace_dir, App, Doc,
};
use egui::{pos2, Rect};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use stm32_core::{flash, flash::OptionBytes, list_probes, Image, Mode, ResetKind, Stage};
use winkit::{Ev, Form, Skin};

const KHZ: [u32; 11] = [4000, 1800, 950, 480, 240, 125, 100, 50, 25, 15, 5];
const LEVELS: [&str; 3] = ["Level 0", "Level 1", "Level 2"];
/// (id, bit) trong byte USER của F0/F3; F1 chỉ có ba bit đầu.
const USER: [(&str, u8); 6] = [("1062", 0), ("1063", 1), ("1064", 2), ("1070", 4), ("1071", 5), ("1073", 6)];
const REGS: [(&str, usize); 19] = [
    ("1011", 0),
    ("1010", 1),
    ("1032", 2),
    ("1012", 3),
    ("1013", 4),
    ("1014", 5),
    ("1015", 6),
    ("1016", 7),
    ("1017", 8),
    ("1018", 9),
    ("1019", 10),
    ("1020", 11),
    ("1021", 12),
    ("1022", 13),
    ("1023", 14),
    ("1031", 15),
    ("1030", 16),
    ("1028", 17),
    ("1029", 18),
];

struct Download {
    form: Form,
    running: bool,
}
struct Mapping {
    form: Form,
    pages: Vec<(u32, u32)>,
    on: Vec<bool>,
    pos: f32,
}
struct Options {
    form: Form,
    o: OptionBytes,
    pages: Vec<(u32, u32)>,
    pos: f32,
}
struct Auto {
    form: Form,
    stop: Option<Arc<AtomicBool>>,
}
type After = Box<dyn FnOnce(&mut App) + Send>;

#[derive(Default)]
pub struct Dialogs {
    find: Option<Form>,
    fill: Option<Form>,
    settings: Option<Form>,
    about: Option<Form>,
    loader: Option<Form>,
    swv: Option<Form>,
    core: Option<Form>,
    download: Option<Download>,
    mapping: Option<Mapping>,
    options: Option<Options>,
    auto: Option<Auto>,
    auto_ob: Option<OptionBytes>,
    pub for_auto: bool,
    pub after_connect: Option<After>,
}

fn form(json: &str) -> Form {
    Form::new(json, Skin::Win10, "stlink-utility")
}
/// Vẽ form thành cửa sổ con. Trả về (sự kiện, đã đóng bằng nút X).
/// live = false khi có hộp thông báo che lên; on = false chỉ khóa các control.
fn show(ctx: &egui::Context, key: &str, f: &mut Form, live: bool, on: bool) -> (Vec<Ev>, bool) {
    show_with(ctx, key, f, live, on, |_, _| {})
}
/// Như show, vẽ thêm phần riêng của hộp bằng more.
fn show_with(ctx: &egui::Context, key: &str, f: &mut Form, live: bool, on: bool, mut more: impl FnMut(&mut egui::Ui, &Form)) -> (Vec<Ev>, bool) {
    let (t, s) = (f.title().to_string(), f.size());
    let (e, x) = winkit::modal(ctx, key, &t, s, |ui| {
        keep_focus(ui.ctx(), key, live && on);
        let e = f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), s), live && on);
        more(ui, f);
        e
    });
    (e, x && live)
}
/// Hộp bị khóa thì ô nhập mất bàn phím; mở lại thì trả con trỏ về chỗ cũ như Windows.
fn keep_focus(c: &egui::Context, key: &str, on: bool) {
    let k = egui::Id::unique(("dlg-focus", key));
    if !on {
        if let Some(id) = c.memory(|m| m.focused()) {
            c.data_mut(|d| d.insert_temp(k, Some(id)));
        }
    } else if let Some(id) = c.data_mut(|d| d.remove_temp::<Option<egui::Id>>(k)).flatten() {
        c.memory_mut(|m| m.request_focus(id));
    }
}
fn hit(e: &[Ev], id: &str) -> bool {
    e.iter().any(|e| *e == Ev::Click(id.into()))
}

impl Dialogs {
    pub fn any(&self) -> bool {
        self.find.is_some()
            || self.fill.is_some()
            || self.settings.is_some()
            || self.about.is_some()
            || self.loader.is_some()
            || self.swv.is_some()
            || self.core.is_some()
            || self.download.is_some()
            || self.mapping.is_some()
            || self.options.is_some()
            || self.auto.is_some()
    }
    pub fn open_find(&mut self) {
        let mut f = form(include_str!("../layout/find.json"));
        f.check("1132", true);
        f.check("1134", true);
        f.enable("1134", false);
        self.find = Some(f);
    }
    pub fn open_fill(&mut self, a: u32) {
        let mut f = form(include_str!("../layout/fill.json"));
        f.set("1127", format!("0x{a:08X}"));
        f.set("1128", "0x00000000");
        f.set("1067", "0x00");
        f.check("1129", true);
        self.fill = Some(f);
    }
    pub fn open_about(&mut self) {
        let mut f = form(include_str!("../layout/about.json"));
        f.ctl("s4").glyph = Some("181".into());
        f.set("1281", "STM32 ST-LINK Utility v4.1.0");
        f.set("s1", "Bản viết lại bằng Rust cho Linux");
        f.set("1278", format!("stlink-utility     {}", env!("CARGO_PKG_VERSION")));
        f.set("1279", "probe-rs     0.32");
        f.set("1280", format!("ST-LINK_CLI     {}", env!("CARGO_PKG_VERSION")));
        self.about = Some(f);
    }
    pub fn open_loader(&mut self) {
        self.loader = Some(form(include_str!("../layout/ext_loader.json")));
    }
    pub fn open_swv(&mut self) {
        let mut f = form(include_str!("../layout/swv.json"));
        f.set("1161", "8000000");
        let mut p: Vec<String> = vec!["All".into()];
        p.extend((0..32).map(|i| i.to_string()));
        f.items("1077", p, 1);
        f.set("1166", "SWV Frequency: 0 KHz  |   ITM Stimulus port: 0   |   Status: Stopped   |   Printf data number: 0");
        self.swv = Some(f);
    }
    pub fn open_core(&mut self) {
        let mut f = form(include_str!("../layout/core.json"));
        for id in ["1024", "1025", "1026", "1027"] {
            f.ctl(id).readonly = true;
        }
        self.core = Some(f);
    }
    pub fn core_regs(&mut self, r: &[u32; 19], halted: bool) {
        let Some(f) = &mut self.core else { return };
        for (id, i) in REGS {
            f.set(id, format!("0x{:08X}", r[i]));
        }
        f.set("1025", format!("0x{:08X}", r[16] & 0xf800_0000));
        f.set("1026", format!("0x{:08X}", r[16] & 0x1ff));
        f.set("1027", format!("0x{:08X}", r[16] & 0x0700_fc00));
        f.set("1024", if halted { "Core Halted" } else { "Core Running" });
        f.enable("11", !halted);
        f.enable("6", halted);
        f.enable("7", halted);
    }
    pub fn open_auto(&mut self, path: Option<String>) {
        let mut f = form(include_str!("../layout/automatic.json"));
        f.set("1066", path.unwrap_or_default());
        for id in ["1097", "1099", "1106", "1100"] {
            f.check(id, true);
        }
        f.check("1176", true);
        f.enable("3", false);
        f.enable("1093", false);
        self.auto = Some(Auto { form: f, stop: None });
    }
    #[cfg(test)]
    pub fn find_text(&self) -> Option<String> {
        self.find.as_ref().map(|f| f.text("1125").into())
    }
    pub fn stop_auto(&self) {
        if let Some(s) = self.auto.as_ref().and_then(|a| a.stop.as_ref()) {
            s.store(true, Ordering::Relaxed);
        }
    }
    /// Phiên bản firmware của ST-LINK đang chọn trong Settings.
    pub fn firmware(&mut self, serial: &str, v: String) {
        if let Some(f) = self.settings.as_mut().filter(|f| f.sel_text("1177") == serial) {
            f.set("1178", v);
        }
    }
    pub fn auto_stopped(&mut self) {
        if let Some(a) = &mut self.auto {
            a.stop = None;
            a.form.enable("1", true);
            a.form.enable("3", false);
        }
    }
    pub fn step(&mut self, s: Stage, v: f32) {
        if let Some(d) = &mut self.download {
            d.form.s("1059").progress = v;
            d.form.set(
                "1072",
                match s {
                    Stage::Erase => "Erasing selected flash page(s).",
                    Stage::Program => "Flash memory programming...",
                    Stage::Verify => "Reading and verifying device memory...",
                },
            );
        }
    }
    pub fn programmed(&mut self, ok: bool) {
        if ok {
            self.download = None;
        } else if let Some(d) = &mut self.download {
            d.running = false;
            d.form.enable("1", true);
            d.form.s("1059").progress = 0.0;
        }
    }
}

impl App {
    pub fn open_download(&mut self, verify: bool) {
        let Some(doc) = &self.file else { return };
        let mut f = form(include_str!("../layout/download.json"));
        f.root.text = format!("Download [ {} ]", doc.name);
        let start = if doc.bin && doc.img.start() < 0x0800_0000 { 0x0800_0000 } else { doc.img.start() };
        f.set("1065", format!("0x{start:08X}"));
        f.enable("1065", doc.bin);
        f.set("1073", doc.path.display().to_string());
        f.enable("1073", false);
        f.check(if verify { "1174" } else { "1173" }, true);
        for id in ["1173", "1174"] {
            f.enable(id, verify);
        }
        f.check("1094", true);
        f.set("1072", "Click \"Start\" to start programming.");
        self.dlg.download = Some(Download { form: f, running: false });
        self.dlg_verify = verify;
    }

    pub fn open_mapping(&mut self) {
        let Some(i) = &self.info else { return };
        let pages = i.dev.pages(i.flash_kb);
        let mut f = form(include_str!("../layout/mapping.json"));
        f.remove("6");
        self.dlg.mapping = Some(Mapping { form: f, on: vec![false; pages.len()], pages, pos: 0.0 });
    }

    pub fn read_options(&mut self) {
        self.with_target(|t, out| match flash::read_options(&mut *t.link, &t.info) {
            Ok(o) => out.send(Msg::Options(o)),
            Err(e) => out.pop(ERR, e.to_string()),
        });
    }

    pub fn options_ready(&mut self, o: OptionBytes) {
        let Some(i) = &self.info else { return };
        let mut f = form(include_str!("../layout/option_bytes.json"));
        // phần chỉ có ở dòng khác
        for id in [
            "1200", "1081", "1083", "1201", "1202", "1085", "1086", "1203", "1204", "1087", "1088", "1205", "1206", "1089", "1090", "1207", "1198", "1199", "1209", "1189", "1211", "1212", "1218", "1094",
            "1220", "1276", "1277", "1095",
        ] {
            f.show_ctl(id, false);
        }
        for id in [
            "1067", "1072", "1114", "1181", "1096", "1183", "1184", "1185", "1188", "1186", "1191", "1075", "1076", "1077", "1078", "1192", "1193", "1214", "1215", "1099", "1062", "1063", "1064", "1073", "1069",
        ] {
            f.enable(id, false);
        }
        for id in ["3", "4"] {
            f.ctl(id).default = false;
        }
        let f1 = flash::is_f1(i.dev_id);
        for (id, bit) in USER {
            f.show_ctl(id, true);
            f.enable(id, !f1 || bit < 3);
            f.check(id, o.user >> bit & 1 == 1);
        }
        let n = if f1 { 2 } else { 3 };
        f.items("1061", LEVELS[..n].iter().map(|s| s.to_string()).collect(), o.level(i.dev_id) as usize);
        f.set("1065", format!("0x{:02X}", o.data[0]));
        f.set("1066", format!("0x{:02X}", o.data[1]));
        f.items("1114", vec!["Write protection".into()], 0);
        let pages = i.dev.pages(i.flash_kb);
        self.dlg.options = Some(Options { form: f, o, pages, pos: 0.0 });
    }

    pub fn open_settings(&mut self) {
        let mut f = form(include_str!("../layout/settings.json"));
        f.items("1195", KHZ.iter().map(|k| if *k >= 1000 { format!("{}.{} MHz", k / 1000, k % 1000 / 100) } else { format!("{k} KHz") }).collect(), KHZ.iter().position(|k| *k == self.cfg.khz).unwrap_or(0));
        f.items("1123", ["Normal", "Connect Under Reset", "Hot Plug"].map(String::from).to_vec(), [Mode::Normal, Mode::UnderReset, Mode::HotPlug].iter().position(|m| *m == self.cfg.mode).unwrap_or(0));
        f.items("1124", ["Software System Reset", "Hardware Reset", "Core Reset"].map(String::from).to_vec(), self.cfg.reset.min(2));
        f.items("1196", vec!["0".into()], 0);
        f.check("1075", self.cfg.jtag);
        f.check("1076", !self.cfg.jtag);
        f.check("1094", self.cfg.low_power);
        f.check("1189", self.cfg.trace);
        self.dlg.settings = Some(f);
        self.refresh_probes(true);
    }
    fn refresh_probes(&mut self, log: bool) {
        let v = list_probes();
        let Some(f) = &mut self.dlg.settings else { return };
        let any = !v.is_empty();
        for id in ["1", "1075", "1076", "1195", "1196", "1123", "1094", "1124"] {
            f.enable(id, any);
        }
        if any {
            let s = v.iter().position(|p| Some(&p.serial) == self.cfg.serial.as_ref()).unwrap_or(0);
            f.items("1177", v.iter().map(|p| p.serial.clone()).collect(), s);
        } else {
            f.items("1177", vec!["No ST-LINK detected !".into()], 0);
            f.set("1178", "--");
        }
        match &self.info {
            Some(i) => {
                f.set("1179", i.dev.family);
                f.items("1077", vec![i.voltage.map_or("--".into(), |v| format!("{v:.1} V"))], 0);
            }
            None => {
                f.set("1179", "--");
                f.items("1077", vec!["--".into()], 0);
            }
        }
        if any {
            self.ask_firmware();
        } else if log {
            self.log(WARN, "No ST-LINK detected !");
        }
    }
    /// Hỏi phiên bản firmware trên luồng làm việc, vì chỉ nó được mở USB.
    fn ask_firmware(&mut self) {
        let Some(f) = &mut self.dlg.settings else { return };
        let s = f.sel_text("1177");
        f.set("1178", "");
        self.work.run(move |t, out| {
            let v = match t {
                Some(t) if t.info.serial == s => t.info.probe.clone(),
                _ => match list_probes().into_iter().find(|p| p.serial == s) {
                    // đời V3 không trả lời lệnh này
                    Some(p) if !p.sim => stm32_core::stlink_v2::version(&s).map_or("--".into(), |v| v.map_or(p.name, |v| v.to_string())),
                    p => p.map_or("--".into(), |p| p.name),
                },
            };
            out.send(Msg::Firmware(s, v));
        });
    }

    pub fn dialogs(&mut self, ctx: &egui::Context) {
        let free = self.work.busy == 0;
        let live = self.msg.is_none();

        if let Some(mut f) = self.dlg.about.take() {
            let (e, x) = show(ctx, "about", &mut f, live, true);
            if hit(&e, "1108") {
                winkit::open_external("https://www.st.com");
            }
            if !x && !hit(&e, "1") {
                self.dlg.about = Some(f);
            }
        }
        if let Some(mut f) = self.dlg.loader.take() {
            let (e, x) = show(ctx, "loader", &mut f, live, true);
            if hit(&e, "1157") {
                self.boxed(WARN, "No external memory loader selected!");
            }
            if !x {
                self.dlg.loader = Some(f);
            }
        }
        if let Some(mut f) = self.dlg.swv.take() {
            let (e, x) = show(ctx, "swv", &mut f, live, true);
            if hit(&e, "1164") {
                self.boxed(INFO, "Bản Linux chưa đọc được chân SWO. Hãy dùng UART với Hercules để xem printf.");
            }
            if hit(&e, "1163") {
                f.clear_log("1160");
            }
            if !x {
                self.dlg.swv = Some(f);
            }
        }
        if let Some(mut f) = self.dlg.find.take() {
            let (e, x) = show(ctx, "find", &mut f, live, true);
            let ascii = f.checked("1133");
            f.enable("1134", ascii);
            if hit(&e, "32849") || e.iter().any(|e| matches!(e, Ev::Enter(i) if i == "1125")) {
                let t = f.text("1125").to_string();
                let pats = if ascii { vec![t.into_bytes()] } else { hex_patterns(&t) };
                if pats.iter().all(|p| p.is_empty()) {
                    self.boxed(WARN, "Please enter a correct value!");
                } else {
                    let new = Some((pats, ascii && !f.checked("1134")));
                    let other = self.find != new;
                    self.find = new;
                    self.find_next(other);
                }
            }
            if !x {
                self.dlg.find = Some(f);
            }
        }
        if let Some(mut f) = self.dlg.fill.take() {
            let (e, x) = show(ctx, "fill", &mut f, live, true);
            let w = [("1129", 1usize), ("1130", 2), ("1131", 4)].iter().find(|r| f.checked(r.0)).map_or(1, |r| r.1);
            if e.iter().any(|e| matches!(e, Ev::Click(i) | Ev::Change(i) if ["1129", "1130", "1131"].contains(&i.as_str()))) {
                let v = hex(f.text("1067")).unwrap_or(0);
                f.set("1067", format!("0x{:0n$X}", v & (u32::MAX >> (32 - 8 * w)), n = 2 * w));
            }
            let mut close = x;
            if hit(&e, "1126") {
                match (hex(f.text("1127")), hex(f.text("1128")), hex(f.text("1067"))) {
                    (Some(a), Some(n), Some(v)) if n > 0 && n <= 16 << 20 => {
                        let d: Vec<u8> = v.to_le_bytes()[..w].iter().copied().cycle().take(n as usize).collect();
                        close = self.fill(a, d);
                    }
                    _ => self.boxed(WARN, "Please enter a correct value!"),
                }
            }
            if !close {
                self.dlg.fill = Some(f);
            }
        }
        if let Some(mut f) = self.dlg.settings.take() {
            let (e, x) = show(ctx, "settings", &mut f, live, true);
            if hit(&e, "1213") {
                let _ = std::fs::create_dir_all(trace_dir());
                winkit::open_external(&trace_dir().display().to_string());
            }
            if f.sel("1123") == 1 && e.contains(&Ev::Change("1123".into())) {
                f.select("1124", 1);
                self.boxed(INFO, "Connection mode is \"Connect Under Reset\".\n\"Hardware Reset\" mode will be selected.");
            }
            let ok = hit(&e, "1");
            if ok {
                self.cfg.serial = Some(f.sel_text("1177"));
                self.cfg.mode = [Mode::Normal, Mode::UnderReset, Mode::HotPlug][f.sel("1123").min(2)];
                self.cfg.khz = KHZ[f.sel("1195").min(10)];
                self.cfg.jtag = f.checked("1075");
                self.cfg.low_power = f.checked("1094");
                self.cfg.reset = f.sel("1124");
                self.connect();
            }
            self.cfg.trace = f.checked("1189");
            let (refresh, other) = (hit(&e, "1180"), e.contains(&Ev::Change("1177".into())));
            if !x && !ok && !hit(&e, "2") {
                self.dlg.settings = Some(f);
                if refresh {
                    self.refresh_probes(true);
                } else if other {
                    self.ask_firmware();
                }
            }
        }
        if let Some(mut f) = self.dlg.core.take() {
            let (e, x) = show(ctx, "core", &mut f, live, free);
            for ev in &e {
                match ev {
                    Ev::Click(id) => {
                        let id = id.clone();
                        self.with_target(move |t, out| {
                            let r = match id.as_str() {
                                "6" => t.link.run(),
                                "11" => t.link.halt(),
                                "7" => t.link.step(),
                                "9" => t.link.reset(ResetKind::System, true),
                                "10" => t.link.reset(ResetKind::Core, true),
                                _ => Ok(()),
                            };
                            if let Err(e) = r.and_then(|_| ops::core(t, out)) {
                                out.pop(ERR, e.to_string());
                            }
                        });
                    }
                    Ev::Enter(id) => {
                        if let (Some((_, n)), Some(v)) = (REGS.iter().find(|r| r.0 == id), hex(f.text(id))) {
                            let n = *n as u8;
                            self.with_target(move |t, out| {
                                if let Err(e) = t.link.set_reg(n, v).and_then(|_| ops::core(t, out)) {
                                    out.pop(ERR, e.to_string());
                                }
                            });
                        }
                    }
                    _ => {}
                }
            }
            if x {
                self.reload();
            } else {
                self.dlg.core = Some(f);
            }
        }
        self.mapping_dialog(ctx);
        self.options_dialog(ctx);
        self.download_dialog(ctx);
        self.auto_dialog(ctx);
    }

    fn mapping_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.dlg.mapping.take() else { return };
        let live = self.msg.is_none();
        let Mapping { form, pages, on, pos } = &mut m;
        let (e, x) = show_with(ctx, "mapping", form, live, true, |ui, form| {
            let rows: Vec<_> = pages.iter().zip(on.iter()).enumerate().map(|(i, ((a, n), on))| (*on, vec![format!("Page {i}"), format!("0x{a:08X}"), format!("{} K", n / 1024)])).collect();
            if let Some(i) = grid::check_list(ui, "map", form.rect("1070"), &[("Page", 100.0), ("Start address", 110.0), ("Size", 90.0)], &rows, pos, live) {
                on[i] = !on[i];
            }
        });
        for (id, v) in [("4", true), ("3", false)] {
            if hit(&e, id) {
                m.on.fill(v);
            }
        }
        if hit(&e, "1") {
            let list: Vec<(usize, u32, u32)> = m.pages.iter().zip(&m.on).enumerate().filter(|(_, (_, on))| **on).map(|(i, (p, _))| (i, p.0, p.1)).collect();
            let zones = list.iter().map(|p| (p.1, p.2)).collect();
            self.with_flash(move |_| zones, move |t, out| {
                for (i, a, n) in list {
                    match t.erase_page(a, n) {
                        Ok(()) => out.log(INFO, format!("Flash page {i} @0x{a:08X} erased.")),
                        Err(e) => {
                            out.log(ERR, "Error occured during erase operation!");
                            return out.pop(ERR, e.to_string());
                        }
                    }
                }
            });
            self.reload();
        } else if !x && !hit(&e, "2") {
            self.dlg.mapping = Some(m);
        }
    }

    fn options_dialog(&mut self, ctx: &egui::Context) {
        let (Some(mut d), Some(info)) = (self.dlg.options.take(), self.info.clone()) else { return };
        let live = self.msg.is_none();
        let group = |i: usize| flash::wrp_group(info.dev_id, i);
        let Options { form, o, pages, pos } = &mut d;
        let (e, x) = show_with(ctx, "options", form, live, true, |ui, form| {
            let rows: Vec<_> = pages
                .iter()
                .enumerate()
                .map(|(i, (a, n))| {
                    let l = o.locked(group(i));
                    (l, vec![format!("Page {i}"), format!("0x{a:08X}"), format!("{} K", n / 1024), if l { "Write Protection".into() } else { "No Protection".into() }])
                })
                .collect();
            if let Some(i) = grid::check_list(ui, "ob", form.rect("1068"), &[("Page", 80.0), ("Start address", 90.0), ("Size", 55.0), ("Protection", 118.0)], &rows, pos, live) {
                let g = group(i);
                o.wrp[g / 8] ^= 1 << (g % 8);
            }
        });
        if hit(&e, "3") || hit(&e, "4") {
            for g in 0..=group(d.pages.len().saturating_sub(1)) {
                let b = 1 << (g % 8);
                if hit(&e, "3") { d.o.wrp[g / 8] &= !b } else { d.o.wrp[g / 8] |= b }
            }
        }
        for (id, bit) in USER {
            if d.form.st[id].enabled {
                d.o.user = d.o.user & !(1 << bit) | (d.form.checked(id) as u8) << bit;
            }
        }
        if hit(&e, "1") {
            let (Some(a), Some(b)) = (hex(d.form.text("1065")).filter(|v| *v < 256), hex(d.form.text("1066")).filter(|v| *v < 256)) else {
                self.dlg.options = Some(d);
                return self.boxed(WARN, "Please enter a correct value!");
            };
            d.o.data = [a as u8, b as u8];
            let (was, now) = (d.o.level(info.dev_id), d.form.sel("1061") as u8);
            if now == 2 {
                self.dlg.options = Some(d);
                return self.boxed(
                    WARN,
                    "When enabling read protection level 2, it's no more possible to go back to level 1 or 0!\nAll debug features will be disabled FOREVER!\n\nBản Linux không cho ghi Level 2 để tránh làm hỏng chip.",
                );
            }
            if now != was {
                d.o.set_level(info.dev_id, now);
            }
            let o = d.o.clone();
            if self.dlg.for_auto {
                self.dlg.auto_ob = Some(o);
                return;
            }
            let go = move |a: &mut App| {
                a.with_target(move |t, out| match flash::write_options(&mut *t.link, &t.info, &o) {
                    Ok(()) => out.log(OK, "Option bytes updated successfully."),
                    Err(e) => {
                        out.log(ERR, e.to_string());
                        out.pop(ERR, "Could not set Option bytes!\nPlease reset the target and retry.");
                    }
                });
                a.reload();
            };
            if was == 1 && now == 0 {
                self.confirm("Disabling of Read/Write protection and/or read protection of user flash sectors will generate a full chip erase.\nDo you want to continue?", go);
            } else {
                go(self);
            }
        } else if !x && !hit(&e, "2") {
            self.dlg.options = Some(d);
        }
    }

    fn download_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.dlg.download.take() else { return };
        let live = self.msg.is_none();
        let (e, x) = show(ctx, "download", &mut d.form, live, !d.running);
        if hit(&e, "3") {
            if let Some(p) = crate::pick_open("Open") {
                self.dlg.download = Some(d);
                return self.drop_edits(move |a| {
                    if a.open_file(&p, 0) {
                        a.open_download(a.dlg_verify);
                    }
                });
            }
        }
        if hit(&e, "1") {
            // vừa dịch lại trong lúc hộp này đang mở
            if !self.sync_file() {
                self.dlg.download = Some(d);
                return;
            }
            let Some(doc) = &self.file else { return };
            let mut img = doc.img.clone();
            if doc.bin {
                let Some(a) = hex(d.form.text("1065")) else {
                    self.dlg.download = Some(d);
                    return self.boxed(WARN, "Please enter a correct value!");
                };
                img.segs[0].0 = a;
                self.file.as_mut().unwrap().img = img.clone();
            }
            let c = |id: &str| d.form.checked(id);
            let p = Plan { skip_erase: c("1096"), skip_protect: c("1217"), verify: self.dlg_verify, reset: c("1094").then(|| self.cfg.reset_kind()), full_sum: c("1189") };
            d.running = true;
            d.form.enable("1", false);
            let zones = if p.skip_protect { vec![] } else { zones(&img) };
            self.with_flash(move |_| zones, move |t, out| {
                let ok = ops::program(t, &img, p, out);
                out.send(Msg::Programmed(ok));
            });
        }
        if d.running || (!x && !hit(&e, "2")) {
            self.dlg.download = Some(d);
        }
    }

    fn auto_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut a) = self.dlg.auto.take() else { return };
        if self.dlg.options.is_some() {
            self.dlg.auto = Some(a);
            return;
        }
        let (run, live) = (a.stop.is_some(), self.msg.is_none());
        let (e, x) = show(ctx, "auto", &mut a.form, live, true);
        let f = &mut a.form;
        let on = f.checked("1094");
        f.enable("1093", on && !run);
        if hit(&e, "1078") && !run {
            if let Some(p) = crate::pick_open("Open") {
                f.set("1066", p.display().to_string());
            }
        }
        if hit(&e, "1093") {
            self.dlg.for_auto = true;
            self.read_options();
        }
        if hit(&e, "3") {
            if let Some(s) = &a.stop {
                s.store(true, Ordering::Relaxed);
            }
        }
        if hit(&e, "1") && !run {
            let path = PathBuf::from(f.text("1066"));
            let img = if f.checked("1099") {
                if path.as_os_str().is_empty() {
                    self.dlg.auto = Some(a);
                    return self.boxed(WARN, "There's no file loaded!\nPlease click on Browse button to load file.");
                }
                match Doc::open(&path, 0x0800_0000) {
                    Ok(d) => Some(d.img),
                    Err(er) => {
                        self.dlg.auto = Some(a);
                        return self.boxed(ERR, &er.to_string());
                    }
                }
            } else {
                None
            };
            if f.checked("1094") && self.dlg.auto_ob.is_none() {
                self.dlg.auto = Some(a);
                return self.boxed(WARN, "Please reconfigure Option Bytes first.");
            }
            let stop = Arc::new(AtomicBool::new(false));
            let act = Steps {
                img,
                erase: f.checked("1097"),
                plan: Plan { skip_erase: f.checked("1189"), skip_protect: f.checked("1225"), verify: f.checked("1106"), reset: None, full_sum: f.checked("1096") },
                ob: f.checked("1094").then(|| self.dlg.auto_ob.clone()).flatten(),
                run: f.checked("1100").then(|| self.cfg.reset_kind()),
                reset: self.cfg.reset_kind(),
            };
            let (cfg, lp, st) = (self.cfg.link(), self.cfg.low_power, stop.clone());
            f.enable("1", false);
            f.enable("3", true);
            a.stop = Some(stop);
            self.work.run(move |t, out| automatic(t, out, act, cfg, lp, st));
        }
        if x {
            if let Some(s) = &a.stop {
                s.store(true, Ordering::Relaxed);
            }
        } else {
            self.dlg.auto = Some(a);
        }
    }
}

struct Steps {
    img: Option<Image>,
    erase: bool,
    plan: Plan,
    ob: Option<OptionBytes>,
    run: Option<ResetKind>,
    reset: ResetKind,
}
fn zones(img: &Image) -> Vec<(u32, u32)> {
    img.segs.iter().map(|s| (s.0, s.1.len() as u32)).collect()
}

/// Lặp: nối, làm các bước đã chọn, chờ rút board rồi chờ board kế tiếp.
fn automatic(slot: &mut Option<stm32_core::Target>, out: &ops::Out, act: Steps, cfg: stm32_core::ConnectCfg, lp: bool, stop: Arc<AtomicBool>) {
    out.log(NOTE, "Starting Automatic Mode...");
    let stopped = || stop.load(Ordering::Relaxed);
    let mut n = 1;
    while !stopped() {
        if slot.is_none() && !ops::connect(slot, out, &cfg, act.reset, lp) {
            break;
        }
        let t = slot.as_mut().unwrap();
        let z = if act.erase { vec![ops::whole(t)] } else { act.img.as_ref().map_or(vec![], zones) };
        // không có ai trả lời câu hỏi mở khóa nên chỉ báo rồi bỏ qua board này
        let mut ok = act.plan.skip_protect
            || match ops::locks(t, &z) {
                Ok((0, false)) => true,
                Ok((l, _)) => {
                    out.log(ERR, if l > 0 { "Read out protection is activated." } else { "Some flash pages are write protected!" });
                    false
                }
                Err(e) => {
                    out.log(ERR, e.to_string());
                    false
                }
            };
        if ok && act.erase {
            ok = t.erase_all().is_ok();
            if ok { out.log(INFO, "Flash memory erased.") } else { out.log(ERR, "Error occured during flash mass erase!") }
        }
        if let (true, Some(i)) = (ok, &act.img) {
            ok = ops::program(t, i, act.plan, out);
        }
        if let (true, Some(o)) = (ok, &act.ob) {
            ok = flash::write_options(&mut *t.link, &t.info, o).is_ok();
            if ok { out.log(OK, "Option bytes updated successfully.") } else { out.log(ERR, "Could not update the option bytes!") }
        }
        if let (true, Some(k)) = (ok, act.run) {
            ops::run_app(t, out, k);
        }
        out.log(NOTE, format!("Please disconnect device N° {n}..."));
        while !stopped() && slot.as_mut().is_some_and(|t| t.link.read32(0xe000_ed00).is_ok()) {
            std::thread::sleep(Duration::from_millis(300));
        }
        if stopped() {
            break;
        }
        *slot = None;
        out.send(Msg::Lost);
        n += 1;
        out.log(NOTE, format!("Waiting for device N° {n}..."));
        while !stopped() {
            if let Ok(t) = stm32_core::target::connect_with(&cfg, act.reset) {
                out.send(Msg::Connected(Box::new(t.info.clone()), t.rev_name()));
                *slot = Some(t);
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    out.log(NOTE, "Automatic Mode is stopped.");
    out.send(Msg::AutoStopped);
}

/// Chuỗi hex thành các mẫu byte: đúng thứ tự trong bộ nhớ, và đảo lại như số 16/32 bit đang hiển thị.
fn hex_patterns(s: &str) -> Vec<Vec<u8>> {
    let t: String = s.trim().trim_start_matches("0x").trim_start_matches("0X").chars().filter(|c| !c.is_whitespace()).collect();
    let t = if t.len() % 2 == 1 { format!("0{t}") } else { t };
    let b: Option<Vec<u8>> = (0..t.len() / 2).map(|i| t.get(2 * i..2 * i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect();
    let Some(b) = b else { return vec![] };
    let mut r = b.clone();
    r.reverse();
    if matches!(b.len(), 2 | 4) && r != b { vec![r, b] } else { vec![b] }
}

#[cfg(test)]
mod tests {
    #[test]
    fn find_accepts_displayed_words_and_byte_order() {
        assert_eq!(super::hex_patterns("20002000"), [vec![0, 0x20, 0, 0x20], vec![0x20, 0, 0x20, 0]]);
        assert_eq!(super::hex_patterns("0xF"), [vec![15]]);
        assert!(super::hex_patterns("zz").is_empty());
    }
    /// Mọi id mà code dùng phải có trong layout, nếu không control sẽ âm thầm biến mất.
    #[test]
    fn register_boxes_exist() {
        let j = include_str!("../layout/core.json");
        assert!(super::REGS.iter().all(|r| j.contains(&format!("\"{}\"", r.0))));
        let j = include_str!("../layout/option_bytes.json");
        assert!(super::USER.iter().all(|r| j.contains(&format!("\"{}\"", r.0))));
    }
}
