//! Các hộp thoại: New Project, Select Toolchain Path, Manage Targets, Search, Find/Replace...
use crate::{
    build,
    config::{maker_id, ChipTree},
    editor::item_icon,
    lex::What,
    model::{self, Project},
    text::Find,
    ui::{self, hex, Row},
    xml::Node,
    App, Cfg, Page,
};
use egui::{pos2, vec2, Align2, Color32, Id, Key, Rect, Sense, Stroke, Ui};
use std::path::PathBuf;
use winkit::{assets, modal, skin, Ev, Form};

type Done = Box<dyn FnOnce(&mut App, String) + Send>;

pub enum Dlg {
    Wizard(Box<Wizard>),
    Prefs(Form, usize),
    Toolchain(Form),
    Targets(Form, Vec<Node>),
    Search(Form),
    /// Hộp một ô nhập: form, tiêu đề, việc làm khi bấm OK.
    Input(Form, String, Option<Done>),
    Pick(Pick),
    About,
}
pub struct Pick {
    title: &'static str,
    q: String,
    sel: usize,
    /// (loại, tên, chú thích, file, dòng)
    all: Vec<(What, String, String, PathBuf, usize)>,
}

pub struct Wizard {
    step: usize,
    f: Form,
    board: bool,
    pick: ChipTree,
    brd: Option<i64>,
    y: f32,
}
const W: f32 = 526.0;
const H: f32 = 418.0;

const SEARCH: &[Row] = &[
    ("label", "l1", 20, 40, 100, 14, "Containing text:"),
    ("edit", "what", 19, 59, 326, 20, ""),
    ("check", "case", 352, 60, 110, 18, "Case sensitive"),
    ("label", "l2", 23, 85, 320, 14, "(* = any string, ? = any character, \\ = escape for literals: * ? \\)"),
    ("check", "re", 352, 84, 130, 18, "Regular expression"),
    ("label", "l3", 20, 113, 120, 14, "File name patterns:"),
    ("edit", "pat", 19, 132, 326, 20, ""),
    ("button", "choose", 351, 131, 92, 22, "Choose..."),
    ("label", "l4", 20, 158, 400, 14, "Patterns are separated by a comma (* = any string, ? = any character)"),
    ("check", "derived", 19, 175, 190, 18, "Consider derived resources"),
    ("group", "scope", 18, 205, 451, 67, "Scope"),
    ("radio", "s1", 28, 222, 90, 18, "Workspace"),
    ("radio", "s2", 124, 222, 125, 18, "Selected resources"),
    ("radio", "s3", 253, 222, 130, 18, "Enclosing projects"),
    ("radio", "s4", 28, 246, 92, 18, "Working set:"),
    ("edit:ro", "ws", 122, 246, 241, 18, ""),
    ("button", "wsc", 368, 244, 92, 22, "Choose..."),
    ("bevel", "b", 10, 288, 469, 2, ""),
    ("button", "cust", 10, 312, 92, 22, "Customize..."),
    ("button", "rep", 189, 312, 92, 22, "Replace..."),
    ("button:def", "ok", 288, 312, 92, 22, "Search"),
    ("button", "cancel", 386, 312, 92, 22, "Cancel"),
];
const FIND: &[Row] = &[
    ("label", "l1", 10, 14, 60, 14, "Find:"),
    ("edit", "what", 87, 11, 137, 20, ""),
    ("label", "l2", 10, 39, 75, 14, "Replace with:"),
    ("edit", "with", 87, 36, 137, 20, ""),
    ("group", "g1", 10, 70, 104, 58, "Direction"),
    ("radio", "fwd", 18, 87, 80, 18, "Forward"),
    ("radio", "back", 18, 108, 80, 18, "Backward"),
    ("group:new", "g2", 120, 70, 104, 58, "Scope"),
    ("radio", "all", 128, 87, 80, 18, "All"),
    ("radio", "lines", 128, 108, 92, 18, "Selected lines"),
    ("group", "g3", 10, 138, 214, 84, "Options"),
    ("check", "case", 18, 155, 95, 18, "Case sensitive"),
    ("check", "wrap", 117, 155, 95, 18, "Wrap search"),
    ("check", "word", 18, 176, 95, 18, "Whole word"),
    ("check", "inc", 117, 176, 95, 18, "Incremental"),
    ("check", "re", 18, 197, 140, 18, "Regular expressions"),
    ("button:def", "find", 37, 238, 90, 21, "Find"),
    ("button", "repfind", 133, 238, 90, 21, "Replace/Find"),
    ("button", "rep", 37, 265, 90, 21, "Replace"),
    ("button", "repall", 133, 265, 90, 21, "Replace All"),
    ("label", "st", 10, 303, 120, 14, ""),
    ("button", "close", 133, 298, 90, 21, "Close"),
];
const PREFS: &[Row] = &[
    ("label", "l1", 196, 41, 300, 14, "General settings for C/C++ development:"),
    ("group", "g1", 196, 68, 565, 64, "Outline view"),
    ("check", "p1", 202, 86, 400, 18, "Follow unindexed header files when producing the outline view"),
    ("label", "l2", 203, 112, 500, 14, "Note:  Enabling this preference may have negative impact on performance."),
    ("group", "g2", 196, 147, 565, 63, "Refactoring C/C++ code"),
    ("check", "p2", 202, 165, 400, 18, "Save all modified resources automatically prior to refactoring"),
    ("check", "p3", 202, 186, 300, 18, "Rename in editor without dialog"),
    ("group", "g3", 196, 224, 565, 50, "C/C++ dialogs"),
    ("label", "l3", 203, 248, 440, 14, "Clear all 'do not show again' settings and show all hidden dialogs again"),
    ("button", "clear", 661, 243, 92, 22, "Clear"),
    ("group", "e1", 196, 41, 565, 128, "Text Editors"),
    ("label", "e2", 203, 65, 150, 14, "Displayed tab width:"),
    ("edit", "e_tab", 340, 62, 50, 20, ""),
    ("check", "e_soft", 202, 90, 300, 18, "Insert spaces for tabs"),
    ("check", "e_nums", 202, 112, 300, 18, "Show line numbers"),
    ("label", "e3", 203, 141, 150, 14, "Text font size (points):"),
    ("edit", "e_size", 340, 138, 50, 20, ""),
    ("button", "defaults", 571, 435, 92, 22, "Restore Defaults"),
    ("button", "apply", 669, 435, 92, 22, "Apply"),
    ("bevel", "b", 0, 461, 766, 2, ""),
    ("button:def", "ok", 565, 475, 92, 22, "OK"),
    ("button", "cancel", 663, 475, 92, 22, "Cancel"),
];

fn small(label: &str, title: &str, lx: i32, w: i32, value: &str, done: Done) -> Dlg {
    let ex = lx + 6;
    let rows: Vec<Row> = vec![
        ("edit", "v", ex, 9, w - ex - 11, 19, ""),
        ("button:def", "ok", w - 201, 42, 90, 21, "OK"),
        ("button", "cancel", w - 103, 42, 91, 21, "Cancel"),
        ("label", "l", 13, 12, lx - 13, 14, ""),
    ];
    let mut f = ui::form(title, w, 74, &rows);
    f.set("l", label);
    f.set("v", value);
    Dlg::Input(f, title.into(), Some(done))
}

impl Dlg {
    pub fn wizard(a: &App) -> Dlg {
        let mut f = ui::form(
            "wizard",
            W as i32,
            H as i32,
            &[
                ("label", "l1", 12, 82, 80, 14, "Project Name:"),
                ("edit", "name", 91, 80, 311, 19, ""),
                ("check", "def", 412, 80, 104, 18, "Use default path"),
                ("label", "l2", 12, 112, 80, 14, "Project Path:"),
                ("edit", "path", 91, 110, 311, 19, ""),
                ("button", "browse", 412, 108, 27, 22, "..."),
                ("button", "back", 134, 381, 92, 22, "< Back"),
                ("button:def", "next", 226, 381, 92, 22, "Next >"),
                ("button", "finish", 324, 381, 92, 22, "Finish"),
                ("button", "cancel", 422, 381, 92, 22, "Cancel"),
            ],
        );
        f.check("def", true);
        f.set("path", a.workspace().display().to_string());
        Dlg::Wizard(Box::new(Wizard { step: 0, f, board: false, pick: ChipTree::new(&a.ix, None), brd: None, y: 0.0 }))
    }
    pub fn prefs(a: &App) -> Dlg {
        let mut f = ui::form("prefs", 766, 511, PREFS);
        f.check("p3", true);
        // các mục này của Eclipse không có tác dụng gì trong bản Linux
        for x in ["p1", "p2", "p3", "clear"] {
            f.enable(x, false);
        }
        fill_prefs(&mut f, &a.cfg);
        Dlg::Prefs(f, 0)
    }
    pub fn toolchain(a: &App) -> Dlg {
        let mut f = ui::form(
            "toolchain",
            514,
            138,
            &[
                ("label", "l", 12, 15, 400, 14, "Toolchain Path: ( the directory where \"arm-none-eabi-gcc\"existed )"),
                ("edit:ro", "path", 12, 34, 437, 19, ""),
                ("button", "browse", 453, 32, 51, 23, "Browse"),
                ("label", "err", 12, 62, 300, 14, "Incorrect toolchain path!"),
                ("bevel", "b", 0, 92, 514, 2, ""),
                ("button:def", "ok", 412, 105, 91, 22, "OK"),
            ],
        );
        f.set("path", a.gcc().or(a.cfg.gcc.clone()).map_or(String::new(), |p| p.display().to_string()));
        f.s("err").color = Some(Color32::RED);
        Dlg::Toolchain(f)
    }
    pub fn targets(a: &App) -> Dlg {
        let mut f = ui::form(
            "targets",
            212,
            292,
            &[
                ("label", "l", 14, 18, 50, 14, "Targets:"),
                ("list", "list", 12, 43, 187, 167, ""),
                ("button", "set", 46, 215, 117, 21, "Set as Current Target"),
                ("button:def", "ok", 10, 260, 91, 21, "OK"),
                ("button", "cancel", 108, 260, 91, 21, "Cancel"),
            ],
        );
        let v: Vec<Node> = a.proj.as_ref().map_or(vec![], |p| p.root.all("Target").cloned().collect());
        f.s("list").items = v.iter().map(|t| t.get("name").into()).collect();
        f.s("list").sel = v.iter().position(|t| t.get("isCurrent") == "1");
        Dlg::Targets(f, v)
    }
    pub fn search(a: &App) -> Dlg {
        let mut f = ui::form("search", 489, 347, SEARCH);
        f.set("pat", "*");
        f.check("s1", true);
        for x in ["re", "derived", "s2", "s3", "s4", "wsc", "choose", "cust"] {
            f.enable(x, false);
        }
        if let Some(e) = a.ed_ref() {
            let s = e.text.selected();
            if !s.contains('\n') {
                f.set("what", s);
            }
        }
        Dlg::Search(f)
    }
    pub fn goto(a: &App) -> Dlg {
        let n = a.ed_ref().map_or(1, |e| e.text.lines.len());
        let cur = a.ed_ref().map_or(1, |e| e.text.cur.0 + 1);
        small(
            &format!("Enter line number (1..{n}):"),
            "Go to Line",
            178,
            378,
            &cur.to_string(),
            Box::new(|a, s| {
                if let (Ok(l), Some(e)) = (s.trim().parse::<usize>(), a.ed()) {
                    e.go_line(l.max(1) - 1);
                }
            }),
        )
    }
    pub fn input(label: &str, title: &str, value: &str, done: impl FnOnce(&mut App, String) + Send + 'static) -> Dlg {
        small(label, title, 168, 396, value, Box::new(done))
    }
    pub fn group(a: &App) -> Dlg {
        let g = a.sel_group();
        let to = if g.is_empty() { a.proj.as_ref().map_or("", |p| p.name()).to_string() } else { g.clone() };
        small(
            "GroupName:",
            &format!("Add Group to {to}"),
            81,
            300,
            "",
            Box::new(move |a, s| {
                let s = s.trim().replace(['/', '\\'], "_");
                if let Some(p) = &mut a.proj {
                    p.add_group(&if g.is_empty() { s } else { format!("{g}/{s}") });
                }
                a.tree_open.insert(g);
                a.save_project();
            }),
        )
    }
    pub fn rename(a: &App) -> Option<Dlg> {
        let s = a.tree_sel.last()?.clone();
        if s.is_empty() {
            return None;
        }
        let old = s.rsplit('/').next()?.to_string();
        let mut f = ui::form(
            "rename",
            478,
            130,
            &[
                ("label", "l", 10, 12, 60, 14, "New name:"),
                ("edit", "v", 71, 9, 397, 19, ""),
                ("button", "prev", 180, 96, 92, 21, "Preview >"),
                ("button:def", "ok", 277, 96, 92, 21, "OK"),
                ("button", "cancel", 376, 96, 92, 21, "Cancel"),
            ],
        );
        f.set("v", old.clone());
        f.enable("prev", false);
        let done: Done = Box::new(move |a, n| {
            if n == old {
                return;
            }
            let Some(p) = &mut a.proj else { return };
            let from = model::normal(&p.real(&s));
            if let Err(e) = p.rename(&s, &n) {
                return a.error("Rename Resource", format!("{e:#}"));
            }
            let to = from.with_file_name(&n);
            for x in a.files() {
                if x.path == from {
                    x.path = to.clone();
                    x.title = n.clone();
                }
            }
            a.cfg.bps.iter_mut().filter(|b| b.file == from).for_each(|b| b.file = to.clone());
            a.moved(&from, &to);
            a.tree_sel.clear();
            a.save_project();
            a.reload_syms();
        });
        Some(Dlg::Input(f, "Rename Resource".into(), Some(done)))
    }
    pub fn outline(a: &App) -> Dlg {
        let all = a.ed_ref().map_or(vec![], |e| e.outline.iter().map(|i| (i.kind, i.name.clone(), i.sig.clone(), e.path.clone(), i.line)).collect());
        Dlg::Pick(Pick { title: "Quick Outline", q: String::new(), sel: 0, all })
    }
    pub fn elements(a: &App) -> Dlg {
        let mut all: Vec<_> = a.syms.items.values().flatten().filter(|(i, _)| i.kind != What::Include).map(|(i, f)| (i.kind, i.name.clone(), f.file_name().unwrap_or_default().to_string_lossy().to_string(), f.clone(), i.line)).collect();
        all.sort_by_key(|x| x.1.to_lowercase());
        Dlg::Pick(Pick { title: "Open Element", q: String::new(), sel: 0, all })
    }
}

/// Hộp Find/Replace mở song song với editor.
pub struct FindBox {
    f: Form,
}
impl FindBox {
    /// s: chữ đang chọn trong editor; rỗng thì lấy lại chữ của lần tìm trước.
    pub fn new(s: &str, (q, with): &(Find, String)) -> Self {
        let mut f = ui::form("find", 235, 328, FIND);
        for (x, on) in [("fwd", !q.back), ("back", q.back), ("all", true), ("wrap", q.wrap), ("case", q.case), ("word", q.whole)] {
            f.check(x, on);
        }
        f.set("with", with.as_str());
        f.ctl("g2").group = true;
        f.enable("re", false);
        f.set("what", if s.is_empty() { &q.what } else { s });
        FindBox { f }
    }
}

fn ball(ui: &mut Ui, c: egui::Pos2, t: &str, on: bool) -> bool {
    let q = ui.interact(Rect::from_center_size(c, vec2(108.0, 108.0)), Id::unique(("ball", t)), Sense::click());
    let p = ui.painter();
    let mix = |a: u8, b: u8, k: f32| (a as f32 + (b as f32 - a as f32) * k) as u8;
    for i in 0..54 {
        let k = i as f32 / 53.0;
        let col = if on { Color32::from_rgb(0, mix(0x46, 0x90, k), 0) } else { Color32::from_gray(mix(0x78, 0xac, k)) };
        p.circle_filled(c, 53.5 - i as f32, col);
    }
    for i in 0..34 {
        p.circle_filled(c + vec2(-12.0, -11.0) + vec2(-0.25, -0.35) * i as f32, 34.0 - i as f32, Color32::from_white_alpha(5));
    }
    skin::text(p, c, Align2::CENTER_CENTER, t, skin::bold(17.0), Color32::WHITE);
    q.clicked()
}

impl App {
    pub fn dialogs(&mut self, ctx: &egui::Context) {
        self.find_box(ctx);
        let Some(mut d) = self.dlg.take() else { return };
        let keep = match &mut d {
            Dlg::Wizard(w) => self.wizard(ctx, w),
            Dlg::Prefs(f, sel) => self.prefs(ctx, f, sel),
            Dlg::Toolchain(f) => self.toolchain(ctx, f),
            Dlg::Targets(f, v) => self.targets(ctx, f, v),
            Dlg::Search(f) => self.search_dlg(ctx, f),
            Dlg::Input(f, title, done) => {
                let ok = !f.text("v").trim().is_empty();
                f.enable("ok", ok);
                let size = f.size();
                let (ev, close) = modal(ctx, "input", title, size, |ui| {
                    focus_first(ui, f, "v");
                    f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), size), true)
                });
                let hit = |s: &str| ev.contains(&Ev::Click(s.into()));
                if ok && (hit("ok") || ev.contains(&Ev::Enter("v".into()))) {
                    let v = f.text("v").trim().to_string();
                    if let Some(g) = done.take() {
                        g(self, v);
                    }
                    false
                } else {
                    !(close || hit("cancel"))
                }
            }
            Dlg::Pick(p) => self.pick(ctx, p),
            Dlg::About => {
                let (ok, close) = modal(ctx, "about", "About CoIDE", vec2(430.0, 210.0), |ui| {
                    let p = ui.painter().clone();
                    p.rect_filled(Rect::from_min_size(pos2(0.0, 0.0), vec2(430.0, 164.0)), 0.0, Color32::WHITE);
                    ui::icon(ui, Rect::from_min_size(pos2(20.0, 20.0), vec2(16.0, 16.0)), "coocox.common.ui/coocox", true);
                    let mut y = 20.0;
                    for (t, f) in [
                        ("CooCox CoIDE", skin::bold(15.0)),
                        ("Version: 1.7.8 (bản Linux viết lại bằng Rust)", skin::ide_font()),
                        (concat!("Phiên bản mã nguồn: ", env!("CARGO_PKG_VERSION")), skin::ide_font()),
                        ("", skin::ide_font()),
                        ("Chương trình học tập, mô phỏng giao diện CoIDE 1.7.8 cho Windows.", skin::ide_font()),
                        ("Không phải sản phẩm của CooCox.", skin::ide_font()),
                    ] {
                        skin::text(&p, pos2(52.0, y), Align2::LEFT_TOP, t, f, Color32::BLACK);
                        y += 20.0;
                    }
                    button(ui, "about-ok", Rect::from_min_size(pos2(328.0, 176.0), vec2(92.0, 22.0)), "OK", true)
                });
                !(ok || close)
            }
        };
        if keep {
            self.dlg = Some(d);
        }
    }

    // ------------------------------------------------------------ New Project
    fn wizard(&mut self, ctx: &egui::Context, w: &mut Wizard) -> bool {
        let ix = self.ix.clone();
        let name = w.f.text("name").trim().to_string();
        let def = w.f.checked("def");
        if def {
            w.f.set("path", self.workspace().join(&name).display().to_string());
        }
        let path = PathBuf::from(w.f.text("path"));
        let bad = name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|', ' ']);
        let dup = !name.is_empty() && path.join(format!("{name}.coproj")).exists();
        let ok0 = !name.is_empty() && !bad && !dup && path.is_absolute();
        w.f.enable("path", !def);
        w.f.enable("browse", !def);
        w.f.enable("back", w.step > 0);
        w.f.enable("next", w.step == 0 && ok0 || w.step == 1);
        let picked = if w.board { w.brd.is_some() } else { w.pick.sel.is_some() };
        w.f.enable("finish", w.step == 2 && picked);
        for x in ["l1", "name", "def", "l2", "path", "browse"] {
            w.f.show_ctl(x, w.step == 0);
        }
        let err = if w.step > 0 || name.is_empty() {
            None
        } else if bad {
            Some("Project name contains invalid characters")
        } else if dup {
            Some("The project already exists")
        } else {
            None
        };
        let (title, sub) = match (w.step, w.board) {
            (0, _) => ("Project", "Set project name and path"),
            (1, false) => ("Model", "Create a new project based on your target chip"),
            (1, true) => ("Model", "Create a new project based on your target board"),
            (_, false) => ("Chip", "Select the chip for your target project"),
            _ => ("Board", "Select the board for your target project"),
        };
        let mut dbl = false;
        let (ev, close) = modal(ctx, "wizard", "New Project", vec2(W, H), |ui| {
            let p = ui.painter().clone();
            p.rect_filled(Rect::from_min_size(pos2(0.0, 0.0), vec2(W, 66.0)), 0.0, Color32::WHITE);
            if let Some(t) = assets::icon(ui.ctx(), "coide/eclipse.ui.ide/full/wizban/newprj_wiz") {
                p.image(t.id(), Rect::from_min_size(pos2(W - 75.0, 0.0), vec2(75.0, 66.0)), Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            }
            p.hline(0.0..=W, 66.5, Stroke::new(1.0, hex(0xa0a0a0)));
            p.hline(0.0..=W, 368.5, Stroke::new(1.0, hex(0xa0a0a0)));
            skin::text(&p, pos2(6.0, 13.0), Align2::LEFT_CENTER, title, skin::bold(13.0), Color32::BLACK);
            match err {
                Some(e) => skin::text(&p, pos2(14.0, 33.0), Align2::LEFT_CENTER, e, skin::ide_font(), Color32::RED),
                None => skin::text(&p, pos2(14.0, 33.0), Align2::LEFT_CENTER, sub, skin::ide_font(), Color32::BLACK),
            };
            let b = Rect::from_min_max(pos2(6.0, 74.0), pos2(W - 7.0, 315.0));
            p.rect_filled(b, 0.0, Color32::WHITE);
            skin::border(&p, b, hex(0x808080));
            w.f.bg = Color32::TRANSPARENT;
            if w.step == 0 {
                focus_first(ui, &w.f, "name");
            }
            let ev = w.f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), vec2(W, H)), true);
            if w.step == 1 {
                if ball(ui, pos2(147.0, 195.0), "Chip", !w.board) {
                    w.board = false;
                }
                if ball(ui, pos2(362.0, 195.0), "Board", w.board) {
                    w.board = true;
                }
            }
            if w.step == 2 && !w.board {
                dbl = w.pick.show(ui, &ix, Rect::from_min_max(pos2(12.0, 80.0), pos2(507.0, 310.0)), 200.0, 0.0, true);
            }
            if w.step == 2 && w.board {
                boards(ui, w, &ix, Rect::from_min_max(pos2(12.0, 80.0), pos2(507.0, 310.0)));
            }
            ev
        });
        let hit = |s: &str| ev.contains(&Ev::Click(s.into()));
        if hit("browse") {
            if let Some(d) = winkit::FileDialog::new().set_title("Select Project Path").pick_folder() {
                w.f.set("path", d.display().to_string());
            }
        }
        if hit("back") {
            w.step -= 1;
        }
        if hit("next") || w.step == 0 && ok0 && ev.contains(&Ev::Enter("name".into())) {
            w.step += 1;
        }
        if hit("finish") || dbl {
            let b = if w.board { ix.boards.iter().find(|b| Some(b.id) == w.brd) } else { None };
            let chip = b.map(|b| b.mcu).or(w.pick.sel);
            let brd = b.map(|b| b.id);
            if let Some(m) = chip.filter(|c| ix.mcu(*c).is_some()) {
                let v = self.dirty();
                self.ask_save(v, move |a| {
                    let (Some(m), b) = (ix.mcu(m), ix.boards.iter().find(|b| Some(b.id) == brd)) else { return };
                    match Project::create(&path, &name, m, maker_id(m), b) {
                        Ok(p) => {
                            a.set_project(p);
                            a.repo.tab = 2;
                            a.open_file(&path.join("main.c"), None);
                            a.cmd("repo");
                        }
                        Err(e) => a.error("New Project", format!("{e:#}")),
                    }
                });
            }
            return false;
        }
        !(close || hit("cancel"))
    }

    fn toolchain(&mut self, ctx: &egui::Context, f: &mut Form) -> bool {
        let d = PathBuf::from(f.text("path"));
        let ok = build::is_gcc_home(&d);
        f.enable("ok", ok);
        f.show_ctl("err", !ok && !f.text("path").is_empty());
        let (ev, close) = modal(ctx, "toolchain", "Select Toolchain Path", vec2(514.0, 138.0), |ui| {
            ui.painter().rect_filled(Rect::from_min_size(pos2(0.0, 8.0), vec2(514.0, 85.0)), 0.0, Color32::WHITE);
            f.bg = Color32::TRANSPARENT;
            f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), vec2(514.0, 138.0)), true)
        });
        if ev.contains(&Ev::Click("browse".into())) {
            if let Some(d) = winkit::FileDialog::new().set_title("Toolchain Path").set_directory(if d.is_dir() { d.clone() } else { "/usr/bin".into() }).pick_folder() {
                // chọn thư mục gốc của bộ gcc cũng được
                f.set("path", if build::is_gcc_home(&d.join("bin")) { d.join("bin") } else { d }.display().to_string());
            }
        }
        if ok && ev.contains(&Ev::Click("ok".into())) {
            self.cfg.gcc = Some(d);
            self.store();
            return false;
        }
        !close
    }

    fn targets(&mut self, ctx: &egui::Context, f: &mut Form, v: &mut Vec<Node>) -> bool {
        let sel = f.s("list").sel.filter(|i| *i < v.len());
        f.s("list").items = v.iter().map(|t| format!("{}{}", t.get("name"), if t.get("isCurrent") == "1" && v.len() > 1 { "  (current)" } else { "" })).collect();
        f.enable("set", sel.is_some());
        let mut tool = None;
        f.bg = Color32::TRANSPARENT; // thanh nút phía trên vẽ trước form
        let (ev, close) = modal(ctx, "targets", "Manage Targets", vec2(212.0, 292.0), |ui| {
            for (i, (n, tip)) in [("add", "Add Target"), ("del", "Delete Target"), ("up", "Move Up"), ("down", "Move Down")].iter().enumerate() {
                if ui::tool(ui, Rect::from_center_size(pos2(81.0 + 34.4 * i as f32, 24.0), vec2(24.0, 24.0)), &format!("coocox.builder.ui/manage/{n}"), ["+", "-", "^", "v"][i], tip, i == 0 || sel.is_some(), false) {
                    tool = Some(i);
                }
            }
            f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), vec2(212.0, 292.0)), true)
        });
        match (tool, sel) {
            (Some(0), _) => {
                let mut t = v[sel.unwrap_or(0)].clone();
                let base = v[0].get("name").to_string();
                let n = (1..).map(|i| format!("{base}_{i}")).find(|n| !v.iter().any(|t| t.get("name") == n)).unwrap();
                t.set("name", &n);
                t.set("isCurrent", "0");
                v.push(t);
                f.s("list").sel = Some(v.len() - 1);
            }
            (Some(1), Some(i)) if v.len() > 1 => {
                let t = v.remove(i);
                if t.get("isCurrent") == "1" {
                    v[0].set("isCurrent", "1");
                }
                f.s("list").sel = None;
            }
            (Some(2), Some(i)) if i > 0 => {
                v.swap(i, i - 1);
                f.s("list").sel = Some(i - 1);
            }
            (Some(3), Some(i)) if i + 1 < v.len() => {
                v.swap(i, i + 1);
                f.s("list").sel = Some(i + 1);
            }
            _ => {}
        }
        let hit = |s: &str| ev.contains(&Ev::Click(s.into()));
        if let (true, Some(i)) = (hit("set"), sel) {
            v.iter_mut().enumerate().for_each(|(k, t)| t.set("isCurrent", if k == i { "1" } else { "0" }));
        }
        if hit("ok") {
            if let Some(p) = &mut self.proj {
                p.root.kids.retain(|n| n.tag != "Target");
                p.root.kids.splice(0..0, std::mem::take(v));
            }
            self.target_changed();
            return false;
        }
        !(close || hit("cancel"))
    }
    pub fn target_changed(&mut self) {
        self.save_project();
        let fam = crate::config::family(self);
        self.repo.chip = self.proj.as_ref().map(|p| p.device().0);
        if let (Some(Page::Config(c)), Some(p)) = (self.pages.iter_mut().find(|p| matches!(p, Page::Config(_))), &self.proj) {
            c.load(p, &fam);
        }
    }

    fn search_dlg(&mut self, ctx: &egui::Context, f: &mut Form) -> bool {
        let ok = !f.text("what").is_empty() && self.proj.is_some();
        f.enable("ok", ok);
        f.enable("rep", false);
        f.bg = Color32::TRANSPARENT; // tab phía trên vẽ trước form
        let (ev, close) = modal(ctx, "search", "Search", vec2(489.0, 347.0), |ui| {
            let p = ui.painter().clone();
            skin::Skin::Win10.tab(&p, Rect::from_min_size(pos2(10.0, 10.0), vec2(92.0, 22.0)), true, false);
            skin::text(&p, pos2(35.0, 21.0), Align2::LEFT_CENTER, "File Search", skin::ide_font(), Color32::BLACK);
            ui::icon(ui, Rect::from_min_size(pos2(16.0, 13.0), vec2(16.0, 16.0)), "eclipse.search/full/obj16/tsearch_dpdn_obj", true);
            p.hline(102.0..=479.0, 31.5, Stroke::new(1.0, hex(0xd9d9d9)));
            focus_first(ui, f, "what");
            f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), vec2(489.0, 347.0)), true)
        });
        let hit = |s: &str| ev.contains(&Ev::Click(s.into()));
        if ok && (hit("ok") || ev.iter().any(|e| matches!(e, Ev::Enter(_)))) {
            let (w, p, c) = (f.text("what").to_string(), f.text("pat").to_string(), f.checked("case"));
            self.search(&w, &p, c, "workspace");
            return false;
        }
        !(close || hit("cancel"))
    }

    fn pick(&mut self, ctx: &egui::Context, p: &mut Pick) -> bool {
        let q = p.q.to_lowercase();
        let hits: Vec<usize> = (0..p.all.len()).filter(|i| q.is_empty() || if q.contains('*') || q.contains('?') { crate::views::glob(&format!("{q}*"), &p.all[*i].1) } else { p.all[*i].1.to_lowercase().starts_with(&q) }).take(500).collect();
        p.sel = p.sel.min(hits.len().saturating_sub(1));
        let size = vec2(460.0, 380.0);
        let mut go = false;
        let (_, close) = modal(ctx, "pick", p.title, size, |ui| {
            skin::text(ui.painter(), pos2(10.0, 14.0), Align2::LEFT_CENTER, "Choose an element (? = any character, * = any string):", skin::ide_font(), Color32::BLACK);
            let id = Id::unique("pick-q");
            let r = Rect::from_min_size(pos2(10.0, 26.0), vec2(440.0, 20.0));
            ui.painter().rect_filled(r, 0.0, Color32::WHITE);
            let t = ui.put(r, egui::TextEdit::singleline(&mut p.q).id(id).font(skin::ide_font()).margin(vec2(4.0, 2.0)));
            if t.changed() {
                p.sel = 0;
            }
            t.request_focus();
            let (up, dn, en) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter)));
            if up {
                p.sel = p.sel.saturating_sub(1);
            }
            if dn {
                p.sel = (p.sel + 1).min(hits.len().saturating_sub(1));
            }
            go |= en;
            let l = Rect::from_min_max(pos2(10.0, 52.0), pos2(450.0, 340.0));
            ui.painter().rect(l, 0.0, Color32::WHITE, Stroke::new(1.0, hex(0xa0a0a0)), egui::StrokeKind::Inside);
            let n = (l.height() / 16.0) as usize;
            let top = p.sel.saturating_sub(n - 1);
            for (k, &i) in hits.iter().enumerate().skip(top).take(n) {
                let row = Rect::from_min_size(pos2(l.left() + 1.0, l.top() + 1.0 + 16.0 * (k - top) as f32), vec2(l.width() - 2.0, 16.0));
                if k == p.sel {
                    ui.painter().rect_filled(row, 0.0, hex(0xcce8ff));
                }
                let (kind, name, note, ..) = &p.all[i];
                ui::icon(ui, Rect::from_min_size(row.min + vec2(3.0, 0.0), vec2(16.0, 16.0)), item_icon(*kind), true);
                let g = skin::text(ui.painter(), pos2(row.left() + 23.0, row.center().y), Align2::LEFT_CENTER, name, skin::ide_font(), Color32::BLACK);
                skin::text(ui.painter(), pos2(g.right() + 6.0, row.center().y), Align2::LEFT_CENTER, note, skin::ide_font(), skin::GRAY);
                let q = ui.interact(row, Id::unique(("pick", k)), Sense::click());
                if q.clicked() {
                    p.sel = k;
                }
                go |= q.double_clicked();
            }
            go |= button(ui, "pick-ok", Rect::from_min_size(pos2(260.0, 350.0), vec2(92.0, 22.0)), "OK", !hits.is_empty());
        });
        if let (true, Some(&i)) = (go, hits.get(p.sel)) {
            let (_, _, _, f, l) = p.all[i].clone();
            self.open_file(&f, Some(l));
            return false;
        }
        !close
    }

    // ------------------------------------------------------------ Find/Replace
    fn find_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.find.take() else { return };
        let f = &mut b.f;
        let on = !f.text("what").is_empty() && self.ed_ref().is_some();
        for x in ["find", "repall"] {
            f.enable(x, on);
        }
        let q = Find { what: f.text("what").into(), back: f.checked("back"), case: f.checked("case"), whole: f.checked("word"), wrap: f.checked("wrap") };
        let at_hit = on && self.ed_ref().is_some_and(|e| if q.case { e.text.selected() == q.what } else { e.text.selected().to_lowercase() == q.what.to_lowercase() });
        f.enable("rep", at_hit);
        f.enable("repfind", at_hit);
        let (ev, close) = modal(ctx, "find", "Find/Replace", vec2(235.0, 328.0), |ui| {
            focus_first(ui, f, "what");
            f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), vec2(235.0, 328.0)), true)
        });
        let hit = |s: &str| ev.contains(&Ev::Click(s.into()));
        let with = f.text("with").to_string();
        self.found = (q.clone(), with.clone());
        let mut st = None;
        if let Some(e) = self.ed().filter(|_| on) {
            if at_hit && (hit("rep") || hit("repfind")) {
                let a = e.text.range().0;
                e.text.insert(&with);
                let b = e.text.cur;
                e.go(a, b);
                if hit("repfind") && q.back {
                    e.go(a, a);
                }
            }
            if hit("find") || hit("repfind") || ev.contains(&Ev::Enter("what".into())) || f.checked("inc") && ev.contains(&Ev::Change("what".into())) {
                st = Some(if e.find_next(&q) { String::new() } else { "String Not Found".into() });
            }
            if hit("repall") {
                let mut n = 0;
                e.text.grouped(|t| {
                    let lines = if f.checked("lines") { (t.range().0 .0, t.range().1 .0) } else { (0, t.lines.len() - 1) };
                    for l in (lines.0..=lines.1.min(t.lines.len() - 1)).rev() {
                        for (a, b) in q.hits(&t.lines[l]).into_iter().rev() {
                            t.replace((l, a), (l, b), &with);
                            n += 1;
                        }
                    }
                });
                st = Some(if n == 0 { "String Not Found".into() } else { format!("{n} match{} replaced", if n == 1 { "" } else { "es" }) });
            }
        }
        if let Some(s) = st {
            f.set("st", s);
        }
        if !(close || hit("close")) {
            self.find = Some(b);
        }
    }
}

/// Nút đơn lẻ kiểu Windows 10.
pub fn button(ui: &mut Ui, key: &str, r: Rect, t: &str, on: bool) -> bool {
    let q = ui.interact(r, Id::unique(("btn", key)), if on { Sense::click() } else { Sense::hover() });
    skin::Skin::Win10.button(ui.painter(), r, skin::Look { hover: on && q.hovered(), down: on && q.is_pointer_button_down_on(), disabled: !on, ..Default::default() });
    skin::text(ui.painter(), r.center(), Align2::CENTER_CENTER, t, skin::ide_font(), if on { skin::TEXT } else { skin::GRAY });
    q.clicked() && on
}
/// Lúc hộp vừa mở thì đặt con trỏ vào ô đầu tiên và bôi đen chữ có sẵn.
fn focus_first(ui: &Ui, f: &Form, id: &str) {
    let wid = f.wid(id);
    // lấy trước khi khóa bộ nhớ của egui
    let (k, now) = (Id::unique(("opened", ui.ctx().viewport_id())), ui.ctx().cumulative_frame_nr());
    let first = ui.ctx().memory_mut(|m| {
        let n = m.data.get_temp::<u64>(k);
        m.data.insert_temp(k, now);
        n.is_none_or(|n| n + 1 < now)
    });
    if first {
        ui.memory_mut(|m| m.request_focus(wid));
        let mut s = egui::text_edit::TextEditState::default();
        s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(f.text(id).chars().count()))));
        s.store(ui.ctx(), wid);
    }
}

/// Đổ cấu hình vào trang General của Preferences.
fn fill_prefs(f: &mut Form, c: &Cfg) {
    f.set("e_tab", c.tab_width.to_string());
    f.check("e_soft", c.spaces_for_tabs);
    f.check("e_nums", c.line_numbers);
    f.set("e_size", c.font_size.to_string());
}
/// Đọc trang General. Lỗi nếu số nằm ngoài khoảng cho phép.
fn read_prefs(f: &Form, c: &mut Cfg) -> Result<(), String> {
    let num = |id: &str, name: &str, lo: usize, hi: usize| f.text(id).trim().parse::<usize>().ok().filter(|n| (lo..=hi).contains(n)).ok_or(format!("{name} must be a number from {lo} to {hi}."));
    let (tab, size) = (num("e_tab", "Displayed tab width", 1, 16)?, num("e_size", "Text font size", 6, 72)?);
    (c.tab_width, c.font_size, c.spaces_for_tabs, c.line_numbers) = (tab, size, f.checked("e_soft"), f.checked("e_nums"));
    Ok(())
}

impl App {
    fn prefs(&mut self, ctx: &egui::Context, f: &mut Form, sel: &mut usize) -> bool {
        const PAGES: [&str; 5] = ["C/C++", "General", "Help", "Run/Debug", "Team"];
        for (_, id, ..) in PREFS {
            match id.chars().next() {
                _ if *id == "clear" => f.show_ctl(id, *sel == 0),
                Some('l' | 'g' | 'p') => f.show_ctl(id, *sel == 0),
                Some('e') => f.show_ctl(id, *sel == 1),
                _ => {}
            }
        }
        let (ev, close) = modal(ctx, "prefs", "Preferences", vec2(766.0, 511.0), |ui| {
            // form tô nền cả hộp nên phải vẽ trước cây bên trái
            let ev = f.show(ui, Rect::from_min_size(pos2(0.0, 0.0), vec2(766.0, 511.0)), true);
            ui.painter().rect_filled(Rect::from_min_size(pos2(0.0, 0.0), vec2(183.0, 461.0)), 0.0, Color32::WHITE);
            ui.painter().vline(183.5, 0.0..=461.0, Stroke::new(1.0, hex(0xc8c8c8)));
            skin::text(ui.painter(), pos2(196.0, 17.0), Align2::LEFT_CENTER, PAGES[*sel], skin::bold(13.0), Color32::BLACK);
            for (i, p) in PAGES.iter().enumerate() {
                let r = Rect::from_min_size(pos2(8.0, 30.0 + 16.0 * i as f32), vec2(170.0, 16.0));
                if ui::tree_row(ui, ("pref", i), r, 0, None, "", p, *sel == i, skin::ide_font()).1.clicked() {
                    *sel = i;
                }
            }
            if *sel > 1 {
                skin::text(ui.painter(), pos2(196.0, 47.0), Align2::LEFT_CENTER, "Expand the tree to edit preferences for a specific feature.", skin::ide_font(), Color32::BLACK);
            }
            ev
        });
        let hit = |s: &str| ev.contains(&Ev::Click(s.into()));
        if hit("defaults") {
            fill_prefs(f, &Cfg::default());
        }
        if hit("ok") || hit("apply") {
            if let Err(e) = read_prefs(f, &mut self.cfg) {
                self.error("Preferences", e);
                *sel = 1;
                return true;
            }
            self.store();
        }
        !(close || hit("ok") || hit("cancel"))
    }
}

fn boards(ui: &mut Ui, w: &mut Wizard, ix: &model::Index, r: Rect) {
    let l = Rect::from_min_size(r.min, vec2(200.0, r.height()));
    let d = Rect::from_min_max(pos2(l.right() + 6.0, r.top()), r.max);
    for b in [l, d] {
        skin::border(ui.painter(), b, hex(0xa0a0a0));
    }
    let v = l.shrink(1.0);
    let total = ix.boards.len() as f32 * 18.0 + 4.0;
    if ui.rect_contains_pointer(v) {
        w.y -= ui.input(|i| i.smooth_scroll_delta().y);
    }
    w.y = w.y.clamp(0.0, (total - v.height()).max(0.0)).round();
    let clip = ui.clip_rect();
    ui.set_clip_rect(clip.intersect(v));
    for (i, b) in ix.boards.iter().enumerate() {
        let row = Rect::from_min_size(pos2(v.left(), v.top() + 1.0 + i as f32 * 18.0 - w.y), vec2(v.width(), 18.0));
        if row.bottom() < v.top() || row.top() > v.bottom() {
            continue;
        }
        if ui::tree_row(ui, ("board", b.id), row, 0, None, "coocox.userspace/board", &b.name, w.brd == Some(b.id), skin::ide_font()).1.clicked() {
            w.brd = Some(b.id);
        }
    }
    ui.set_clip_rect(clip);
    winkit::scroll::bar(ui, "boards", Rect::from_min_max(pos2(v.right() - 17.0, v.top()), v.max), true, total, v.height(), 18.0, &mut w.y);
    if let Some(b) = ix.boards.iter().find(|b| Some(b.id) == w.brd) {
        let chip = ix.mcu(b.mcu).map_or("", |m| &m.name);
        let g = ui.painter().layout(format!("{}\n\nManufacturer:  {}\nDevice:  {chip}\n\n{}", b.name, b.manufacturer, model::plain_html(&b.description)), skin::ide_font(), Color32::BLACK, d.width() - 20.0);
        ui.painter().with_clip_rect(d.shrink(1.0)).galley(d.min + vec2(10.0, 10.0), g, Color32::BLACK);
    }
}

