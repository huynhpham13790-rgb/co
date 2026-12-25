//! Trang Configuration: Device, Compile, Link, Output, User, Debugger, Download.
use crate::{
    build,
    model::{self, Project},
    ui::{self, hex, Row},
    views::MAKERS,
    App, Page,
};
use egui::{pos2, vec2, Align2, Color32, Id, Pos2, Rect, Sense, Stroke, Ui};
use std::collections::HashSet;
use winkit::{
    scroll::{self, BAR},
    skin, Ev, Form,
};

const TABS: [&str; 7] = ["Device", "Compile", "Link", "Output", "User", "Debugger", "Download"];
const W: i32 = 884;
const H: i32 = 520;

const COMPILE: &[Row] = &[
    ("group", "g1>", 11, 18, 861, 43, "Options"),
    ("label", "l1", 19, 37, 34, 14, "FPU:"),
    ("combo", "fpu", 54, 33, 93, 21, "Not use FPU|Use FPU(softfp)|Use FPU(hard)"),
    ("label", "l2", 181, 37, 70, 14, "Optimization:"),
    ("combo", "opt", 254, 33, 140, 21, "None (-O0)|Optimizate (-O1)|Optimizate More (-O2)|Optimizate Most (-O3)|Optimizate Size (-Os)"),
    ("check", "cpp", 432, 34, 160, 18, "Support C++"),
    ("group", "g2", 11, 69, 428, 141, "Includepaths"),
    ("list", "inc", 19, 84, 309, 118, ""),
    ("button", "inc+", 338, 84, 53, 22, "Add"),
    ("button", "inc-", 338, 111, 53, 22, "Remove"),
    ("group", "g3>", 444, 69, 428, 141, "Defined Symbols"),
    ("list", "def", 452, 84, 309, 118, ""),
    ("button", "def+", 771, 84, 53, 22, "Add"),
    ("button", "def-", 771, 111, 53, 22, "Remove"),
    ("group", "g4>", 11, 218, 861, 41, "Misc Controls"),
    ("edit", "misc>", 19, 233, 795, 18, ""),
    ("group", "g5>", 11, 267, 861, 54, "Compiler Control String"),
    ("memo:ro", "str>", 19, 282, 795, 31, ""),
];
const LINK: &[Row] = &[
    ("group", "g1", 11, 18, 428, 141, "Options"),
    ("check", "mem", 18, 32, 230, 18, "Use Memory Layout from Memory Window"),
    ("check", "gc", 18, 53, 200, 18, "Discard unused sections"),
    ("check", "nostart", 18, 74, 270, 18, "Don't use the standard system startup files"),
    ("label", "l1", 24, 125, 44, 14, "Library:"),
    ("combo", "lib", 71, 119, 125, 21, "Not use C Library|Use base C Library|Use nano C Library|Semihosting|Retarget"),
    ("group", "g2>", 444, 18, 428, 141, "Linked Libraries"),
    ("list", "libs", 452, 33, 309, 118, ""),
    ("button", "libs+", 771, 33, 53, 22, "Add"),
    ("button", "libs-", 771, 60, 53, 22, "Remove"),
    ("group", "g3>", 11, 167, 861, 137, "Memory Areas"),
    ("group", "g31", 19, 185, 417, 80, "Read/only Memory Area"),
    ("label", "m1", 27, 200, 50, 14, "on-chip"),
    ("label", "m2", 146, 200, 40, 14, "Start"),
    ("label", "m3", 330, 200, 40, 14, "Size"),
    ("label", "m4", 27, 220, 44, 14, "IROM1"),
    ("edit", "IROM1.s", 73, 217, 172, 18, ""),
    ("edit", "IROM1.l", 255, 217, 173, 18, ""),
    ("label", "m5", 27, 243, 44, 14, "IROM2"),
    ("edit", "IROM2.s", 73, 240, 172, 18, ""),
    ("edit", "IROM2.l", 255, 240, 173, 18, ""),
    ("group", "g32", 446, 185, 418, 80, "Read/write Memory Area"),
    ("label", "n1", 454, 200, 50, 14, "on-chip"),
    ("label", "n2", 573, 200, 40, 14, "Start"),
    ("label", "n3", 758, 200, 40, 14, "Size"),
    ("label", "n4", 454, 220, 44, 14, "IRAM1"),
    ("edit", "IRAM1.s", 500, 217, 173, 18, ""),
    ("edit", "IRAM1.l", 683, 217, 173, 18, ""),
    ("label", "n5", 454, 243, 44, 14, "IRAM2"),
    ("edit", "IRAM2.s", 500, 240, 173, 18, ""),
    ("edit", "IRAM2.l", 683, 240, 173, 18, ""),
    ("radio", "dflash", 24, 276, 94, 18, "Debug in Flash"),
    ("radio", "dram", 124, 276, 100, 18, "Debug in RAM"),
    ("group", "g4>", 11, 313, 861, 43, "Scatter File"),
    ("edit:ro", "sct>", 19, 329, 744, 18, ""),
    ("button", "sct..|", 773, 327, 21, 22, "..."),
    ("button", "sctedit|", 804, 327, 30, 22, "Edit"),
    ("group", "g5>", 11, 366, 861, 41, "Misc Controls"),
    ("edit", "misc>", 19, 381, 795, 18, ""),
    ("group", "g6>", 11, 415, 861, 54, "Linker Control String"),
    ("memo:ro", "str>", 19, 430, 795, 31, ""),
];
const OUTPUT: &[Row] = &[
    ("group", "g1>", 11, 18, 861, 135, "Options"),
    ("label", "l1", 19, 34, 104, 14, "Name of Executable:"),
    ("edit", "name", 130, 32, 162, 18, ""),
    ("label", "l2", 314, 34, 100, 14, "Path of Executable:"),
    ("edit:ro", "path>", 418, 32, 416, 18, ""),
    ("button", "path..|", 844, 30, 21, 22, "..."),
    ("bevel", "b1>", 19, 57, 845, 2, ""),
    ("radio", "elf", 19, 65, 150, 18, "Create Executable(.elf):"),
    ("radio", "lib", 19, 128, 130, 18, "Create Library(.a)"),
    ("check", "hex", 49, 86, 110, 18, "Create HEX File"),
    ("check", "bin", 49, 107, 110, 18, "Create BIN File"),
];
const USER: &[Row] = &[
    ("label", "vars", 13, 14, 90, 12, "Buildin variables"),
    ("group", "g1", 11, 35, 428, 69, "Before Build/Rebuild"),
    ("check", "b1c", 18, 50, 56, 18, "Run#1"),
    ("edit", "b1", 78, 50, 326, 18, ""),
    ("button", "b1..", 410, 48, 21, 22, "..."),
    ("check", "b2c", 18, 77, 56, 18, "Run#2"),
    ("edit", "b2", 78, 77, 326, 18, ""),
    ("button", "b2..", 410, 75, 21, 22, "..."),
    ("group", "g2>", 444, 35, 428, 69, "After Build/Rebuild"),
    ("check", "a1c", 451, 50, 56, 18, "Run#1"),
    ("edit", "a1", 511, 50, 326, 18, ""),
    ("button", "a1..", 843, 48, 21, 22, "..."),
    ("check", "a2c", 451, 77, 56, 18, "Run#2"),
    ("edit", "a2", 511, 77, 326, 18, ""),
    ("button", "a2..", 843, 75, 21, 22, "..."),
    ("group", "g3>", 11, 115, 861, 36, "Before Debug"),
    ("check", "auto", 18, 127, 190, 18, "Auto Compile Before Debugging"),
];
const DEBUGGER: &[Row] = &[
    ("group", "g1>", 11, 18, 861, 41, "Hardware"),
    ("label", "l1", 19, 34, 44, 14, "Adapter"),
    ("combo", "adapter", 67, 30, 265, 21, "ST-Link|J-Link|CMSIS-DAP|CoLink|CoLinkEx|ULINK2"),
    ("label", "l2", 343, 34, 26, 14, "Port"),
    ("combo", "debugMode", 373, 30, 200, 21, "SWD|JTAG"),
    ("label", "l3", 584, 34, 76, 14, "Max Clock(Hz)"),
    ("combo", "clockDiv>", 668, 30, 197, 21, "2M|1M|500K|300K|100K"),
    ("group", "g2>", 11, 69, 861, 37, "Startup"),
    ("check", "runToMain", 18, 83, 90, 18, "Run to main"),
    ("group", "g3>", 11, 116, 861, 51, "Advance"),
    ("label", "l4", 19, 137, 60, 14, "Reset Mode"),
    ("combo", "resetMode", 83, 133, 111, 21, "SYSRESETREQ|VECTRESET|HWRESET"),
    ("check", "ifSemihost", 224, 135, 130, 18, "Semihosting Enable"),
    ("check", "ifCacheRom", 371, 135, 130, 18, "CacheRom Enable"),
    ("group", "g4>", 11, 177, 861, 41, "TargetInfo"),
    ("label", "l5", 19, 193, 88, 14, "Host IP Address:"),
    ("edit:center", "ip0", 110, 191, 44, 18, ""),
    ("label", "d0", 155, 195, 4, 14, "."),
    ("edit:center", "ip1", 157, 191, 44, 18, ""),
    ("label", "d1", 202, 195, 4, 14, "."),
    ("edit:center", "ip2", 204, 191, 44, 18, ""),
    ("label", "d2", 249, 195, 4, 14, "."),
    ("edit:center", "ip3", 251, 191, 44, 18, ""),
    ("label", "l6", 495, 193, 70, 14, "Port Number:"),
    ("edit:center", "portNumber", 565, 191, 230, 18, ""),
];
const DOWNLOAD: &[Row] = &[
    ("group", "g1>", 11, 18, 862, 37, "Download"),
    ("check", "autoDownload", 18, 32, 200, 18, "Auto Download Before Debugging"),
    ("group", "g2>", 11, 65, 862, 37, "Verify"),
    ("check", "verify", 18, 79, 150, 18, "Verify After Download"),
    ("group", "g3>", 11, 112, 862, 37, "Erase"),
    ("radio", "full", 18, 126, 96, 18, "Erase Full Chip"),
    ("radio", "part", 134, 126, 96, 18, "Erase Effected"),
    ("radio", "none", 248, 126, 90, 18, "Do not Erase"),
    ("group", "g4>", 11, 159, 862, 155, "Programming Algorithm"),
    ("list", "alg>", 19, 175, 846, 101, ""),
    ("button", "alg+", 19, 283, 40, 22, "Add..."),
    ("button", "alg-", 74, 283, 53, 22, "Remove"),
    ("button", "algd", 142, 283, 44, 22, "default"),
];

pub struct Config {
    pub tab: usize,
    forms: Vec<Form>,
    pick: ChipTree,
}

/// Cây chọn chip dùng chung cho tab Device và trang Chip của New Project.
pub struct ChipTree {
    pub filter: String,
    open: HashSet<String>,
    pub sel: Option<i64>,
    y: f32,
    dy: f32,
    /// Nút đang chọn không phải chip: (hãng, dòng).
    node: (String, String),
}
impl ChipTree {
    pub fn new(ix: &model::Index, sel: Option<i64>) -> Self {
        let mut t = ChipTree { filter: String::new(), open: HashSet::new(), sel, y: 0.0, dy: 0.0, node: Default::default() };
        if let Some(m) = sel.and_then(|i| ix.mcu(i)) {
            t.open.insert(m.manufacturer.clone());
            t.open.insert(format!("{}/{}", m.manufacturer, m.series));
            t.y = -1.0;
        }
        t
    }
    /// Vẽ cây (trái) và mô tả chip (phải). Trả về true khi bấm đúp vào chip.
    pub fn show(&mut self, ui: &mut Ui, ix: &model::Index, r: Rect, left: f32, right_gap: f32, live: bool) -> bool {
        const ROW: f32 = 20.0;
        let mut dbl = false;
        let sunken = |ui: &Ui, r: Rect| {
            ui.painter().rect_filled(r, 0.0, Color32::WHITE);
            skin::border(ui.painter(), r, hex(0xa0a0a0));
        };
        let f = Rect::from_min_size(r.min, vec2(left, 19.0));
        sunken(ui, f);
        ui.put(f.shrink(1.0), egui::TextEdit::singleline(&mut self.filter).hint_text("type filter text").font(skin::ide_font()).frame(egui::Frame::NONE).margin(vec2(4.0, 1.0)).interactive(live));
        let t = Rect::from_min_max(f.left_bottom() + vec2(0.0, 5.0), pos2(f.right(), r.bottom()));
        sunken(ui, t);
        let q = self.filter.trim().to_uppercase();
        let mut rows: Vec<(usize, String, String, Option<i64>)> = vec![];
        for m in MAKERS {
            let chips: Vec<&model::Mcu> = ix.mcus.iter().filter(|c| c.manufacturer == m && (q.is_empty() || c.name.to_uppercase().contains(&q) || c.series.to_uppercase().contains(&q))).collect();
            if !q.is_empty() && chips.is_empty() {
                continue;
            }
            rows.push((0, m.into(), m.into(), None));
            if q.is_empty() && !self.open.contains(m) {
                continue;
            }
            let mut series: Vec<&str> = vec![];
            chips.iter().for_each(|c| {
                if !series.contains(&c.series.as_str()) {
                    series.push(&c.series);
                }
            });
            for s in series {
                let key = format!("{m}/{s}");
                rows.push((1, key.clone(), s.into(), None));
                if q.is_empty() && !self.open.contains(&key) {
                    continue;
                }
                rows.extend(chips.iter().filter(|c| c.series == s).map(|c| (2, key.clone(), c.name.clone(), Some(c.id))));
            }
        }
        let v = t.shrink(1.0);
        let total = rows.len() as f32 * ROW + 4.0;
        if self.y < 0.0 {
            let at = rows.iter().position(|r| r.3.is_some() && r.3 == self.sel).unwrap_or(0) as f32;
            self.y = at * ROW - v.height() / 2.0;
        }
        if ui.rect_contains_pointer(v) && live {
            self.y -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        self.y = self.y.clamp(0.0, (total - v.height()).max(0.0)).round();
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(v));
        for (i, (d, key, text, id)) in rows.iter().enumerate() {
            let row = Rect::from_min_size(pos2(v.left(), v.top() + 1.0 + i as f32 * ROW - self.y), vec2(v.width(), ROW));
            if row.bottom() < v.top() || row.top() > v.bottom() {
                continue;
            }
            let open = id.is_none().then(|| !q.is_empty() || self.open.contains(key));
            let on = id.map_or(self.sel.is_none() && self.node.0 == *key, |i| Some(i) == self.sel);
            let x = row.left() + 22.0 + *d as f32 * 19.0;
            let (tog, resp) = ui::tree_row(ui, ("chip-tree", key, text, d), row, *d, open, "", "", false, skin::ide_font());
            let p = ui.painter();
            glyph(p, pos2(x + 7.0, row.center().y), *d);
            let g = p.layout_no_wrap(text.clone(), skin::ide_font(), if on { Color32::WHITE } else { Color32::BLACK });
            if on {
                p.rect_filled(Rect::from_min_size(pos2(x + 17.0, row.top()), vec2(g.size().x + 5.0, ROW)), 0.0, hex(0x3399ff));
            }
            p.galley(pos2(x + 18.0, row.top() + 3.0), g, Color32::BLACK);
            if !live {
                continue;
            }
            if (tog || resp.double_clicked() && id.is_none()) && !self.open.remove(key) {
                self.open.insert(key.clone());
            }
            if resp.clicked() {
                self.sel = *id;
                self.node = (key.clone(), String::new());
                self.dy = 0.0;
            }
            dbl |= resp.double_clicked() && id.is_some();
        }
        ui.set_clip_rect(clip);
        scroll::bar(ui, "chip-tree", Rect::from_min_max(pos2(v.right() - BAR, v.top()), v.max), true, total, v.height(), ROW, &mut self.y);

        // bên phải
        let rx = r.left() + left + 6.0;
        let info = Rect::from_min_max(pos2(rx, r.top()), pos2(r.right() - right_gap, r.top() + 69.0));
        sunken(ui, info);
        let m = self.sel.and_then(|i| ix.mcu(i));
        let node = self.node.0.split_once('/').map_or((self.node.0.as_str(), ""), |x| x);
        let vals = m.map_or([node.0, node.1, "", ""], |m| [&m.manufacturer, &m.series, &m.name, "ARM"]);
        for (i, (k, v)) in ["Manufacturer:", "Series:", "Device:", "Toolset:"].iter().zip(vals).enumerate() {
            let y = info.top() + 13.0 + 14.0 * i as f32;
            skin::text(ui.painter(), pos2(rx + 6.0, y), Align2::LEFT_CENTER, k, skin::ide_font(), Color32::BLACK);
            skin::text(ui.painter(), pos2(rx + if left < 210.0 && right_gap == 0.0 { 123.0 } else { 87.0 }, y), Align2::LEFT_CENTER, v, skin::bold(12.0), Color32::BLACK);
        }
        let d = Rect::from_min_max(pos2(rx, info.bottom() + 3.0), r.max);
        sunken(ui, d);
        if let Some(m) = m {
            let v = d.shrink(1.0);
            let job = describe(m, (v.width() - BAR - 30.0).max(100.0));
            let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
            let total = g.size().y + 40.0;
            if ui.rect_contains_pointer(v) && live {
                self.dy -= ui.input(|i| i.smooth_scroll_delta().y);
            }
            self.dy = self.dy.clamp(0.0, (total - v.height()).max(0.0)).round();
            ui.painter().with_clip_rect(clip.intersect(v)).galley(v.min + vec2(12.0, 22.0 - self.dy), g, Color32::BLACK);
            if total > v.height() {
                scroll::bar(ui, "chip-doc", Rect::from_min_max(pos2(v.right() - BAR, v.top()), v.max), true, total, v.height(), 12.0, &mut self.dy);
            }
        }
        dbl && live
    }
}
/// Cờ (hãng), thẻ (dòng), con chip.
fn glyph(p: &egui::Painter, c: Pos2, d: usize) {
    let k = hex(0x2b2b2b);
    let poly = |v: &[(f32, f32)]| p.add(egui::Shape::convex_polygon(v.iter().map(|q| c + vec2(q.0, q.1)).collect(), k, Stroke::NONE));
    match d {
        0 => {
            p.vline(c.x - 6.5, c.y - 8.0..=c.y + 8.0, Stroke::new(1.5, k));
            poly(&[(-6.0, -8.0), (1.0, -7.0), (8.0, -8.0), (8.0, 3.0), (1.0, 4.0), (-6.0, 3.0)]);
        }
        1 => {
            poly(&[(-1.0, -8.0), (7.0, -1.0), (7.0, 5.0), (0.0, 8.0), (-7.0, 5.0), (-7.0, -2.0)]);
            p.circle_filled(c + vec2(-3.0, 3.0), 1.3, Color32::WHITE);
        }
        _ => {
            p.rect_filled(Rect::from_center_size(c, vec2(15.0, 17.0)), 2.0, k);
            for i in 0..8 {
                p.rect_filled(Rect::from_center_size(c + vec2(if i % 2 == 0 { -3.5 } else { 3.5 }, -5.5 + 3.7 * (i / 2) as f32), vec2(2.2, 2.0)), 0.0, Color32::WHITE);
            }
        }
    }
}
fn describe(m: &model::Mcu, w: f32) -> egui::text::LayoutJob {
    let mut j = egui::text::LayoutJob::default();
    j.wrap.max_width = w.min(260.0);
    let f = |c| egui::TextFormat { font_id: skin::ide_font(), color: c, line_height: Some(12.0), ..Default::default() };
    let blue = hex(0x0000d0);
    j.append(&format!("{}\n\n", m.name), 0.0, f(blue));
    j.append("Descriptions:\n", 0.0, f(blue));
    j.append(&format!("{}\n\n", m.description.trim()), 0.0, f(Color32::BLACK));
    j.append("Key Parameters:\n", 0.0, f(blue));
    for x in &m.features {
        j.append(&format!("●     {}\n", x.trim()), 0.0, f(Color32::BLACK));
    }
    j
}

const ERASE: [(&str, &str); 3] = [("full", "Erase Full Chip"), ("part", "Erase Effected"), ("none", "Do not Erase")];

impl Config {
    pub fn new(a: &App) -> Self {
        let forms = [("Compile", COMPILE), ("Link", LINK), ("Output", OUTPUT), ("User", USER), ("Debugger", DEBUGGER), ("Download", DOWNLOAD)]
            .iter()
            .map(|(n, r)| {
                // khung nhóm và control lệch nhau vài điểm so với gốc của ô chứa tab
                let dy = if *n == "Compile" { 7 } else { 9 };
                let r: Vec<Row> = r.iter().map(|&(k, i, x, y, w, h, t)| if k == "group" { (k, i, x, y + dy - 4, w, h + 4, t) } else { (k, i, x, y + dy, w, h, t) }).collect();
                let mut f = ui::form(n, W, H, &r);
                f.memo_font = skin::ide_font();
                f.bg = Color32::WHITE;
                f
            })
            .collect();
        let mut c = Config { tab: 1, forms, pick: ChipTree::new(&a.ix, a.proj.as_ref().map(|p| p.device().0)) };
        if let Some(p) = &a.proj {
            c.load(p, &family(a));
        }
        c
    }
    /// Đổ giá trị từ project vào các control.
    pub fn load(&mut self, p: &Project, fam: &str) {
        let [c, l, o, u, d, w] = &mut self.forms[..] else { return };
        c.select("opt", p.opt("Compile", "OptimizationLevel").parse().unwrap_or(0));
        let fpu = Some(p.opt("Compile", "FPU")).filter(|s| !s.is_empty()).unwrap_or(p.opt("Compile", "UseFPU"));
        c.select("fpu", fpu.parse().unwrap_or(0));
        c.enable("fpu", fam.contains("M4"));
        c.check("cpp", p.on("Compile", "SupportCPlusplus"));
        c.s("inc").items = p.list("Compile", "Includepaths");
        c.s("def").items = p.list("Compile", "DefinedSymbols");
        c.set("misc", p.opt("Compile", "UserEditCompiler"));

        l.check("mem", p.opt("Link", "UseMemoryLayout") != "0");
        l.check("gc", p.opt("Link", "DiscardUnusedSections") != "0");
        l.check("nostart", p.opt("Link", "nostartfiles") != "0");
        l.select("lib", build::LIBS.iter().position(|x| *x == p.opt("Link", "Library")).unwrap_or(0));
        l.s("libs").items = p.list("Link", "LinkedLibraries");
        for n in ["IROM1", "IROM2", "IRAM1", "IRAM2"] {
            let (s, z) = p.mem(n);
            l.set(&format!("{n}.s"), &s);
            l.set(&format!("{n}.l"), &z);
        }
        let ram = p.target().kid("BuildOption").and_then(|b| b.kid("Link")).and_then(|l| l.kid("MemoryAreas")).is_some_and(|m| m.get("debugInFlashNotRAM") == "0");
        l.check("dflash", !ram);
        l.check("dram", ram);
        l.set("sct", &build::scatter(p));
        l.set("misc", p.opt("Link", "UserEditLinker"));

        o.set("name", p.opt("Output", "Name"));
        o.set("path", p.opt("Output", "Path"));
        let lib = p.opt("Output", "OutputFileType") == "1";
        o.check("elf", !lib);
        o.check("lib", lib);
        o.check("hex", p.on("Output", "HEX"));
        o.check("bin", p.on("Output", "BIN"));

        let runs = |k: &str| p.target().kid("BuildOption").and_then(|b| b.kid("User")).map_or(vec![], |u| u.all("UserRun").filter(|r| r.get("type") == k).map(|r| (r.get("checked") == "1", r.get("value").to_string())).collect::<Vec<_>>());
        for (k, t) in [("b", "Before"), ("a", "After")] {
            for (i, (on, v)) in runs(t).into_iter().enumerate().take(2) {
                u.check(&format!("{k}{}c", i + 1), on);
                u.set(&format!("{k}{}", i + 1), &v);
            }
        }
        u.check("auto", p.opt("Debug", "CompileBeforeDebug") != "0");

        for k in ["adapter", "debugMode", "clockDiv", "resetMode"] {
            let v = p.opt("Debug", k).to_string();
            let i = d.s(k).items.iter().position(|x| *x == v);
            let n = d.s(k).items.len();
            if i.is_none() && !v.is_empty() {
                d.s(k).items.push(v);
            }
            d.select(k, i.unwrap_or(if p.opt("Debug", k).is_empty() { 0 } else { n }));
        }
        for k in ["runToMain", "ifSemihost", "ifCacheRom"] {
            d.check(k, p.on("Debug", k));
        }
        for (i, x) in p.opt("Debug", "ipAddress").split('.').enumerate().take(4) {
            d.set(&format!("ip{i}"), x);
        }
        d.set("portNumber", p.opt("Debug", "portNumber"));

        w.check("autoDownload", p.on("Debug", "autoDownload"));
        w.check("verify", p.on("Debug", "verify"));
        for (id, n) in ERASE {
            w.check(id, p.opt("Debug", "downloadFuction") == n);
        }
        w.s("alg").items = vec!["file Path".into(), model::repo_root().join("flash").join(p.opt("Debug", "defaultAlgorithm")).display().to_string()];
        self.strings(p, fam);
    }
    /// Ô vùng nhớ ghi sai số, chưa được ghi vào project.
    pub fn bad_mem(&self) -> Option<String> {
        let f = &self.forms[1];
        ["IROM1", "IROM2", "IRAM1", "IRAM2"].iter().flat_map(|n| [(n, "s", "start"), (n, "l", "size")]).find_map(|(n, k, t)| {
            let s = f.text(&format!("{n}.{k}"));
            (!s.trim().is_empty() && model::num(s).is_none()).then(|| format!("Invalid {n} {t}: '{s}'"))
        })
    }
    /// Cập nhật chuỗi lệnh compiler/linker và trạng thái bật tắt.
    fn strings(&mut self, p: &Project, fam: &str) {
        let k = self.tab;
        let [c, l, o, ..] = &mut self.forms[..] else { return };
        let texts = [build::compiler_string(p, fam), build::linker_string(p, fam)];
        for (f, s) in [&mut *c, &mut *l].into_iter().zip(texts) {
            f.clear_log("str");
            f.log("str", &s, Color32::BLACK);
            f.s("str").wrap = true;
        }
        for (f, b, x) in [(&mut *c, "inc-", "inc"), (&mut *l, "libs-", "libs")] {
            let on = f.s(x).sel.is_some();
            f.enable(b, on);
        }
        let on = c.s("def").sel.is_some();
        c.enable("def-", on);
        let own = !l.checked("mem");
        for x in ["sct..", "sctedit"] {
            l.enable(x, own);
        }
        for n in ["IROM1", "IROM2", "IRAM1", "IRAM2"] {
            l.enable(&format!("{n}.s"), !own);
            l.enable(&format!("{n}.l"), !own);
        }
        let elf = o.checked("elf");
        o.enable("hex", elf);
        o.enable("bin", elf);
        let _ = k;
    }
}

/// Mã hãng ghi trong .coproj.
pub fn maker_id(m: &model::Mcu) -> i64 {
    MAKERS.iter().position(|x| *x == m.manufacturer).map_or(0, |i| i as i64 + 1)
}
pub fn family(a: &App) -> String {
    a.mcu().map_or("Cortex M0".into(), |m| m.family.clone())
}
/// Thêm "..." cho đường dẫn: ghi tương đối theo thư mục project.
fn rel(p: &Project, f: &std::path::Path) -> String {
    model::relative(&p.dir, f)
}

impl App {
    pub fn config_page(&mut self, ui: &mut Ui, r: Rect) {
        let live = self.live();
        let i = self.cur;
        let Some(Page::Config(_)) = self.pages.get(i) else { return };
        let Page::Config(mut c) = std::mem::replace(&mut self.pages[i], Page::Welcome) else { return };
        self.config_ui(ui, r, &mut c, live);
        // hộp thoại có thể đã đổi danh sách tab
        if let Some(p) = self.pages.get_mut(i) {
            *p = Page::Config(c);
        }
    }
    fn config_ui(&mut self, ui: &mut Ui, r: Rect, c: &mut Config, live: bool) {
        let p = ui.painter().clone();
        ui::header(ui, Rect::from_min_size(r.min, vec2(r.width(), 31.0)));
        skin::text(&p, r.min + vec2(6.0, 15.0), Align2::LEFT_CENTER, "Configuration", skin::bold(16.0), ui::TITLE);
        let box_ = Rect::from_min_max(r.min + vec2(6.0, 62.0), r.max - vec2(8.0, 13.0));
        p.rect_filled(Rect::from_min_size(r.min + vec2(6.0, 43.0), vec2(r.width() - 14.0, 19.0)), 0.0, hex(0xf5f5f5));
        p.rect(box_, 0.0, Color32::WHITE, Stroke::new(1.0, hex(0xb0b0b0)), egui::StrokeKind::Inside);
        let mut x = r.left() + 8.0;
        for (i, t) in TABS.iter().enumerate() {
            let w = [47.0, 50.0, 47.0, 48.0, 47.0, 60.0, 58.0][i];
            let on = c.tab == i;
            let b = Rect::from_min_size(pos2(x, r.top() + if on { 42.0 } else { 44.0 }), vec2(w, if on { 21.0 } else { 18.0 }));
            p.rect(b, egui::CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }, if on { Color32::WHITE } else { hex(0xf0f0f0) }, Stroke::new(1.0, hex(0xacacac)), egui::StrokeKind::Inside);
            if on {
                p.hline(b.left() + 1.0..=b.right() - 1.0, b.bottom() - 0.5, Stroke::new(1.0, Color32::WHITE));
            }
            skin::text(&p, b.center(), Align2::CENTER_CENTER, t, skin::ide_font(), Color32::BLACK);
            if ui.interact(b, Id::unique(("cfg-tab", i)), Sense::click()).clicked() && live {
                c.tab = i;
            }
            x += w + 1.0;
        }
        ui::header(ui, Rect::from_min_size(box_.min + vec2(1.0, 1.0), vec2(box_.width() - 2.0, 15.0)));
        skin::text(&p, box_.min + vec2(10.0, 9.0), Align2::LEFT_CENTER, if c.tab == 6 { "DownLoad" } else { TABS[c.tab] }, skin::bold(12.0), hex(0x336699));
        let body = Rect::from_min_max(box_.min + vec2(1.0, 16.0), box_.max - vec2(1.0, 1.0));
        if self.proj.is_none() {
            return;
        }
        if c.tab == 0 {
            return self.device_tab(ui, body, c, live);
        }
        // form vẽ theo tọa độ của ô chứa tab
        let k = c.tab - 1;
        let area = Rect::from_min_max(box_.min, box_.max - vec2(1.0, 1.0));
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(body));
        let ev = c.forms[k].show(ui, Rect::from_min_size(area.min, vec2(area.width(), H as f32)), live);
        ui.set_clip_rect(clip);
        if let Some(t) = c.bad_mem().filter(|_| k == 1) {
            skin::text(ui.painter(), box_.min + vec2(120.0, 9.0), Align2::LEFT_CENTER, &t, skin::ide_font(), Color32::RED);
        }
        let changed = !ev.is_empty();
        for e in ev {
            self.config_event(c, k, e);
        }
        if changed {
            let fam = family(self);
            if let Some(p) = &self.proj {
                c.strings(p, &fam);
            }
            self.save_project();
        }
    }

    fn device_tab(&mut self, ui: &mut Ui, r: Rect, c: &mut Config, live: bool) {
        let ix = self.ix.clone();
        let b = Rect::from_min_max(r.min + vec2(12.0, 5.0), r.max - vec2(12.0, 10.0));
        skin::border(ui.painter(), b, hex(0xa0a0a0));
        let i = b.shrink(6.0);
        c.pick.show(ui, &ix, i, 200.0, 134.0, live);
        let cur = self.proj.as_ref().unwrap().device().0;
        let on = c.pick.sel.is_some_and(|s| s != cur) && live;
        let btn = Rect::from_min_size(pos2(i.right() - 92.0, i.top() + 24.0), vec2(87.0, 22.0));
        let q = ui.interact(btn, Id::unique("change-dev"), if on { Sense::click() } else { Sense::hover() });
        ui.painter().rect(btn, 2.0, if on && q.hovered() { hex(0xe5f1fb) } else { hex(0xfdfdfd) }, Stroke::new(1.0, hex(0xadadad)), egui::StrokeKind::Inside);
        skin::text(ui.painter(), btn.center(), Align2::CENTER_CENTER, "Change Device", skin::ide_font(), if on { Color32::BLACK } else { skin::GRAY });
        if q.clicked() && on {
            let id = c.pick.sel.unwrap();
            let go = move |a: &mut App| a.change_device(id);
            if self.proj.as_ref().unwrap().comps().is_empty() {
                go(self);
                let fam = family(self);
                c.load(self.proj.as_ref().unwrap(), &fam);
            } else {
                self.ask("Change Device", "The components you have checked may not  suit for the new device. Are you sure?", go);
            }
        }
    }
    pub fn change_device(&mut self, id: i64) {
        let ix = self.ix.clone();
        let (Some(m), Some(p)) = (ix.mcu(id), &mut self.proj) else { return };
        p.set_device(ix.mcu(p.device().0), m, maker_id(m));
        self.repo.chip = Some(id);
        self.save_project();
        let fam = m.family.clone();
        if let (Some(Page::Config(c)), Some(p)) = (self.pages.iter_mut().find(|p| matches!(p, Page::Config(_))), &self.proj) {
            c.load(p, &fam);
        }
    }

    fn config_event(&mut self, c: &mut Config, k: usize, e: Ev) {
        let (id, click) = match &e {
            Ev::Click(i) => (i.clone(), true),
            Ev::Change(i) => (i.clone(), false),
            _ => return,
        };
        let f = &mut c.forms[k];
        let id = id.as_str();
        let bit = |b: bool| if b { "1" } else { "0" };
        if click && matches!(id, "inc+" | "def+" | "libs+") {
            match id {
                "def+" => self.dlg = Some(crate::dialogs::Dlg::input("Defined symbols (-D)", "Enter Value", "", |a, s| a.add_item("Compile", "DefinedSymbols", &s))),
                "inc+" => {
                    let d = self.proj.as_ref().unwrap().dir.clone();
                    if let Some(x) = winkit::FileDialog::new().set_title("Add directory path").set_directory(&d).pick_folder() {
                        let s = rel(self.proj.as_ref().unwrap(), &x);
                        f.s("inc").items.push(if s.is_empty() { ".".into() } else { s });
                    }
                }
                _ => {
                    let d = self.proj.as_ref().unwrap().dir.clone();
                    for x in winkit::FileDialog::new().set_title("Add library").set_directory(&d).add_filter("*.a", &["a"]).pick_files().unwrap_or_default() {
                        let s = rel(self.proj.as_ref().unwrap(), &x);
                        f.s("libs").items.push(s);
                    }
                }
            }
        }
        for (b, l) in [("inc-", "inc"), ("def-", "def"), ("libs-", "libs")] {
            if click && id == b {
                if let Some(i) = f.s(l).sel.take() {
                    f.s(l).items.remove(i);
                }
            }
        }
        if click && id == "sct.." {
            if let Some(x) = winkit::FileDialog::new().set_title("Select Link File").add_filter("*.ld", &["ld"]).pick_file() {
                f.set("sct", &x.display().to_string());
            }
        }
        if click && id == "path.." {
            if let Some(x) = winkit::FileDialog::new().set_title("Select Output Folder").set_directory(&self.proj.as_ref().unwrap().dir).pick_folder() {
                let s = rel(self.proj.as_ref().unwrap(), &x);
                f.set("path", &format!("{}/", if s.is_empty() { "." } else { &s }));
            }
        }
        if click && id.len() == 4 && id.ends_with("..") && k == 3 {
            if let Some(x) = winkit::FileDialog::new().set_title("Select an executable file").pick_file() {
                f.set(&id[..2], &x.display().to_string());
            }
        }
        if click && id == "algd" {
            if let (Some(m), Some(p)) = (self.ix.mcu(self.proj.as_ref().map_or(0, |p| p.device().0)), &mut self.proj) {
                p.set_opt("Debug", "defaultAlgorithm", &model::default_algo(m));
                let s = model::repo_root().join("flash").join(p.opt("Debug", "defaultAlgorithm")).display().to_string();
                f.s("alg").items = vec!["file Path".into(), s];
            }
        }
        if click && matches!(id, "alg+" | "alg-") {
            self.msg = Some(winkit::MsgBox::new(winkit::MsgIcon::Info, "Programming Algorithm", "Bản Linux nạp flash bằng thuật toán có sẵn cho từng chip nên không cần chọn file."));
            return;
        }
        let Some(p) = &mut self.proj else { return };
        match k {
            0 => {
                p.set_opt("Compile", "OptimizationLevel", &f.sel("opt").to_string());
                p.set_opt("Compile", "FPU", &f.sel("fpu").to_string());
                p.set_opt("Compile", "UseFPU", bit(f.sel("fpu") > 0));
                p.set_opt("Compile", "SupportCPlusplus", bit(f.checked("cpp")));
                p.set_opt("Compile", "UserEditCompiler", f.text("misc"));
                p.set_list("Compile", "Includepaths", &f.s("inc").items.clone());
                p.set_list("Compile", "DefinedSymbols", &f.s("def").items.clone());
            }
            1 => {
                p.set_opt("Link", "UseMemoryLayout", bit(f.checked("mem")));
                p.set_opt("Link", "DiscardUnusedSections", bit(f.checked("gc")));
                p.set_opt("Link", "nostartfiles", bit(f.checked("nostart")));
                p.set_opt("Link", "Library", build::LIBS[f.sel("lib").min(4)]);
                p.set_opt("Link", "UserEditLinker", f.text("misc"));
                let libs = f.s("libs").items.clone();
                p.sect_mut("Link").at("LinkedLibraries").kids = libs
                    .iter()
                    .map(|x| {
                        let (d, n) = x.rsplit_once('/').unwrap_or((".", x));
                        let n = n.trim_end_matches(".a");
                        crate::xml::Node::new("Libset", &[("path", x), ("dir", d), ("libs", n.strip_prefix("lib").unwrap_or(n))])
                    })
                    .collect();
                let name = p.name().to_string();
                let l = p.sect_mut("Link");
                let m = l.at("MemoryAreas");
                m.set("debugInFlashNotRAM", bit(f.checked("dflash")));
                for a in &mut m.kids {
                    let n = a.get("name").to_string();
                    let (s, z) = (f.text(&format!("{n}.s")).to_string(), f.text(&format!("{n}.l")).to_string());
                    if (s.is_empty() || model::num(&s).is_some()) && (z.is_empty() || model::num(&z).is_some()) {
                        a.set("startValue", &s);
                        a.set("size", &z);
                    }
                }
                let own = !f.checked("mem") && !f.text("sct").is_empty();
                let s = l.at("LocateLinkFile");
                s.set("type", bit(own));
                s.set("path", &if own { f.text("sct").to_string() } else { format!("../../configuration/programdata/{name}/arm-gcc-link.ld") });
                if click && id == "sctedit" && own {
                    let x = p.disk(f.text("sct"));
                    self.open_file(&x, None);
                }
            }
            2 => {
                if !f.text("name").trim().is_empty() {
                    p.set_opt("Output", "Name", f.text("name").trim());
                }
                p.set_opt("Output", "Path", f.text("path"));
                p.set_opt("Output", "OutputFileType", bit(f.checked("lib")));
                p.set_opt("Output", "HEX", bit(f.checked("hex")));
                p.set_opt("Output", "BIN", bit(f.checked("bin")));
            }
            3 => {
                let mut v = vec![];
                for (x, t) in [("b", "Before"), ("a", "After")] {
                    for i in 1..=2 {
                        let (on, s) = (f.checked(&format!("{x}{i}c")), f.text(&format!("{x}{i}")).to_string());
                        if i == 1 || on || !s.is_empty() {
                            v.push(crate::xml::Node::new("UserRun", &[("name", &format!("Run#{i}")), ("type", t), ("checked", bit(on)), ("value", &s)]));
                        }
                    }
                }
                p.sect_mut("User").kids = v;
                p.set_opt("Debug", "CompileBeforeDebug", bit(f.checked("auto")));
            }
            4 => {
                for x in ["adapter", "debugMode", "clockDiv", "resetMode"] {
                    let v = f.sel_text(x).to_string();
                    p.set_opt("Debug", x, &v);
                }
                for x in ["runToMain", "ifSemihost", "ifCacheRom"] {
                    p.set_opt("Debug", x, bit(f.checked(x)));
                }
                let ip: Vec<&str> = (0..4).map(|i| f.text(["ip0", "ip1", "ip2", "ip3"][i])).collect();
                let ip = ip.join(".");
                p.set_opt("Debug", "ipAddress", &ip);
                p.set_opt("Debug", "portNumber", f.text("portNumber"));
            }
            _ => {
                p.set_opt("Debug", "autoDownload", bit(f.checked("autoDownload")));
                p.set_opt("Debug", "verify", bit(f.checked("verify")));
                if let Some((_, n)) = ERASE.iter().find(|x| f.checked(x.0)) {
                    p.set_opt("Debug", "downloadFuction", n);
                }
            }
        }
    }
    fn add_item(&mut self, s: &str, l: &str, v: &str) {
        let fam = family(self);
        let Some(p) = &mut self.proj else { return };
        let mut x = p.list(s, l);
        if !v.trim().is_empty() && !x.iter().any(|y| y == v.trim()) {
            x.push(v.trim().into());
            p.set_list(s, l, &x);
        }
        self.save_project();
        if let (Some(Page::Config(c)), Some(p)) = (self.pages.iter_mut().find(|p| matches!(p, Page::Config(_))), &self.proj) {
            c.load(p, &fam);
        }
    }
}
