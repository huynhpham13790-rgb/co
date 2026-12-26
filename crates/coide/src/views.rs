//! Các khung nhìn khi soạn thảo: trang chào, Repository, cây project, Components, Help, Outline, Console, Search.
use crate::{
    build::{self, Kind},
    editor::{self, EdEv, Env},
    lex::What,
    model::{self, Entry},
    ui::{self, hex},
    App, Page, Slot, View,
};
use egui::{pos2, vec2, Align2, Color32, FontId, Id, Key, Pos2, Rect, Sense, Stroke, Ui};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};
use winkit::{
    assets,
    scroll::{self, BAR},
    skin, MenuItem, MsgBox, MsgIcon,
};

/// Thứ tự hãng trong cơ sở dữ liệu của CoIDE; vị trí + 1 là mã hãng ghi trong .coproj.
pub const MAKERS: [&str; 12] = ["ARM", "Atmel", "Energy Micro", "Freescale", "Holtek", "TI", "NXP", "Nuvoton", "ST", "Toshiba", "Spansion", "Active-Semi"];
const DRIVER_KINDS: [(&str, &str, &str); 10] = [
    ("Arduino", "arduino", "default"),
    ("CODECs", "codecs", "CODECs_01"),
    ("Controller", "controller", "Controller_01"),
    ("Displays-LCD", "lcd", "Dlsplays_LCD_01"),
    ("Displays-LED", "led", "Dlsplays_LED_01"),
    ("Memory", "memory", "Memory_01"),
    ("Optoelectronics", "optoelectronics", "Optoelectronics_01"),
    ("RF", "rf", "RF_01"),
    ("Sensor", "sensor", "Sensor_01"),
    ("Shield", "shield", "default"),
];
const ORANGE: Color32 = Color32::from_rgb(0xf0, 0x5a, 0x28);

#[derive(Default)]
pub struct Repo {
    /// 0 Manufacturers, 1 Chips, 2 Peripherals, 3 Drivers, 4 Others
    pub tab: usize,
    pub maker: Option<String>,
    pub chip: Option<i64>,
    pub sel: Option<i64>,
    closed: HashSet<String>,
    y: [f32; 5],
    x: f32,
    cat: Option<usize>,
    query: String,
    typed: String,
}

#[derive(Default)]
pub struct Console {
    pub title: String,
    pub lines: Vec<(String, Kind)>,
    y: f32,
    x: f32,
    a: (usize, usize),
    b: (usize, usize),
    pub lock: bool,
    stick: bool,
    width: (usize, f32),
}
impl Console {
    pub fn reset(&mut self, title: &str) {
        *self = Console { title: title.into(), stick: true, lock: self.lock, ..Default::default() };
    }
    pub fn add(&mut self, s: &str, k: Kind) {
        for l in s.split('\n') {
            self.lines.push((l.trim_end_matches('\r').replace('\t', "        "), k));
        }
        if self.lines.len() > 20_000 {
            self.lines.drain(..5_000);
            (self.a, self.b, self.width) = Default::default();
        }
        self.stick |= !self.lock;
    }
    /// Nối chữ vào cuối dòng đang có (semihosting in từng ký tự).
    pub fn push(&mut self, s: &str) {
        for (i, p) in s.split('\n').enumerate() {
            if i > 0 || self.lines.is_empty() {
                self.lines.push((String::new(), Kind::Norm));
            }
            self.lines.last_mut().unwrap().0 += p.trim_end_matches('\r');
        }
        self.stick |= !self.lock;
    }
    fn range(&self) -> ((usize, usize), (usize, usize)) {
        (self.a.min(self.b), self.a.max(self.b))
    }
    pub fn has_sel(&self) -> bool {
        self.a != self.b
    }
    pub fn selected(&self) -> String {
        let (a, b) = self.range();
        let mut v = vec![];
        for l in a.0..=b.0.min(self.lines.len().saturating_sub(1)) {
            let Some((t, _)) = self.lines.get(l) else { break };
            let c: Vec<char> = t.chars().collect();
            let s = if l == a.0 { a.1.min(c.len()) } else { 0 };
            let e = if l == b.0 { b.1.min(c.len()) } else { c.len() };
            v.push(c[s..e.max(s)].iter().collect::<String>());
        }
        v.join("\n")
    }
    /// Vẽ và xử lý chọn chữ. Trả về dòng có liên kết vừa được bấm.
    pub fn show(&mut self, ui: &mut Ui, key: &'static str, r: Rect, live: bool) -> Option<usize> {
        const H: f32 = 12.0;
        let font = skin::ide_font();
        let v = Rect::from_min_max(r.min, r.max - vec2(BAR, BAR));
        let id = Id::unique(key);
        let q = ui.interact(v, id, if live { Sense::click_and_drag() } else { Sense::hover() });
        let p = ui.painter().with_clip_rect(v.intersect(ui.clip_rect()));
        for (l, _) in &self.lines[self.width.0.min(self.lines.len())..] {
            self.width.1 = self.width.1.max(p.layout_no_wrap(l.clone(), font.clone(), Color32::BLACK).size().x);
        }
        self.width.0 = self.lines.len();
        let total = self.lines.len() as f32 * H + 6.0;
        if std::mem::take(&mut self.stick) {
            self.y = total - v.height();
        }
        if q.contains_pointer() && live {
            self.y -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        self.y = self.y.clamp(0.0, (total - v.height()).max(0.0)).round();
        let (x0, y0) = (v.left() + 3.0 - self.x, v.top() + 1.0 - self.y);
        let hit = |s: &Self, m: Pos2| {
            let l = (((m.y - y0) / H).max(0.0) as usize).min(s.lines.len().saturating_sub(1));
            let c = s.lines.get(l).map_or(0, |t| p.layout_no_wrap(t.0.clone(), font.clone(), Color32::BLACK).cursor_from_pos(vec2(m.x - x0, 2.0)).index.0);
            (l, c)
        };
        if let Some(m) = q.interact_pointer_pos().filter(|_| !q.secondary_clicked()) {
            if ui.input(|i| i.pointer.primary_pressed()) {
                self.a = hit(self, m);
                self.b = self.a;
                ui.memory_mut(|m| m.request_focus(id));
            } else if q.dragged_by(egui::PointerButton::Primary) {
                self.b = hit(self, m);
                if m.y > v.bottom() {
                    self.y += 12.0;
                } else if m.y < v.top() {
                    self.y -= 12.0;
                }
            }
        }
        if ui.memory(|m| m.has_focus(id)) {
            ui.input(|i| i.events.clone()).iter().for_each(|e| match e {
                egui::Event::Copy if self.has_sel() => ui.ctx().copy_text(self.selected()),
                egui::Event::Key { key: Key::A, pressed: true, modifiers, .. } if modifiers.command => (self.a, self.b) = ((0, 0), (self.lines.len(), 0)),
                _ => {}
            });
        }
        let (a, b) = self.range();
        let mut click = None;
        let first = (self.y / H) as usize;
        for l in first..(first + (v.height() / H) as usize + 2).min(self.lines.len()) {
            let (t, k) = &self.lines[l];
            let col = match k {
                Kind::Norm => Color32::BLACK,
                Kind::Err => Color32::RED,
                Kind::Warn => hex(0x808000),
            };
            let at = pos2(x0, y0 + l as f32 * H);
            let link = build::link_at(t);
            let mut job = egui::text::LayoutJob::default();
            let fmt = |c| egui::TextFormat { font_id: font.clone(), color: c, line_height: Some(H), ..Default::default() };
            match link {
                Some((s, e, ..)) => {
                    job.append(&t[..s], 0.0, fmt(col));
                    job.append(&t[s..e], 0.0, egui::TextFormat { underline: Stroke::new(1.0, hex(0x000080)), ..fmt(hex(0x000080)) });
                    job.append(&t[e..], 0.0, fmt(col));
                }
                None => job.append(t, 0.0, fmt(col)),
            }
            job.wrap.max_width = f32::INFINITY;
            let g = ui.ctx().fonts_mut(|f| f.layout_job(job));
            let px = |i: usize| g.pos_from_cursor(egui::text::CCursor::new(i)).left();
            if a != b && a.0 <= l && l <= b.0 {
                let s = if l == a.0 { px(a.1) } else { 0.0 };
                let e = if l == b.0 { px(b.1) } else { g.size().x.max(4.0) };
                p.rect_filled(Rect::from_min_max(at + vec2(s, 0.0), at + vec2(e, H)), 0.0, hex(0x99c9ef));
            }
            if let Some((s, e, ..)) = link {
                let n = |i: usize| t[..i].chars().count();
                let lr = Rect::from_min_max(at + vec2(px(n(s)), 0.0), at + vec2(px(n(e)), H));
                if q.hover_pos().is_some_and(|m| lr.contains(m)) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    if q.clicked() {
                        click = Some(l);
                    }
                }
            }
            p.galley(at, g, col);
        }
        scroll::bar(ui, key, Rect::from_min_max(v.right_top(), pos2(r.right(), v.bottom())), true, total, v.height(), H, &mut self.y);
        scroll::bar(ui, &format!("{key}-h"), Rect::from_min_max(v.left_bottom(), pos2(v.right(), r.bottom())), false, self.width.1 + 10.0, v.width(), 24.0, &mut self.x);
        ui.painter().rect_filled(Rect::from_min_max(v.max, r.max), 0.0, skin::FACE);
        click
    }
}

/// Kết quả tìm kiếm trong project.
#[derive(Default)]
pub struct Hits {
    pub what: String,
    scope: String,
    pub list: Vec<(PathBuf, Vec<(usize, String)>)>,
    pub sel: usize,
    y: f32,
}

pub fn file_icon(n: &str) -> &'static str {
    match n.rsplit('.').next().unwrap_or("") {
        "c" | "h" | "cpp" | "hpp" | "cc" => "coocox.builder.ui/c_resource_obj",
        "s" | "S" => "eclipse.cdt.ui/obj16/s_file_obj",
        _ => "coocox.builder.ui/file_obj",
    }
}

fn wrap(p: &egui::Painter, at: Pos2, w: f32, t: &str, f: FontId, c: Color32) -> f32 {
    let g = p.layout(t.into(), f, c, w);
    let h = g.size().y;
    p.galley(at, g, c);
    h
}
/// Cắt chữ cho vừa bề rộng.
pub fn clip(p: &egui::Painter, t: &str, f: &FontId, w: f32) -> String {
    let wide = |s: &str| p.layout_no_wrap(s.into(), f.clone(), Color32::BLACK).size().x;
    if wide(t) <= w {
        return t.into();
    }
    let mut c: Vec<char> = t.chars().collect();
    while !c.is_empty() && wide(&(c.iter().collect::<String>() + "...")) > w {
        c.pop();
    }
    c.iter().collect::<String>() + "..."
}

impl App {
    pub fn view_title(&self, v: View) -> String {
        match v {
            View::MemoryBrowser => "Memory Browser".into(),
            View::Examples => format!("{} Examples", self.example.and_then(|i| self.ix.comp(i)).map_or("", |c| &c.name)),
            _ => format!("{v:?}"),
        }
    }
    pub fn view_tools(&self, v: View) -> Vec<(&'static str, &'static str, &'static str, bool, bool)> {
        let on = !self.busy;
        match v {
            View::Project if self.proj.is_some() => vec![
                ("tree-collapse", "eclipse.ui/full/elcl16/collapseall", "Collapse All", true, false),
                ("tree-link", "eclipse.ui/full/elcl16/synced", "Link with Editor", true, self.link_ed),
                ("tree-menu", "eclipse.ui/full/elcl16/view_menu", "View Menu", true, false),
            ],
            View::Project => vec![("tree-menu", "eclipse.ui/full/elcl16/view_menu", "View Menu", true, false)],
            View::Console => vec![
                ("con-clear", "eclipse.ui.console/full/elcl16/clear_co", "Clear Console", true, false),
                ("con-lock", "eclipse.ui.console/full/elcl16/lock_co", "Scroll Lock", true, self.con.lock),
                ("con-pin", "eclipse.ui.console/full/elcl16/pin", "Pin Console", false, false),
            ],
            View::Semihosting => vec![("semi-clear", "eclipse.ui.console/full/elcl16/clear_co", "Clear", true, false)],
            View::Outline if self.ed_ref().is_some() => vec![
                ("ol-sort", "eclipse.cdt.ui/elcl16/alphab_sort_co", "Sort", true, self.outline_sort),
                ("ol-fields", "eclipse.cdt.ui/elcl16/fields_co", "Hide Fields", true, self.outline_hide[0]),
                ("ol-static", "eclipse.cdt.ui/elcl16/static_co", "Hide Static Members", true, self.outline_hide[1]),
                ("ol-macro", "eclipse.cdt.ui/elcl16/filterDefines", "Hide Macros", true, self.outline_hide[2]),
            ],
            View::Help if !self.help.is_empty() => vec![
                ("help-back", "eclipse.ui/full/elcl16/backward_nav", "Back", self.help_at > 0, false),
                ("help-next", "eclipse.ui/full/elcl16/forward_nav", "Forward", self.help_at + 1 < self.help.len(), false),
            ],
            View::Breakpoints => vec![
                ("bp-del", "eclipse.debug.ui/full/elcl16/rem_co", "Remove Selected Breakpoints", self.dv.bp_sel < self.cfg.bps.len(), false),
                ("bp-clear", "eclipse.debug.ui/full/elcl16/rem_all_co", "Remove All Breakpoints", !self.cfg.bps.is_empty(), false),
                ("bp-go", "eclipse.ui.ide/full/elcl16/gotoobj_tsk", "Go to File for Breakpoint", self.dv.bp_sel < self.cfg.bps.len(), false),
                ("bp-skip", "eclipse.debug.ui/full/elcl16/skip_brkp", "Skip All Breakpoints", true, self.cfg.skip_bps),
            ],
            View::Search => vec![
                ("hit-next", "eclipse.search/full/elcl16/search_next", "Show Next Match", on, false),
                ("hit-prev", "eclipse.search/full/elcl16/search_prev", "Show Previous Match", on, false),
                ("hit-clear", "eclipse.search/full/elcl16/search_remall", "Remove All Matches", on, false),
            ],
            _ => self.dbg_tools(v),
        }
    }
    pub fn view_cmd(&mut self, id: &str) {
        if self.dbg_cmd2(id) {
            return;
        }
        if let Some(t) = id.strip_prefix("target:") {
            if let Some(p) = &mut self.proj {
                p.select(t);
            }
            return self.target_changed();
        }
        if let Some((k, i)) = id.strip_prefix("tabsel:").and_then(|t| t.split_once(':')).and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?))) {
            if k == Slot::Editor as usize {
                self.cur = i.min(self.pages.len().saturating_sub(1));
                self.focus = Slot::Editor;
            } else {
                self.p().act[k] = i;
            }
            return;
        }
        if let Some(s) = id.strip_prefix("search-word:") {
            if let Some(e) = self.ed_ref() {
                let (a, b) = if e.text.has_sel() { e.text.range() } else { e.text.word_at(e.text.cur) };
                let w = e.text.slice(a, b);
                if !w.is_empty() && !w.contains('\n') {
                    self.search(&w, "*", true, s);
                }
            }
            return;
        }
        match id {
            "tree-menu" => {
                let at = self.post.ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default();
                let on = self.proj.is_some();
                self.context(at, vec![MenuItem::new("tree-collapse", "Collapse All").on(on), MenuItem::new("tree-link", "Link with Editor").check(self.link_ed).on(on)]);
            }
            "tree-collapse" => self.tree_open = HashSet::from([String::new()]),
            "tree-link" => self.link_ed ^= true,
            "con-clear" => {
                let t = self.con.title.clone();
                self.con.reset(&t);
            }
            "con-lock" => self.con.lock ^= true,
            "semi-clear" => self.semi.reset(""),
            "ol-sort" => self.outline_sort ^= true,
            "ol-fields" => self.outline_hide[0] ^= true,
            "ol-static" => self.outline_hide[1] ^= true,
            "ol-macro" => self.outline_hide[2] ^= true,
            "help-back" => self.help_at = self.help_at.saturating_sub(1),
            "help-next" => self.help_at += 1,
            "bp-del" => {
                if self.dv.bp_sel < self.cfg.bps.len() {
                    self.cfg.bps.remove(self.dv.bp_sel);
                    self.push_bps();
                }
            }
            "bp-go" => {
                if let Some(b) = self.cfg.bps.get(self.dv.bp_sel).cloned() {
                    self.open_file(&b.file, Some(b.line));
                }
            }
            "tab-close" => self.close_page(self.cur),
            "tab-others" => self.close_pages(true),
            "tab-all" => self.close_pages(false),
            "tree-open" => {
                if let Some(f) = self.sel_path().filter(|f| f.is_file()) {
                    self.open_file(&f, None);
                }
            }
            "hit-clear" => self.hits = Hits::default(),
            "hit-next" | "hit-prev" => {
                let v: Vec<(PathBuf, usize)> = self.hits.list.iter().flat_map(|f| f.1.iter().map(|l| (f.0.clone(), l.0))).collect();
                if !v.is_empty() {
                    self.hits.sel = (self.hits.sel + if id == "hit-next" { 1 } else { v.len() - 1 }) % v.len();
                    let (f, l) = v[self.hits.sel].clone();
                    self.open_file(&f, Some(l));
                }
            }
            _ => {}
        }
    }

    pub fn page(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0.0, Color32::WHITE);
        match self.pages.get(self.cur) {
            Some(Page::Welcome) => self.welcome(ui, r),
            Some(Page::Repo) => self.repository(ui, r),
            Some(Page::Config(_)) => self.config_page(ui, r),
            Some(Page::File(_)) => self.edit_page(ui, r),
            None => {
                ui.painter().rect_filled(r, 0.0, hex(0xe8e8e8));
            }
        }
    }
    pub fn view(&mut self, ui: &mut Ui, v: View, r: Rect, focus: bool) {
        ui.painter().rect_filled(r, 0.0, Color32::WHITE);
        match v {
            View::Project => self.project_view(ui, r),
            View::Components => self.components(ui, r),
            View::Examples => self.examples(ui, r),
            View::Help => self.help_view(ui, r),
            View::Outline => self.outline(ui, r),
            View::Console => self.console(ui, r),
            View::Search => self.search_view(ui, r),
            _ => self.dbg_view(ui, v, r, focus),
        }
    }

    fn edit_page(&mut self, ui: &mut Ui, r: Rect) {
        let live = self.live();
        let syms = self.syms.clone();
        let pc = self.dv.pc.clone();
        let ses = self.ses.take();
        let hover = |w: &str| -> Option<String> {
            if let Some(s) = ses.as_ref().filter(|s| !s.running) {
                if let Ok(v) = s.eval(w) {
                    return Some(format!("{w} = {v}"));
                }
            }
            let (i, f) = syms.find(w)?;
            (i.kind != What::Include).then(|| format!("{}{}\n{}:{}", i.name, i.sig, f.file_name().unwrap_or_default().to_string_lossy(), i.line + 1))
        };
        let cur = self.cur;
        let mut ev = vec![];
        if let Some(Page::File(f)) = self.pages.get_mut(cur) {
            let bps: Vec<(usize, bool)> = self.cfg.bps.iter().filter(|b| b.file == f.path).map(|b| (b.line, b.on && !self.cfg.skip_bps)).collect();
            let env = Env { syms: &syms, bps: &bps, pc: pc.filter(|p| p.0 == f.path).map(|p| p.1), live, look: self.cfg.look(), occur: self.cfg.mark_occurrences, hover: &hover };
            ev = f.show(ui, r, &env);
        }
        self.ses = ses;
        self.follow_edits();
        for e in ev {
            match e {
                EdEv::Focus => self.focus = Slot::Editor,
                EdEv::Decl(w) => self.go_decl(&w),
                EdEv::ToggleBp(l) => {
                    let f = self.ed_ref().unwrap().path.clone();
                    self.toggle_bp(f, l);
                }
                EdEv::Context(at) => {
                    let e = self.ed_ref().unwrap();
                    let i = MenuItem::new;
                    let ic = |id: &str, l: &str, x: &str| MenuItem::new(id, l).icon(&format!("coide/{x}"));
                    let sel = e.text.has_sel();
                    let mut v = vec![
                        ic("undo", if e.text.can_undo() { "Undo Typing\tCtrl+Z" } else { "Undo\tCtrl+Z" }, "eclipse.ui/full/etool16/undo_edit").on(e.text.can_undo()),
                        i("revert", "Revert File").on(e.text.dirty()),
                        ic("save", "Save\tCtrl+S", "eclipse.ui/full/etool16/save_edit").on(e.text.dirty()),
                        MenuItem::sep(),
                        i("decl", "Open Declaration\tF3"),
                        i("quick-outline", "Quick Outline\tCtrl+O"),
                        i("source-header", "Toggle Source/Header\tCtrl+Tab"),
                        MenuItem::sep(),
                        i("cut", "Cut\tCtrl+X").on(sel),
                        i("copy", "Copy\tCtrl+C").on(sel),
                        i("paste", "Paste\tCtrl+V"),
                        MenuItem::sep(),
                        MenuItem::sub("Source", vec![
                            i("comment", "Toggle Comment\tCtrl+/"),
                            i("block", "Add Block Comment\tCtrl+Shift+/").on(sel),
                            i("unblock", "Remove Block Comment\tCtrl+Shift+\\"),
                            i("indent", "Correct Indentation\tCtrl+I"),
                            i("format", "Format\tCtrl+Shift+F"),
                        ]),
                        i("bp", "Toggle Breakpoint\tCtrl+Shift+B"),
                    ];
                    if self.ses.is_some() {
                        v.insert(0, MenuItem::sep());
                        v.insert(0, i("dbg-watch", "Add Watch Expression..."));
                        v.insert(0, i("dbg-line", "Run to Line\tCtrl+R"));
                    }
                    self.context(at, v);
                }
            }
        }
    }

    // ---------------------------------------------------------------- welcome
    fn welcome(&mut self, ui: &mut Ui, r: Rect) {
        const TOTAL: f32 = 640.0;
        let v = Rect::from_min_max(r.min, r.max - vec2(BAR, 0.0));
        if ui.rect_contains_pointer(v) {
            *self.scroll("welcome") -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        let mut y = self.scroll("welcome").clamp(0.0, (TOTAL - v.height()).max(0.0)).round();
        let o = v.min - vec2(0.0, y);
        let p = ui.painter().with_clip_rect(v.intersect(ui.clip_rect()));
        match assets::icon(ui.ctx(), "coide/coocox.welcome.ui/titlebanner") {
            Some(t) => {
                let s = t.resolution_vec2();
                let mut x = 0.0;
                while x < v.width() {
                    p.image(t.id(), Rect::from_min_size(o + vec2(x, 0.0), s), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                    x += s.x.max(1.0);
                }
            }
            None => {
                p.rect_filled(Rect::from_min_size(o, vec2(v.width(), 40.0)), 0.0, hex(0x786ccc));
            }
        }
        skin::text(&p, o + vec2(10.0, 24.0), Align2::LEFT_CENTER, "Welcome to CooCox CoIDE", FontId::proportional(24.0), Color32::WHITE);
        let dark = hex(0x000040);
        skin::text(&p, o + vec2(60.0, 114.0), Align2::LEFT_CENTER, "Component Repository", skin::bold(24.0), dark);
        skin::text(&p, o + vec2(60.0, 266.0), Align2::LEFT_CENTER, "Quick Start", skin::bold(24.0), dark);
        let mut go = None;
        for (id, ic, y, t, d) in [
            ("repo", "viewComponent", 159.0, "Browse in Repository", "Component repository contains a lot of high-quality and\nreusable source code which we call components, including\nperipherals, drivers, examples, and middleware components."),
            ("new-project", "newproject", 311.0, "Create a New Project", "Start the wizard that will guide you through the steps\nnecessary for creating a new project."),
            ("open-project", "openproject", 397.0, "Open a Project", "Open an existing CoIDE project."),
            ("help", "userguide", 483.0, "User Guide", "CoIDE User Guide (PDF version) provides details about how\nto use CoIDE."),
            ("forum", "forum", 569.0, "Forum", "Post your question, request, or advice here. Share your\nexperience with other CooCoxers!"),
        ] {
            ui::icon(ui, Rect::from_center_size(o + vec2(91.0, y + 22.0), vec2(64.0, 64.0)), &format!("coocox.welcome.ui/{ic}"), true);
            let (_, hit) = ui::link(ui, ("welcome", id), o + vec2(130.0, y - 9.0), t, FontId::proportional(16.0), Color32::BLACK);
            d.lines().enumerate().for_each(|(i, l)| {
                skin::text(&p, o + vec2(129.0, y + 20.0 + 12.0 * i as f32), Align2::LEFT_CENTER, l, FontId::proportional(11.0), Color32::BLACK);
            });
            if hit && self.live() {
                go = Some(id);
            }
        }
        scroll::bar(ui, "welcome", Rect::from_min_max(v.right_top(), r.max), true, TOTAL, v.height(), 20.0, &mut y);
        *self.scroll("welcome") = y;
        match go {
            Some("forum") => winkit::open_external("http://www.coocox.org/forum/index.php"),
            Some(id) => self.cmd(id),
            None => {}
        }
    }
    pub fn open_guide(&mut self) {
        let f = self.root.join("CoIDE_UserGuide.pdf");
        if f.is_file() {
            winkit::open_external(&f.to_string_lossy());
        } else {
            self.msg = Some(MsgBox::new(MsgIcon::Info, "Help", "Hướng dẫn gốc của CoIDE nằm trên trang CooCox nay đã đóng.\nXem docs/huong-dan-coide.md trong repo của bộ công cụ này."));
        }
    }

    // ---------------------------------------------------------------- repository
    fn repository(&mut self, ui: &mut Ui, r: Rect) {
        let live = self.live();
        let tabs = Rect::from_min_max(pos2(r.left(), r.bottom() - 21.0), r.max);
        let body = Rect::from_min_max(r.min, tabs.left_top() + vec2(r.width(), 0.0));
        let p = ui.painter().clone();
        let head = Rect::from_min_size(body.min, vec2(body.width(), 33.0));
        ui::header(ui, head);
        let ix = self.ix.clone();
        if self.repo.chip.is_none() && self.repo.tab > 1 {
            self.repo.tab = if self.repo.maker.is_some() { 1 } else { 0 };
        }
        let chip = self.repo.chip.and_then(|c| ix.mcu(c));
        if self.repo.maker.is_none() {
            self.repo.maker = chip.map(|c| c.manufacturer.clone());
        }
        let maker = self.repo.maker.clone().unwrap_or_default();
        let (n, t) = match self.repo.tab {
            0 => ("Step 1", if maker.is_empty() { "Select Manufacturer".into() } else { format!("Select Manufacturer [{maker}]") }),
            1 => ("Step 2", chip.map_or("Select Chip".into(), |c| format!("Select Chip [{}]", c.name))),
            3 => ("Step 3", "Select Driver Components".into()),
            _ => ("Step 3", "Select Basic Components".into()),
        };
        skin::text(&p, head.min + vec2(8.0, 15.0), Align2::LEFT_CENTER, n, skin::bold(17.0), hex(0x336699));
        let tr = skin::text(&p, head.min + vec2(68.0, 18.0), Align2::LEFT_CENTER, &t, skin::ide_font(), Color32::BLACK);
        if let (true, Some(c)) = (self.repo.tab > 1, chip) {
            skin::text(&p, pos2(tr.right() + 11.0, tr.center().y), Align2::LEFT_CENTER, &format!("[ {} / {} ]", c.manufacturer, c.name), skin::ide_font(), ORANGE);
        }
        if self.repo.tab > 1 && ui::tool(ui, Rect::from_center_size(pos2(head.right() - 53.0, head.top() + 15.0), vec2(20.0, 20.0)), "coocox.common.ui/component_upload", "↑", "Upload Component", live, false) {
            self.cmd("upload");
        }
        if ui::tool(ui, Rect::from_center_size(pos2(head.right() - 30.0, head.top() + 15.0), vec2(20.0, 20.0)), "coocox.component.front.ui/component_refresh", "↻", "Refresh", live, false) {
            if let Ok(i) = model::Index::load(&self.root) {
                self.ix = std::sync::Arc::new(i);
            }
        }
        let area = Rect::from_min_max(pos2(body.left(), head.bottom()), body.max);
        let clip0 = ui.clip_rect();
        ui.set_clip_rect(area.intersect(clip0));
        match self.repo.tab {
            0 => self.makers(ui, area),
            1 => self.chips(ui, area),
            2 => self.basics(ui, area, &[2, 5]),
            3 => self.drivers(ui, area),
            _ => self.basics(ui, area, &[3, 4]),
        }
        ui.set_clip_rect(clip0);
        // tab dưới đáy
        ui.painter().rect_filled(tabs, 0.0, hex(0xf0f0f0));
        ui.painter().hline(tabs.x_range(), tabs.top(), Stroke::new(1.0, ui::EDGE));
        let mut x = tabs.left();
        for (i, t) in ["Manufacturers", "Chips", "Peripherals", "Drivers", "Others"].iter().enumerate() {
            let w = p.layout_no_wrap(t.to_string(), skin::ide_font(), Color32::BLACK).size().x + 9.0;
            let b = Rect::from_min_size(pos2(x, tabs.top()), vec2(w, 19.0));
            if i == self.repo.tab {
                ui.painter().rect_filled(b, 0.0, Color32::WHITE);
            }
            ui.painter().vline(b.right(), b.y_range(), Stroke::new(1.0, ui::EDGE));
            skin::text(ui.painter(), b.center(), Align2::CENTER_CENTER, t, skin::ide_font(), Color32::BLACK);
            if live && ui.interact(b, Id::unique(("repo-tab", i)), Sense::click()).clicked() {
                self.repo.tab = i;
            }
            x += w;
        }
    }
    fn makers(&mut self, ui: &mut Ui, r: Rect) {
        for (i, m) in MAKERS.iter().enumerate() {
            let at = pos2(r.left() + 8.0, r.top() + 21.0 + 18.0 * i as f32);
            let col = if self.repo.maker.as_deref() == Some(m) { Color32::BLUE } else { hex(0x000080) };
            if ui::link(ui, ("maker", i), at, m, skin::ide_font(), col).1 && self.live() {
                if self.repo.maker.as_deref() != Some(m) {
                    self.repo.maker = Some(m.to_string());
                    self.repo.chip = None;
                }
                self.repo.tab = 1;
            }
        }
    }
    fn chips(&mut self, ui: &mut Ui, r: Rect) {
        let ix = self.ix.clone();
        let maker = self.repo.maker.clone().unwrap_or_default();
        let mut series: Vec<(&str, &str, Vec<&model::Mcu>)> = vec![];
        for m in ix.mcus.iter().filter(|m| m.manufacturer == maker) {
            match series.iter_mut().find(|s| s.0 == m.series) {
                Some(s) => s.2.push(m),
                None => series.push((&m.series, &m.family, vec![m])),
            }
        }
        let total: f32 = 22.0 + series.iter().map(|s| 18.0 * (s.2.len().div_ceil(2) + 2) as f32).sum::<f32>();
        let v = Rect::from_min_max(r.min, r.max - vec2(BAR, 0.0));
        self.wheel(ui, v, total, 1);
        let mut y = v.top() + 21.0 - self.repo.y[1];
        for (s, f, chips) in series {
            if y > v.top() - 20.0 && y < v.bottom() {
                skin::text(ui.painter(), pos2(v.left() + 8.0, y), Align2::LEFT_TOP, &format!("{s}({f} Family)"), skin::ide_font(), Color32::BLUE);
            }
            y += 18.0;
            for c in chips.chunks(2) {
                if y > v.top() - 20.0 && y < v.bottom() {
                    let mut x = v.left() + 48.0;
                    for (k, m) in c.iter().enumerate() {
                        if k > 0 {
                            x = skin::text(ui.painter(), pos2(x + 3.0, y), Align2::LEFT_TOP, ", ", skin::ide_font(), Color32::BLACK).right();
                        }
                        let (q, hit) = ui::link(ui, ("chip", m.id), pos2(x, y), &m.name, skin::ide_font(), hex(0x000080));
                        x = q.right();
                        if hit && self.live() {
                            self.pick_chip(m.id);
                        }
                    }
                }
                y += 18.0;
            }
            y += 18.0;
        }
        scroll::bar(ui, "chips", Rect::from_min_max(v.right_top(), r.max), true, total, v.height(), 18.0, &mut self.repo.y[1]);
    }
    fn pick_chip(&mut self, id: i64) {
        self.repo.chip = Some(id);
        self.repo.tab = 2;
        self.repo.y[2] = 0.0;
    }
    fn wheel(&mut self, ui: &Ui, v: Rect, total: f32, k: usize) {
        if ui.rect_contains_pointer(v) {
            self.repo.y[k] -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        self.repo.y[k] = self.repo.y[k].clamp(0.0, (total - v.height()).max(0.0)).round();
    }
    fn is_checked(&self, id: i64) -> bool {
        self.proj.as_ref().is_some_and(|p| p.has(id) && Some(p.device().0) == self.repo.chip)
    }
    fn check_box(&self, ui: &mut Ui, id: i64, c: Pos2) -> bool {
        let b = Rect::from_center_size(c, vec2(13.0, 13.0));
        let q = ui.interact(b.expand(3.0), Id::unique(("comp-check", id)), Sense::click());
        ui.painter().rect(b, 0.0, if q.hovered() { hex(0xe0f0ff) } else { hex(0xececec) }, Stroke::new(1.0, hex(0x1c5180)), egui::StrokeKind::Inside);
        if self.is_checked(id) {
            ui.painter().add(egui::Shape::line(vec![b.min + vec2(3.0, 6.0), b.min + vec2(5.5, 9.0), b.min + vec2(10.0, 3.5)], Stroke::new(2.0, hex(0xd02020))));
        }
        q.clicked() && self.live()
    }
    /// Bảng component cơ bản, chia nhóm gập được.
    fn basics(&mut self, ui: &mut Ui, r: Rect, layers: &[i64]) {
        const H: f32 = 22.0;
        let ix = self.ix.clone();
        let k = self.repo.tab;
        let groups = ix.groups(self.repo.chip.unwrap_or(0), layers);
        let total: f32 = 8.0 + groups.iter().map(|g| H + 3.0 + if self.repo.closed.contains(&(g.0.clone() + &g.1)) { 0.0 } else { H * g.2.len() as f32 }).sum::<f32>();
        const WIDE: f32 = 1000.0;
        let v = Rect::from_min_max(r.min, r.max - vec2(BAR, BAR));
        self.wheel(ui, v, total, k);
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(v));
        let p = ui.painter().clone();
        let font = skin::ide_font();
        let x0 = v.left() - self.repo.x;
        let mut y = v.top() + 5.0 - self.repo.y[k];
        let (mut sel, mut chk) = (None, None);
        for (cat, sub, list) in &groups {
            let g = Rect::from_min_max(pos2(v.left() + 5.0, y), pos2(v.right() + 20.0, y + H));
            let key = cat.clone() + sub;
            let shut = self.repo.closed.contains(&key);
            if g.bottom() > v.top() && y < v.bottom() {
                let (a, b) = (hex(0xb8cde6), hex(0x9ab7da));
                let mut m = egui::Mesh::default();
                for (q, c) in [(g.left_top(), a), (g.right_top(), a), (g.right_bottom(), b), (g.left_bottom(), b)] {
                    m.colored_vertex(q, c);
                }
                m.add_triangle(0, 1, 2);
                m.add_triangle(0, 2, 3);
                p.add(m);
                let c = pos2(x0 + 25.0, g.center().y);
                p.rect(Rect::from_center_size(c, vec2(9.0, 9.0)), 0.0, Color32::WHITE, Stroke::new(1.0, hex(0x6080a0)), egui::StrokeKind::Inside);
                p.hline(c.x - 2.5..=c.x + 2.5, c.y, Stroke::new(1.0, Color32::BLACK));
                if shut {
                    p.vline(c.x, c.y - 2.5..=c.y + 2.5, Stroke::new(1.0, Color32::BLACK));
                }
                let t = skin::text(&p, pos2(x0 + 37.0, g.center().y), Align2::LEFT_CENTER, cat, skin::bold(12.0), Color32::BLACK);
                if !sub.is_empty() {
                    skin::text(&p, pos2(t.right(), g.center().y), Align2::LEFT_CENTER, &format!(".{sub}"), skin::bold(12.0), ORANGE);
                }
                if ui.interact(g.intersect(v), Id::unique(("grp", &key)), Sense::click()).clicked() && self.live() && !self.repo.closed.remove(&key) {
                    self.repo.closed.insert(key.clone());
                }
            }
            y += H + 1.0;
            if !shut {
                for c in list {
                    let row = Rect::from_min_size(pos2(v.left() + 5.0, y), vec2(v.width() + 20.0, H));
                    if row.bottom() > v.top() && y < v.bottom() {
                        let on = self.repo.sel == Some(c.id);
                        if on {
                            p.rect_filled(row, 0.0, hex(0x3399ff));
                        }
                        p.hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, hex(0xd4d4d4)));
                        let q = ui.interact(row.intersect(v), Id::unique(("comp", c.id)), Sense::click());
                        if self.check_box(ui, c.id, pos2(x0 + 24.0, row.center().y)) {
                            chk = Some(c.id);
                            sel = Some(c.id);
                        }
                        if q.clicked() {
                            sel = Some(c.id);
                        }
                        let cy = row.center().y;
                        let tc = if on { Color32::WHITE } else { Color32::BLACK };
                        skin::text(&p, pos2(x0 + 44.0, cy), Align2::LEFT_CENTER, &clip_to(&p, &c.name, &font, 100.0), font.clone(), tc);
                        skin::text(&p, pos2(x0 + 149.0, cy), Align2::LEFT_CENTER, &clip_to(&p, c.description.lines().next().unwrap_or(""), &font, 440.0), font.clone(), tc);
                        skin::text(&p, pos2(x0 + 618.0, cy), Align2::LEFT_CENTER, "Available", skin::italic(12.0), if on { tc } else { Color32::BLUE });
                        self.author(ui, c, pos2(x0 + 704.0, cy), on);
                    }
                    y += H;
                }
            }
            y += 2.0;
        }
        ui.set_clip_rect(clip);
        scroll::bar(ui, "basics", Rect::from_min_max(v.right_top(), pos2(r.right(), v.bottom())), true, total, v.height(), H, &mut self.repo.y[k]);
        scroll::bar(ui, "basics-h", Rect::from_min_max(v.left_bottom(), pos2(v.right(), r.bottom())), false, WIDE, v.width(), 20.0, &mut self.repo.x);
        self.repo_pick(sel, chk);
    }
    fn author(&self, ui: &Ui, c: &model::Component, at: Pos2, on: bool) {
        let p = ui.painter();
        if c.official {
            let g = skin::text(p, at, Align2::LEFT_CENTER, "CooCox", skin::italic(12.0), if on { Color32::WHITE } else { Color32::BLUE });
            p.hline(g.x_range(), g.bottom() - 0.5, Stroke::new(1.0, if on { Color32::WHITE } else { Color32::BLUE }));
        } else {
            skin::text(p, at, Align2::LEFT_CENTER, "(Author not verified)", skin::italic(12.0), if on { Color32::WHITE } else { hex(0x800000) });
        }
    }
    fn repo_pick(&mut self, sel: Option<i64>, chk: Option<i64>) {
        if !self.live() {
            return;
        }
        if let Some(id) = sel {
            if self.repo.sel != Some(id) || self.help.is_empty() {
                self.repo.sel = Some(id);
                self.show_doc(id);
            }
        }
        if let Some(id) = chk {
            self.toggle_comp(id);
        }
    }
    fn show_doc(&mut self, id: i64) {
        let Some(c) = self.ix.comp(id) else { return };
        let mut t = model::component_doc(&self.root, id).map(|s| model::plain_html(&s)).unwrap_or_default();
        if t.trim().is_empty() {
            t = c.description.clone();
        }
        let t = format!("{}\n\n{}", c.name, t.trim());
        self.help.truncate(self.help_at + 1);
        self.help.push((id, t));
        self.help_at = self.help.len() - 1;
        *self.scroll("help") = 0.0;
    }
    fn drivers(&mut self, ui: &mut Ui, r: Rect) {
        const H: f32 = 32.0;
        let live = self.live();
        let p = ui.painter().clone();
        let ix = self.ix.clone();
        let chip = self.repo.chip.unwrap_or(0);
        // ô tìm
        let head = r.top() - 33.0;
        let clip0 = ui.clip_rect();
        ui.set_clip_rect(clip0.expand2(vec2(0.0, 33.0)));
        let b = Rect::from_min_size(pos2(r.left() + 447.0, head + 7.0), vec2(186.0, 18.0));
        let q = ui.put(b, egui::TextEdit::singleline(&mut self.repo.typed).font(skin::ide_font()).margin(vec2(3.0, 1.0)).interactive(live));
        let go = Rect::from_min_size(pos2(b.right() + 6.0, b.top() - 1.0), vec2(46.0, 21.0));
        let gq = ui.interact(go, Id::unique("drv-search"), Sense::click());
        ui.painter().rect(go, 2.0, if gq.hovered() { hex(0xe5f1fb) } else { hex(0xfdfdfd) }, Stroke::new(1.0, hex(0xadadad)), egui::StrokeKind::Inside);
        skin::text(ui.painter(), go.center(), Align2::CENTER_CENTER, "Search", skin::ide_font(), Color32::BLACK);
        ui.set_clip_rect(clip0);
        if gq.clicked() || q.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.repo.query = self.repo.typed.to_lowercase();
            self.repo.y[3] = 0.0;
        }
        let list: Vec<&model::Component> = ix
            .components
            .iter()
            .filter(|c| c.kind == 1 && (c.mcus.is_empty() || c.mcus.contains(&chip)))
            .filter(|c| {
                let all = format!("{} {} {} {}", c.name, c.description, c.category, c.subcategory).to_lowercase();
                self.repo.cat.is_none_or(|k| all.split(|c: char| !c.is_alphanumeric()).any(|w| w.trim_end_matches('s') == DRIVER_KINDS[k].1.trim_end_matches('s'))) && all.contains(&self.repo.query)
            })
            .collect();
        let bar = |x: f32, w: f32| {
            let a = Rect::from_min_size(pos2(x, r.top() + 5.0), vec2(w, r.height() - 8.0));
            p.rect(a, 2.0, Color32::WHITE, Stroke::new(1.5, hex(0x8faed3)), egui::StrokeKind::Inside);
            p.rect_filled(Rect::from_min_size(a.min, vec2(w, 25.0)), 2.0, hex(0x8faed3));
            a
        };
        let l = bar(r.left() + 6.0, 178.0);
        skin::text(&p, l.min + vec2(9.0, 12.0), Align2::LEFT_CENTER, "Drivers", skin::bold(13.0), Color32::WHITE);
        for (i, (n, _, ic)) in DRIVER_KINDS.iter().enumerate() {
            let row = Rect::from_min_size(l.min + vec2(3.0, 33.0 + 30.0 * i as f32), vec2(170.0, 28.0));
            let q = ui.interact(row, Id::unique(("drv", i)), Sense::click());
            if self.repo.cat == Some(i) || q.hovered() {
                p.rect_filled(row, 0.0, hex(0xe0ecfa));
            }
            ui::icon(ui, Rect::from_center_size(pos2(row.left() + 17.0, row.center().y), vec2(24.0, 24.0)), &format!("coocox.common.ui/drivers/{ic}"), true);
            skin::text(&p, pos2(row.left() + 33.0, row.center().y), Align2::LEFT_CENTER, n, skin::ide_font(), Color32::BLACK);
            if q.clicked() && live {
                self.repo.cat = if self.repo.cat == Some(i) { None } else { Some(i) };
                self.repo.y[3] = 0.0;
            }
        }
        let t = bar(l.right() + 6.0, r.right() - l.right() - 14.0);
        let mut x = t.left() + 9.0;
        let title = self.repo.cat.map_or("Drivers", |k| DRIVER_KINDS[k].0);
        for (s, c) in [(format!("{title} :  "), Color32::WHITE), (format!("{}  ", list.len()), hex(0xff6a3c)), ("Components".into(), Color32::WHITE)] {
            x = skin::text(&p, pos2(x, t.top() + 12.0), Align2::LEFT_CENTER, &s, skin::bold(13.0), c).right();
        }
        let v = Rect::from_min_max(t.min + vec2(5.0, 32.0), t.max - vec2(3.0 + BAR, 3.0));
        let hd = Rect::from_min_size(v.min, vec2(v.width(), H));
        p.rect_filled(hd, 0.0, hex(0x87ceeb));
        let w = v.width().max(560.0);
        let cols = [38.0, 0.24 * w, 0.66 * w, 0.77 * w, 0.91 * w];
        for (c, n) in cols.iter().zip(["Name", "Description", "Status", "Author", "Version"]) {
            skin::text(&p, pos2(v.left() + c, hd.center().y), Align2::LEFT_CENTER, n, skin::bold(13.0), Color32::BLACK);
        }
        let rows = Rect::from_min_max(pos2(v.left(), hd.bottom()), v.max);
        let total = list.len() as f32 * H;
        self.wheel(ui, rows, total, 3);
        ui.set_clip_rect(clip0.intersect(rows));
        let p = ui.painter().clone();
        let font = skin::ide_font();
        let (mut sel, mut chk) = (None, None);
        let first = (self.repo.y[3] / H) as usize;
        for (i, c) in list.iter().enumerate().skip(first).take((rows.height() / H) as usize + 2) {
            let row = Rect::from_min_size(pos2(v.left(), rows.top() + i as f32 * H - self.repo.y[3]), vec2(v.width(), H));
            let on = self.repo.sel == Some(c.id);
            if on {
                p.rect_filled(row, 0.0, hex(0x3399ff));
            }
            p.hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, hex(0xd4d4d4)));
            if ui.interact(row.intersect(rows), Id::unique(("drvc", c.id)), Sense::click()).clicked() {
                sel = Some(c.id);
            }
            if self.check_box(ui, c.id, pos2(row.left() + 17.0, row.center().y)) {
                (sel, chk) = (Some(c.id), Some(c.id));
            }
            let tc = if on { Color32::WHITE } else { Color32::BLACK };
            let at = |k: usize| pos2(row.left() + cols[k], row.center().y);
            skin::text(&p, at(0), Align2::LEFT_CENTER, &clip_to(&p, &c.name, &font, cols[1] - cols[0] - 8.0), font.clone(), tc);
            skin::text(&p, at(1), Align2::LEFT_CENTER, &clip_to(&p, c.description.lines().next().unwrap_or(""), &font, cols[2] - cols[1] - 8.0), font.clone(), tc);
            skin::text(&p, at(2), Align2::LEFT_CENTER, "Available", skin::italic(12.0), if on { tc } else { Color32::BLUE });
            if c.official {
                self.author(ui, c, at(3), on);
            } else {
                skin::text(&p, at(3), Align2::LEFT_CENTER, "(not verified)", skin::italic(12.0), if on { tc } else { hex(0x800000) });
            }
            skin::text(&p, at(4), Align2::LEFT_CENTER, &c.version, font.clone(), tc);
        }
        ui.set_clip_rect(clip0);
        scroll::bar(ui, "drv", Rect::from_min_max(pos2(v.right(), rows.top()), pos2(v.right() + BAR, rows.bottom())), true, total, rows.height(), H, &mut self.repo.y[3]);
        self.repo_pick(sel, chk);
    }

    pub fn toggle_comp(&mut self, id: i64) {
        let ix = self.ix.clone();
        let Some(c) = ix.comp(id) else { return };
        let Some(p) = &self.proj else {
            return self.ask("Confirm Create Project", "There is no project currently. Do you want to create a new project?", |a| a.cmd("new-project"));
        };
        if Some(p.device().0) != self.repo.chip {
            let n = p.device().1;
            return self.warn("Repository", format!("The current project uses chip {n}. Select this chip in Step 2, or change the device in Configuration."));
        }
        if p.has(id) {
            let d: Vec<String> = p.dependents(&ix, id).iter().map(|c| format!("'{}'", c.name)).collect();
            let t = match d.len() {
                0 => return self.uncheck(id),
                1 => format!("There is selected component {} depends on it. \n\nAre your sure you want to uncheck this component?", d[0]),
                _ => format!("There are selected components ( {} ) depend on it. \n\nAre your sure you want to uncheck this component?", d.join(" ")),
            };
            return self.ask("Confirm Uncheck Component", t, move |a| a.uncheck(id));
        }
        if !c.official {
            return self.ask(
                "Unconfirmed component",
                "The component is developed and uploaded by a CooCox community user.\n\nCooCox appreciates the sharing behavior but can not be responsible for ensuring the quality of the component. If you have any questions, please contact the author.\n\nAre you sure you want to check this component?",
                move |a| a.check(id),
            );
        }
        self.check(id);
    }
    fn check(&mut self, id: i64) {
        self.bring(id, false);
    }
    /// Tick component hoặc thêm ví dụ. File trong project khác bản trong kho thì hỏi trước khi đè.
    fn bring(&mut self, id: i64, example: bool) {
        let Some(p) = &self.proj else { return };
        let v = p.clash(&self.ix, &self.root, id, example);
        if v.is_empty() {
            return self.bring_now(id, example, false);
        }
        let more = if v.len() > 10 { format!("\n... ({} files)", v.len()) } else { String::new() };
        self.ask3("File already exists", format!("These files already exist in the project and are different from the ones in the repository:\n\n{}{more}\n\nDo you want to overwrite them?", v[..v.len().min(10)].join("\n")), move |a, yes| a.bring_now(id, example, yes));
        // lỡ tay bấm Enter thì không mất code
        if let Some(m) = &mut self.msg {
            m.default = 1;
        }
    }
    fn bring_now(&mut self, id: i64, example: bool, over: bool) {
        let (ix, root) = (self.ix.clone(), self.root.clone());
        let Some(p) = &mut self.proj else { return };
        match if example { p.add_example(&ix, &root, id, over) } else { p.check(&ix, &root, id, over) } {
            Ok(v) if v.is_empty() => {}
            Ok(v) => self.warn("Component", format!("Đã thêm, nhưng kho không có file của component mà nó cần: {}.\nKhi build có thể báo thiếu file hoặc undefined reference.", v.join(", "))),
            Err(e) => self.error("Component", format!("{e:#}")),
        }
        self.save_project();
        self.reload_syms();
    }
    fn uncheck(&mut self, id: i64) {
        let (ix, root) = (self.ix.clone(), self.root.clone());
        let had: Vec<PathBuf> = self.files().filter(|f| f.path.exists()).map(|f| f.path.clone()).collect();
        if let Some(Err(e)) = self.proj.as_mut().map(|p| p.uncheck(&ix, &root, id)) {
            self.error("Component", format!("{e:#}"));
        }
        self.save_project();
        // file của component vừa bỏ thì đóng tab, trừ khi trong đó còn code chưa lưu
        self.pages.retain(|p| !matches!(p, Page::File(f) if !f.text.dirty() && had.contains(&f.path) && !f.path.exists()));
        self.cur = self.cur.min(self.pages.len().saturating_sub(1));
        self.reload_syms();
    }

    // ---------------------------------------------------------------- Components / Examples
    fn components(&mut self, ui: &mut Ui, r: Rect) {
        let Some(proj) = &self.proj else { return };
        let ix = self.ix.clone();
        let (chip, name, _) = proj.device();
        let head = Rect::from_min_size(r.min, vec2(r.width(), 20.0));
        ui::header(ui, head);
        let p = ui.painter().clone();
        skin::text(&p, head.min + vec2(8.0, 10.0), Align2::LEFT_CENTER, "Device", skin::ide_font(), Color32::BLACK);
        skin::text(&p, head.min + vec2(56.0, 10.0), Align2::LEFT_CENTER, &format!("[ {name} ]"), skin::ide_font(), ORANGE);
        let mut rows: Vec<(usize, String, Option<i64>, usize)> = vec![];
        let ids = proj.comps();
        let mut left = ids.clone();
        let cap = |s: &str| {
            let l = s.to_lowercase();
            l.chars().take(1).flat_map(char::to_uppercase).chain(l.chars().skip(1)).collect::<String>()
        };
        for (c, s, l) in ix.groups(chip, &[2, 5, 3, 4]) {
            let v: Vec<_> = l.iter().filter(|c| ids.contains(&c.id)).collect();
            if v.is_empty() {
                continue;
            }
            rows.push((0, if s.is_empty() { cap(&c) } else { format!("{}.{s}", cap(&c)) }, None, 0));
            for c in v {
                left.retain(|x| *x != c.id);
                rows.push((1, c.name.clone(), Some(c.id), c.examples.len()));
            }
        }
        let v: Vec<_> = left.iter().filter_map(|i| ix.comp(*i)).collect();
        if !v.is_empty() {
            rows.push((0, "Driver".into(), None, 0));
            rows.extend(v.iter().map(|c| (1, c.name.clone(), Some(c.id), c.examples.len())));
        }
        let body = Rect::from_min_max(pos2(r.left(), head.bottom()), r.max);
        let total = rows.len() as f32 * 16.0 + 4.0;
        let mut y = self.list_scroll(ui, "comps", body, total);
        let mut act = None;
        for (i, (d, t, id, n)) in rows.iter().enumerate() {
            let row = Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), 16.0));
            let sel = id.is_some() && self.repo.sel == *id;
            let (_, q) = ui::tree_row(ui, ("comps", i), row, *d, (*d == 0).then_some(true), if *d == 0 { "" } else { "coocox.builder.ui/-" }, t, sel, skin::ide_font());
            if *d > 0 {
                p.circle(pos2(row.left() + 47.0, row.center().y), 4.0, hex(0x4cb87c), Stroke::new(1.0, hex(0x2c7a50)));
            }
            if *n > 0 {
                let x = row.left() + 3.0 + 19.0 + 37.0 + p.layout_no_wrap(t.clone(), skin::ide_font(), Color32::BLACK).size().x + 10.0;
                skin::text(&p, pos2(x, row.center().y), Align2::LEFT_CENTER, &format!("(with {n} example{})", if *n > 1 { "s" } else { "" }), skin::ide_font(), Color32::BLUE);
            }
            if q.clicked() {
                act = *id;
            }
            y += 16.0;
        }
        if let Some(id) = act.filter(|_| self.live()) {
            self.repo.sel = Some(id);
            self.show_doc(id);
            self.example = Some(id);
            self.show_view(View::Examples);
            // như bản gốc: bôi chọn các file của component trong cây project
            self.tree_sel = model::comp_files(&self.root, id);
            for f in &self.tree_sel {
                let mut d = f.as_str();
                while let Some((p, _)) = d.rsplit_once('/') {
                    self.tree_open.insert(p.into());
                    d = p;
                }
            }
        }
    }
    /// Cuộn một danh sách dọc; trả về y của dòng đầu.
    pub fn list_scroll(&mut self, ui: &mut Ui, key: &'static str, r: Rect, total: f32) -> f32 {
        let mut y = *self.scroll(key);
        if ui.rect_contains_pointer(r) && self.live() {
            y -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        y = y.clamp(0.0, (total - r.height()).max(0.0)).round();
        if total > r.height() {
            scroll::bar(ui, key, Rect::from_min_max(pos2(r.right() - BAR, r.top()), r.max), true, total, r.height(), 16.0, &mut y);
        }
        *self.scroll(key) = y;
        r.top() + 1.0 - y
    }
    fn examples(&mut self, ui: &mut Ui, r: Rect) {
        let ix = self.ix.clone();
        let Some(c) = self.example.and_then(|i| ix.comp(i)) else { return };
        let list: Vec<&model::Example> = c.examples.iter().filter_map(|i| ix.examples.iter().find(|e| e.id == *i)).collect();
        let head = Rect::from_min_size(r.min, vec2(r.width(), 22.0));
        ui::header(ui, head);
        skin::text(ui.painter(), head.min + vec2(8.0, 11.0), Align2::LEFT_CENTER, &format!("Example List ({})", list.len()), skin::bold(12.0), ui::TITLE);
        let body = Rect::from_min_max(pos2(r.left(), head.bottom()), r.max);
        let total = list.len() as f32 * 20.0 + 6.0;
        let mut y = self.list_scroll(ui, "examples", body, total) + 3.0;
        let p = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
        let mut act = None;
        for e in list {
            let w = (r.width() * 0.6).max(120.0);
            skin::text(&p, pos2(r.left() + 8.0, y + 9.0), Align2::LEFT_CENTER, &clip_to(&p, &e.name, &skin::ide_font(), w - 20.0), skin::ide_font(), hex(0x000080));
            for (k, (t, dx)) in [("view", 0.0), ("add", 45.0)].iter().enumerate() {
                if ui::link(ui, ("ex", e.id, k), pos2(r.left() + w + dx, y + 2.0), t, skin::ide_font(), Color32::BLUE).1 {
                    act = Some((e.id, k));
                }
            }
            y += 20.0;
        }
        let Some((id, k)) = act.filter(|_| self.live()) else { return };
        if k == 0 {
            let Some(d) = model::example_dir(&self.root, id) else { return };
            let mut v = vec![];
            files_in(&d, &mut v);
            v.retain(|f| f.extension().is_some_and(|e| e == "c" || e == "h"));
            v.iter().for_each(|f| self.open_file(f, None));
        } else {
            self.bring(id, true);
        }
    }

    // ---------------------------------------------------------------- Help
    fn help_view(&mut self, ui: &mut Ui, r: Rect) {
        let Some((_, t)) = self.help.get(self.help_at).cloned() else { return };
        let (h, b) = t.split_once("\n\n").unwrap_or((&t, ""));
        let w = r.width() - BAR - 16.0;
        let p = ui.painter().clone();
        let total = p.layout(b.into(), skin::ide_font(), Color32::BLACK, w).size().y + 50.0;
        let y = self.list_scroll(ui, "help", r, total) + 6.0;
        let hh = wrap(&p, pos2(r.left() + 8.0, y), w, h, skin::bold(14.0), ui::TITLE);
        wrap(&p, pos2(r.left() + 8.0, y + hh + 8.0), w, b, skin::ide_font(), Color32::BLACK);
    }

    // ---------------------------------------------------------------- Outline
    fn outline(&mut self, ui: &mut Ui, r: Rect) {
        let sort = self.outline_sort;
        let hide = self.outline_hide;
        let Some(e) = self.ed() else {
            skin::text(ui.painter(), r.min + vec2(5.0, 4.0), Align2::LEFT_TOP, "An outline is not available.", skin::ide_font(), Color32::BLACK);
            return;
        };
        e.sync();
        let line = e.text.cur.0;
        let mut v = e.outline.clone();
        v.retain(|i| !(hide[0] && i.kind == What::Var || hide[1] && i.sig.contains("static") || hide[2] && i.kind == What::Macro));
        let cur = v.iter().filter(|i| i.line <= line).max_by_key(|i| i.line).map(|i| i.line);
        if sort {
            v.sort_by_key(|i| i.name.to_lowercase());
        }
        let y = self.list_scroll(ui, "outline", r, v.len() as f32 * 16.0 + 4.0);
        let mut go = None;
        for (i, it) in v.iter().enumerate() {
            let row = Rect::from_min_size(pos2(r.left(), y + i as f32 * 16.0), vec2(r.width(), 16.0));
            if row.bottom() < r.top() || row.top() > r.bottom() {
                continue;
            }
            let q = ui.interact(row, Id::unique(("ol", i)), Sense::click());
            let p = ui.painter();
            ui::icon(ui, Rect::from_min_size(row.min + vec2(20.0, 0.0), vec2(16.0, 16.0)), editor::item_icon(it.kind), true);
            let x = row.left() + 47.0;
            // phần sau tên: tham số màu đen, kiểu trả về màu nâu
            let (a, b) = it.sig.split_once(" : ").map_or((it.sig.as_str(), String::new()), |(a, b)| (a, format!(" : {b}")));
            let g = p.layout_no_wrap(format!("{}{a}", it.name), skin::ide_font(), Color32::BLACK);
            if cur == Some(it.line) && self.focus == Slot::Editor || q.hovered() {
                p.rect_filled(Rect::from_min_size(pos2(x - 2.0, row.top()), vec2(g.size().x + 4.0, 16.0)), 0.0, if q.hovered() { hex(0xe5f3ff) } else { hex(0xf0f0f0) });
            }
            let w = g.size().x;
            p.galley(pos2(x, row.top() + 1.0), g, Color32::BLACK);
            skin::text(p, pos2(x + w, row.center().y), Align2::LEFT_CENTER, &b, skin::ide_font(), hex(0x957d47));
            if q.clicked() {
                go = Some(it.clone());
            }
        }
        if let Some(i) = go.filter(|_| self.live()) {
            if i.kind == What::Include {
                let f = self.proj.as_ref().and_then(|p| p.by_ext(&["h"]).into_iter().find(|f| f.ends_with(&i.name)));
                if let Some(f) = f.filter(|_| ui.input(|i| i.modifiers.command)) {
                    return self.open_file(&f, None);
                }
            }
            if let Some(e) = self.ed() {
                let l: String = e.text.lines.get(i.line).map_or(String::new(), |l| l.iter().collect());
                let c = l.find(&i.name).map_or(0, |b| l[..b].chars().count());
                e.go((i.line, c), (i.line, c + i.name.chars().count()));
            }
        }
    }

    // ---------------------------------------------------------------- Console
    fn console(&mut self, ui: &mut Ui, r: Rect) {
        let t = if self.con.title.is_empty() { "No consoles to display at this time." } else { &self.con.title };
        skin::text(ui.painter(), r.min + vec2(1.0, 7.0), Align2::LEFT_CENTER, t, skin::ide_font(), Color32::BLACK);
        ui.painter().hline(r.x_range(), r.top() + 14.5, Stroke::new(1.0, hex(0xa0a0a0)));
        if self.con.title.is_empty() {
            return;
        }
        let live = self.live();
        let hit = self.con.show(ui, "console", Rect::from_min_max(r.min + vec2(0.0, 15.0), r.max), live);
        if let Some(l) = hit {
            let t = self.con.lines[l].0.clone();
            if let Some((_, _, f, n)) = build::link_at(&t) {
                let f = PathBuf::from(f);
                let f = if f.is_absolute() { f } else { self.proj.as_ref().map_or(f.clone(), |p| p.dir.join(&f)) };
                self.open_file(&f, Some(n as usize - 1));
            }
        }
    }

    // ---------------------------------------------------------------- Search
    /// scope: "workspace", "project" hay "file". Mỗi lúc chỉ mở một project nên workspace cũng là project đó.
    pub fn search(&mut self, what: &str, pat: &str, case: bool, scope: &str) {
        let q = crate::text::Find { what: what.into(), case, ..Default::default() };
        let ok = |n: &str| pat.split(',').any(|p| glob(p.trim(), n));
        let mut fs: Vec<PathBuf> = match (&self.proj, self.ed_ref()) {
            (_, Some(e)) if scope == "file" => vec![e.path.clone()],
            (Some(p), _) => p.files().filter(|f| f.get("type") != "2").map(|f| p.disk(f.get("path"))).filter(|f| f.is_file()).collect(),
            _ => return,
        };
        fs.sort();
        fs.dedup();
        let mut list = vec![];
        for f in fs.into_iter().filter(|f| ok(&f.file_name().unwrap_or_default().to_string_lossy())) {
            // file đang mở thì tìm trong chữ trên màn hình, kể cả phần chưa lưu
            let open = self.pages.iter().find_map(|p| if let Page::File(e) = p { Some(e).filter(|e| e.path == f) } else { None });
            let s = open.map_or_else(|| editor::read(&f), |e| e.text.all());
            let v: Vec<(usize, String)> = s.lines().enumerate().filter(|(_, l)| !q.hits(&l.chars().collect::<Vec<_>>()).is_empty()).map(|(i, l)| (i, l.trim().replace('\t', " "))).collect();
            if !v.is_empty() {
                list.push((f, v));
            }
        }
        self.hits = Hits { what: what.into(), scope: scope.into(), list, sel: 0, y: 0.0 };
        self.show_view(View::Search);
    }
    fn search_view(&mut self, ui: &mut Ui, r: Rect) {
        let n: usize = self.hits.list.iter().map(|f| f.1.len()).sum();
        let t = if self.hits.what.is_empty() { "No search results available. Start a search from the search dialog...".into() } else { format!("'{}' - {n} match{} in {}", self.hits.what, if n == 1 { "" } else { "es" }, self.hits.scope) };
        skin::text(ui.painter(), r.min + vec2(4.0, 8.0), Align2::LEFT_CENTER, &t, skin::ide_font(), Color32::BLACK);
        let b = Rect::from_min_max(r.min + vec2(0.0, 17.0), r.max);
        let rows = n + self.hits.list.len();
        if ui.rect_contains_pointer(b) {
            self.hits.y -= ui.input(|i| i.smooth_scroll_delta().y);
        }
        self.hits.y = self.hits.y.clamp(0.0, (rows as f32 * 16.0 + 4.0 - b.height()).max(0.0)).round();
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(b));
        let mut y = b.top() - self.hits.y;
        let (mut k, mut go) = (0, None);
        for (f, v) in &self.hits.list {
            let nm = f.file_name().unwrap_or_default().to_string_lossy().to_string();
            ui::tree_row(ui, ("hit-f", f), Rect::from_min_size(pos2(b.left(), y), vec2(b.width(), 16.0)), 0, Some(true), file_icon(&nm), &format!("{nm} ({} match{})", v.len(), if v.len() == 1 { "" } else { "es" }), false, skin::ide_font());
            y += 16.0;
            for (l, t) in v {
                if y > b.top() - 16.0 && y < b.bottom() {
                    let (_, q) = ui::tree_row(ui, ("hit", k), Rect::from_min_size(pos2(b.left(), y), vec2(b.width(), 16.0)), 1, None, "eclipse.search/full/obj16/line_match", &format!("{}: {t}", l + 1), k == self.hits.sel, skin::ide_font());
                    if q.clicked() {
                        go = Some((k, f.clone(), *l));
                    }
                }
                y += 16.0;
                k += 1;
            }
        }
        ui.set_clip_rect(clip);
        scroll::bar(ui, "hits", Rect::from_min_max(pos2(r.right() - BAR, b.top()), r.max), true, rows as f32 * 16.0 + 4.0, b.height(), 16.0, &mut self.hits.y);
        if let Some((k, f, l)) = go.filter(|_| self.live()) {
            self.hits.sel = k;
            self.open_file(&f, Some(l));
        }
    }

    // ---------------------------------------------------------------- cây project
    fn project_view(&mut self, ui: &mut Ui, r: Rect) {
        let live = self.live();
        let head = Rect::from_min_size(r.min, vec2(r.width(), 28.0));
        ui::header(ui, head);
        let p = ui.painter().clone();
        skin::text(&p, head.min + vec2(9.0, 14.0), Align2::LEFT_CENTER, "Target", skin::ide_font(), Color32::BLACK);
        let cb = Rect::from_min_max(head.min + vec2(49.0, 4.0), pos2(head.right() - 8.0, head.top() + 24.0));
        p.rect(cb, 0.0, if self.proj.is_some() { Color32::WHITE } else { hex(0xf0f0f0) }, Stroke::new(1.0, hex(0xadadad)), egui::StrokeKind::Inside);
        let a = pos2(cb.right() - 10.0, cb.center().y);
        p.add(egui::Shape::line(vec![a + vec2(-4.0, -2.0), a + vec2(0.0, 2.0), a + vec2(4.0, -2.0)], Stroke::new(1.2, hex(0x505050))));
        let Some(proj) = &self.proj else { return };
        skin::text(&p, pos2(cb.left() + 4.0, cb.center().y), Align2::LEFT_CENTER, proj.target().get("name"), FontId::proportional(13.0), Color32::BLACK);
        if ui.interact(cb, Id::unique("target-combo"), Sense::click()).clicked() && live {
            let cur = proj.target().get("name").to_string();
            let v = proj.targets().iter().map(|t| MenuItem::new(&format!("target:{t}"), t).check(*t == cur)).collect();
            self.context(cb.left_bottom(), v);
            return;
        }
        if self.link_ed {
            if let Some(e) = self.ed_ref() {
                // so không phân biệt hoa thường thay vì dò đĩa ở mỗi khung hình
                let at = e.path.to_string_lossy().to_lowercase();
                let rel = proj.files().find(|f| f.get("type") != "2" && model::normal(&proj.dir.join(f.get("path").replace('\\', "/"))).to_string_lossy().to_lowercase() == at).map(|f| f.get("name").to_string());
                if let Some(s) = rel {
                    let mut k = String::new();
                    let parts: Vec<&str> = s.split('/').collect();
                    for x in &parts[..parts.len() - 1] {
                        k = if k.is_empty() { x.to_string() } else { format!("{k}/{x}") };
                        self.tree_open.insert(k.clone());
                    }
                    self.tree_sel = vec![s];
                }
            }
        }
        let proj = self.proj.as_ref().unwrap();
        let mut rows: Vec<(usize, Entry)> = vec![(0, Entry { name: proj.name().into(), path: String::new(), dir: true, kids: vec![] })];
        fn walk(v: Vec<Entry>, d: usize, open: &HashSet<String>, out: &mut Vec<(usize, Entry)>) {
            for mut e in v {
                let kids = std::mem::take(&mut e.kids);
                let show = e.dir && open.contains(&e.path);
                // nhớ thư mục có con hay không qua phần kids giả
                if !kids.is_empty() {
                    e.kids = vec![Entry { name: String::new(), path: String::new(), dir: false, kids: vec![] }];
                }
                out.push((d, e));
                if show {
                    walk(kids, d + 1, open, out);
                }
            }
        }
        if self.tree_open.contains("") {
            walk(proj.tree(), 1, &self.tree_open, &mut rows);
        }
        let b = Rect::from_min_max(pos2(r.left(), head.bottom() + 1.0), r.max);
        let total = rows.len() as f32 * 16.0 + 4.0;
        if live && self.focus == Slot::Left {
            if let Some(k) = [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight, Key::Home, Key::End, Key::Enter].into_iter().find(|&k| crate::press(ui.ctx(), egui::Modifiers::NONE, k)) {
                let at = self.tree_sel.last().and_then(|s| rows.iter().position(|r| r.1.path == *s));
                if let Some(i) = self.tree_key(k, at, &rows) {
                    self.tree_sel = vec![rows[i].1.path.clone()];
                    let (y, h) = (i as f32 * 16.0, (b.height() - 20.0).max(0.0));
                    let s = self.scroll("tree");
                    *s = s.clamp((y - h).max(0.0), y);
                }
                // cây vừa mở hay đóng nhánh thì khung hình sau mới vẽ đúng
                ui.ctx().request_repaint();
            }
        }
        let y0 = self.list_scroll(ui, "tree", b, total);
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(b));
        let bg = ui.interact(b, Id::unique("tree-bg"), Sense::click());
        let mut act = None;
        for (i, (d, e)) in rows.iter().enumerate() {
            let row = Rect::from_min_size(pos2(b.left(), y0 + i as f32 * 16.0), vec2(b.width(), 16.0));
            if row.bottom() < b.top() || row.top() > b.bottom() {
                continue;
            }
            let open = (i == 0 || e.dir && !e.kids.is_empty()).then(|| self.tree_open.contains(&e.path));
            let ic = if i == 0 { "coocox.builder.ui/prj_obj" } else if e.dir { "coocox.builder.ui/folder_obj" } else { file_icon(&e.name) };
            let sel = self.tree_sel.contains(&e.path);
            let (tog, q) = ui::tree_row(ui, ("tree", &e.path, e.dir), row, *d, open, ic, &e.name, sel, skin::ide_font());
            if tog || q.double_clicked() && e.dir {
                act = Some((0, e.clone()));
            } else if q.double_clicked() {
                act = Some((1, e.clone()));
            } else if q.secondary_clicked() {
                act = Some((2, e.clone()));
            } else if q.clicked() {
                act = Some((3, e.clone()));
            }
        }
        ui.set_clip_rect(clip);
        if !live {
            return;
        }
        if bg.clicked() && act.is_none() {
            self.tree_sel.clear();
        }
        match act {
            Some((0, e)) if !self.tree_open.remove(&e.path) => drop(self.tree_open.insert(e.path)),
            Some((1, e)) => {
                self.tree_sel = vec![e.path];
                self.view_cmd("tree-open");
            }
            Some((3, e)) => {
                if ui.input(|i| i.modifiers.command) {
                    if let Some(i) = self.tree_sel.iter().position(|x| *x == e.path) {
                        self.tree_sel.remove(i);
                    } else {
                        self.tree_sel.push(e.path);
                    }
                } else {
                    self.tree_sel = vec![e.path];
                }
            }
            Some((2, e)) => {
                if !self.tree_sel.contains(&e.path) {
                    self.tree_sel = vec![e.path.clone()];
                }
                let i = MenuItem::new;
                let ic = |id: &str, l: &str, x: &str| MenuItem::new(id, l).icon(&format!("coide/{x}"));
                let idle = !self.busy && !self.debugging;
                let mut v = vec![
                    ic("config", "Configuration", "coocox.builder.ui/setting2"),
                    ic("target", "Target Manage ...", "coocox.builder.ui/tt_m"),
                    MenuItem::sep(),
                    ic("build", "Build\tF7", "coocox.builder.ui/build").on(idle),
                    ic("rebuild", "ReBuild\tCtrl+R", "coocox.builder.ui/build_re").on(idle),
                    MenuItem::sep(),
                    i("add-group", "Add Group"),
                    i("add-files", "Add Files"),
                ];
                if !e.path.is_empty() {
                    v.push(ic("delete", "Delete\tDelete", "eclipse.ui/full/etool16/delete_edit"));
                }
                v.extend([MenuItem::sep(), i("new-file", "New File\tCtrl+Shift+N"), MenuItem::sep()]);
                if e.path.is_empty() {
                    v.extend([i("close-project", "Close Project"), MenuItem::sep()]);
                }
                v.extend([
                    i("rename", "Rename\tF2").on(!e.path.is_empty()),
                    ic("refresh", "Refresh\tF5", "coocox.builder.ui/refresh"),
                    MenuItem::sep(),
                    i("properties", "Properties\tAlt+Enter"),
                    MenuItem::sep(),
                    ic("upload", "Upload Driver", "coocox.builder.ui/component_upload"),
                    ic("upload", "Upload Example", "coocox.builder.ui/component_upload"),
                ]);
                let at = ui.input(|i| i.pointer.interact_pos()).unwrap_or(r.min);
                self.context(at, v);
            }
            _ => {}
        }
    }
    /// Phím mũi tên trong cây; trả về dòng được chọn.
    fn tree_key(&mut self, k: Key, at: Option<usize>, rows: &[(usize, Entry)]) -> Option<usize> {
        let Some(i) = at else { return Some(0) };
        let (d, e) = &rows[i];
        let kids = i == 0 || e.dir && !e.kids.is_empty();
        let open = kids && self.tree_open.contains(&e.path);
        match k {
            Key::ArrowUp => Some(i.saturating_sub(1)),
            Key::ArrowDown => Some((i + 1).min(rows.len() - 1)),
            Key::Home => Some(0),
            Key::End => Some(rows.len() - 1),
            Key::ArrowRight if open => Some((i + 1).min(rows.len() - 1)),
            Key::ArrowLeft if !open => rows[..i].iter().rposition(|r| r.0 < *d),
            Key::Enter if !e.dir => {
                self.view_cmd("tree-open");
                None
            }
            // mở hoặc đóng nhánh
            _ => {
                if kids && !self.tree_open.remove(&e.path) {
                    self.tree_open.insert(e.path.clone());
                }
                None
            }
        }
    }
    pub fn sel_is_dir(&self) -> bool {
        fn find<'a>(v: &'a [Entry], p: &str) -> Option<&'a Entry> {
            v.iter().find_map(|e| if e.path == p { Some(e) } else { find(&e.kids, p) })
        }
        match (self.tree_sel.last(), &self.proj) {
            (Some(s), Some(p)) => s.is_empty() || find(&p.tree(), s).is_some_and(|e| e.dir),
            _ => false,
        }
    }
    /// Đường dẫn thật của mục đang chọn trong cây.
    pub fn sel_path(&self) -> Option<PathBuf> {
        let (p, s) = (self.proj.as_ref()?, self.tree_sel.last()?);
        Some(if s.is_empty() { p.dir.clone() } else { p.real(s) })
    }
    /// Nhóm sẽ nhận file mới: chính nhóm đang chọn hoặc nhóm chứa file đang chọn.
    pub fn sel_group(&self) -> String {
        match self.tree_sel.last() {
            Some(s) if self.sel_is_dir() => s.clone(),
            Some(s) => s.rsplit_once('/').map_or(String::new(), |x| x.0.into()),
            None => String::new(),
        }
    }
    pub fn new_file(&mut self) {
        let Some(p) = &self.proj else { return };
        let g = self.sel_group();
        let d = if g.is_empty() || !p.dir.join(&g).is_dir() { p.dir.clone() } else { p.dir.join(&g) };
        let Some(mut f) = winkit::FileDialog::new().set_title("Create a new file resource and add to project view").set_directory(d).add_filter("*.c", &["c"]).add_filter("*.h", &["h"]).add_filter("*.*", &["*"]).save_file() else { return };
        if f.extension().is_none() {
            f.set_extension("c");
        }
        if !f.exists() {
            if let Err(e) = std::fs::write(&f, "") {
                return self.error("Create New File", e.to_string());
            }
        }
        if let Err(e) = self.proj.as_mut().unwrap().add_file(&g, &f) {
            return self.error("Create New File", format!("{e:#}"));
        }
        self.save_project();
        self.tree_open.insert(g);
        self.open_file(&f, None);
        self.reload_syms();
    }
    pub fn add_files(&mut self) {
        let g = self.sel_group();
        let p = self.proj.as_mut().unwrap();
        let t = format!("Add Files to - {}", if g.is_empty() { p.name() } else { &g });
        if let Some(v) = winkit::FileDialog::new().set_title(t).set_directory(&p.dir).pick_files() {
            let bad: Vec<String> = v.iter().filter_map(|f| p.add_file(&g, f).err()).map(|e| format!("{e:#}")).collect();
            self.tree_open.insert(g);
            self.save_project();
            self.reload_syms();
            if !bad.is_empty() {
                self.error("Add Files", bad.join("\n"));
            }
        }
    }
    pub fn delete_sel(&mut self) {
        let v: Vec<String> = self.tree_sel.iter().filter(|s| !s.is_empty()).cloned().collect();
        if v.is_empty() {
            return;
        }
        let what = if v.len() == 1 { format!("'{}'", v[0].rsplit('/').next().unwrap()) } else { format!("these {} resources", v.len()) };
        self.ask("Delete Resources", format!("Are you sure you want to remove {what} from the project?\n\n(File trên đĩa vẫn được giữ lại.)"), move |a| {
            if let Some(p) = &mut a.proj {
                v.iter().for_each(|s| drop(p.remove(s)));
            }
            a.tree_sel.clear();
            a.save_project();
            a.reload_syms();
        });
    }
}
use clip as clip_to;

/// So tên file với mẫu có * và ?.
pub fn glob(p: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (p.to_lowercase().chars().collect(), s.to_lowercase().chars().collect());
    fn go(p: &[char], s: &[char]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some('*'), _) => go(&p[1..], s) || !s.is_empty() && go(p, &s[1..]),
            (Some('?'), Some(_)) => go(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a == b => go(&p[1..], &s[1..]),
            _ => false,
        }
    }
    go(&p, &s)
}
fn files_in(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { files_in(&p, out) } else { out.push(p) }
    }
}
