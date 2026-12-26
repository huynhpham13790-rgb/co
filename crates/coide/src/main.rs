//! CooCox CoIDE 1.7.8 cho Linux: cùng bố cục, menu, phím tắt và cách làm việc với bản Windows.
mod build;
mod config;
mod dbgui;
mod debug;
mod dialogs;
mod editor;
mod lex;
mod model;
mod run;
mod text;
mod ui;
mod views;
mod xml;

use editor::FileEd;
use egui::{pos2, vec2, Align2, Color32, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, Ui};
use model::{Index, Project};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        mpsc::{channel, Receiver, Sender},
        Arc,
    },
};
use ui::hex;
use winkit::{assets, message_box, skin, Answer, Buttons, MenuItem, MenuState, MsgBox, MsgIcon, Skin};

pub type Act = Box<dyn FnOnce(&mut App) + Send>;
/// Việc làm sau khi trả lời hộp hỏi; tham số là Yes hay No.
type Reply = Box<dyn FnOnce(&mut App, bool) + Send>;

/// Gửi việc từ luồng nền về giao diện.
#[derive(Clone)]
pub struct Post {
    tx: Sender<Act>,
    ctx: egui::Context,
}
impl Post {
    pub fn send(&self, f: impl FnOnce(&mut App) + Send + 'static) {
        let _ = self.tx.send(Box::new(f));
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
pub struct Cfg {
    pub gcc: Option<PathBuf>,
    pub workspace: Option<PathBuf>,
    pub recent: Vec<PathBuf>,
    /// Project mở lại khi khởi động.
    pub last: Option<PathBuf>,
    /// Breakpoint theo file: (đường dẫn, dòng, bật).
    pub bps: Vec<Bp>,
    pub skip_bps: bool,
    pub exprs: Vec<String>,
    // Preferences > General
    pub tab_width: usize,
    pub spaces_for_tabs: bool,
    pub line_numbers: bool,
    /// Cỡ chữ editor, tính bằng point như Eclipse.
    pub font_size: usize,
    pub mark_occurrences: bool,
    /// File cứu được ở lần chương trình thoát đột ngột, chờ báo cho người dùng.
    pub rescued: Vec<PathBuf>,
}
impl Default for Cfg {
    fn default() -> Self {
        Cfg { gcc: None, workspace: None, recent: vec![], last: None, bps: vec![], skip_bps: false, exprs: vec![], tab_width: 4, spaces_for_tabs: false, line_numbers: true, font_size: 10, mark_occurrences: true, rescued: vec![] }
    }
}
impl Cfg {
    pub fn look(&self) -> editor::Look {
        editor::Look { size: self.font_size.clamp(6, 72) as f32 * 1.3, tab: self.tab_width.clamp(1, 16), soft: self.spaces_for_tabs, nums: self.line_numbers }
    }
}
#[derive(serde::Serialize, serde::Deserialize, Clone, PartialEq, Debug)]
pub struct Bp {
    pub file: PathBuf,
    /// Đánh số từ 0.
    pub line: usize,
    pub on: bool,
}

pub enum Page {
    Welcome,
    Repo,
    Config(Box<config::Config>),
    File(Box<FileEd>),
}
impl Page {
    /// Tên riêng của trang, không đổi khi thứ tự tab đổi.
    fn key(&self) -> PathBuf {
        match self {
            Page::Welcome => "welcome".into(),
            Page::Repo => "repo".into(),
            Page::Config(_) => "config".into(),
            Page::File(f) => f.path.clone(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum View {
    Components,
    Project,
    Help,
    Outline,
    Peripherals,
    Breakpoints,
    Console,
    Search,
    Debug,
    Semihosting,
    Variables,
    Expressions,
    Memory,
    MemoryBrowser,
    Disassembly,
    Registers,
    Examples,
}
impl View {
    fn icon(self) -> &'static str {
        match self {
            View::Components => "coocox.builder.ui/component_view",
            View::Project => "coocox.builder.ui/project_view",
            View::Help => "coocox.builder.ui/help_view",
            View::Outline => "coocox.builder.ui/outline-view",
            View::Peripherals => "coocox.builder.ui/peripherals",
            View::Breakpoints => "eclipse.debug.ui/full/eview16/breakpoint_view",
            View::Console => "eclipse.ui.console/full/eview16/console_view",
            View::Search => "eclipse.search/full/eview16/searchres",
            View::Debug => "eclipse.debug.ui/full/eview16/debug_view",
            View::Semihosting => "coocox.codebugger.trace.ui/viewImage/tracecontrol_view",
            View::Variables => "eclipse.debug.ui/full/eview16/variable_view",
            View::Expressions => "eclipse.debug.ui/full/eview16/watchlist_view",
            View::Memory => "eclipse.debug.ui/full/eview16/memory_view",
            View::MemoryBrowser => "coocox.codebugger.configuration/viewImage/memorybrowser_view",
            View::Disassembly => "eclipse.cdt.dsf.ui/disassembly",
            View::Registers => "eclipse.debug.ui/full/eview16/register_view",
            View::Examples => "coocox.builder.ui/dot2",
        }
    }
}

/// Chỗ đặt nhóm khung nhìn trong cửa sổ.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    LeftTop,
    Left,
    Top,
    Editor,
    Right,
    Bottom,
    Bottom2,
}
const SLOTS: [Slot; 7] = [Slot::LeftTop, Slot::Left, Slot::Top, Slot::Editor, Slot::Right, Slot::Bottom, Slot::Bottom2];

/// Cách bày cửa sổ (perspective).
#[derive(Clone)]
pub struct Persp {
    pub v: [Vec<View>; 7],
    pub act: [usize; 7],
    pub min: [bool; 7],
    pub max: Option<Slot>,
    left: f32,
    right: f32,
    comp: f32,
    top: f32,
    bottom: f32,
    split: f32,
}
impl Persp {
    fn edit() -> Self {
        let mut p = Persp { v: Default::default(), act: [0; 7], min: [false; 7], max: None, left: 221.0, right: 221.0, comp: 0.37, top: 0.3, bottom: 0.3, split: 0.5 };
        p.v[Slot::LeftTop as usize] = vec![View::Components];
        p.v[Slot::Left as usize] = vec![View::Project];
        p.v[Slot::Right as usize] = vec![View::Help];
        p
    }
    fn debug() -> Self {
        let mut p = Persp { left: 260.0, right: 330.0, ..Self::edit() };
        p.v[Slot::LeftTop as usize] = vec![];
        p.v[Slot::Right as usize] = vec![View::Disassembly, View::Outline, View::Registers, View::Peripherals];
        p.act[Slot::Right as usize] = 0;
        p.v[Slot::Bottom as usize] = vec![View::Console, View::Debug, View::Breakpoints];
        p.act[Slot::Bottom as usize] = 1;
        p.v[Slot::Bottom2 as usize] = vec![View::Semihosting, View::Variables, View::Expressions, View::Memory, View::MemoryBrowser];
        p.act[Slot::Bottom2 as usize] = 1;
        p
    }
    fn home(dbg: bool, v: View) -> Slot {
        match v {
            View::Components => Slot::LeftTop,
            View::Project => Slot::Left,
            View::Examples => Slot::Top,
            View::Console | View::Search | View::Debug => Slot::Bottom,
            View::Breakpoints if dbg => Slot::Bottom,
            View::Semihosting | View::Variables | View::Expressions | View::Memory | View::MemoryBrowser => Slot::Bottom2,
            _ => Slot::Right,
        }
    }
    fn find(&self, v: View) -> Option<(usize, usize)> {
        (0..7).find_map(|s| self.v[s].iter().position(|x| *x == v).map(|i| (s, i)))
    }
}

pub struct App {
    pub cfg: Cfg,
    pub ix: Arc<Index>,
    pub root: PathBuf,
    pub proj: Option<Project>,
    pub pages: Vec<Page>,
    pub cur: usize,
    pub focus: Slot,
    pub persp: [Persp; 2],
    pub debugging: bool,
    menu: MenuState,
    ctx_menu: MenuState,
    ctx_items: Vec<MenuItem>,
    pub msg: Option<MsgBox>,
    pending: Option<Reply>,
    pub dlg: Option<dialogs::Dlg>,
    pub find: Option<dialogs::FindBox>,
    /// Lần tìm cuối trong hộp Find/Replace: điều kiện, chữ thay.
    pub found: (text::Find, String),
    pub syms: Arc<lex::Syms>,
    pub con: views::Console,
    pub semi: views::Console,
    pub hits: views::Hits,
    /// Lỗi và cảnh báo của lần build cuối theo file, để file mở sau vẫn có dấu.
    pub marks: HashMap<PathBuf, Vec<(usize, bool, String)>>,
    pub tree_open: HashSet<String>,
    pub tree_sel: Vec<String>,
    pub tree_y: f32,
    pub link_ed: bool,
    pub repo: views::Repo,
    pub example: Option<i64>,
    pub help: Vec<(i64, String)>,
    pub help_at: usize,
    pub scrolls: HashMap<&'static str, f32>,
    pub outline_sort: bool,
    pub outline_hide: [bool; 3],
    pub ses: Option<debug::Session>,
    pub dv: dbgui::DbgView,
    /// Đang build hoặc nạp chip.
    pub busy: bool,
    pub post: Post,
    rx: Receiver<Act>,
    hist: Vec<(PathBuf, usize)>,
    hist_at: usize,
    last_edit: Option<(PathBuf, usize)>,
    title: String,
    checked: std::time::Instant,
    /// Lúc người dùng bấm đóng cửa sổ, và đã xong mọi câu hỏi.
    closing: Option<std::time::Instant>,
    quit: bool,
}

impl App {
    fn new(ctx: &egui::Context, cfg: Cfg, root: PathBuf, open: Option<PathBuf>) -> Self {
        let ix = Index::load(&root);
        let (tx, rx) = channel();
        let mut a = App {
            ix: Arc::new(ix.as_ref().map(|_| ()).map_or_else(|_| Index::default(), |_| Index::load(&root).unwrap_or_default())),
            root,
            proj: None,
            pages: vec![Page::Welcome],
            cur: 0,
            focus: Slot::Editor,
            persp: [Persp::edit(), Persp::debug()],
            debugging: false,
            menu: MenuState::default(),
            ctx_menu: MenuState::default(),
            ctx_items: vec![],
            msg: None,
            pending: None,
            dlg: None,
            find: None,
            found: (text::Find { wrap: true, ..Default::default() }, String::new()),
            syms: Default::default(),
            con: views::Console::default(),
            semi: views::Console::default(),
            hits: Default::default(),
            marks: HashMap::new(),
            tree_open: HashSet::new(),
            tree_sel: vec![],
            tree_y: 0.0,
            link_ed: false,
            repo: Default::default(),
            example: None,
            help: vec![],
            help_at: 0,
            scrolls: HashMap::new(),
            outline_sort: false,
            outline_hide: [false; 3],
            ses: None,
            dv: Default::default(),
            busy: false,
            post: Post { tx, ctx: ctx.clone() },
            rx,
            hist: vec![],
            hist_at: 0,
            last_edit: None,
            title: String::new(),
            checked: std::time::Instant::now(),
            closing: None,
            quit: false,
            cfg,
        };
        if let Err(e) = ix {
            a.warn("CoIDE", format!("Chưa có kho component ({e:#}).\n\nChạy stm32-setup một lần để lấy kho và biểu tượng từ bộ cài gốc của lớp."));
        }
        if let Some(p) = open.or(a.cfg.last.clone()).filter(|p| p.is_file()) {
            a.open_project(&p);
        }
        a.cfg.rescued.retain(|f| f.is_file());
        if !a.cfg.rescued.is_empty() && a.msg.is_none() {
            let v = std::mem::take(&mut a.cfg.rescued);
            a.store();
            let l: String = v.iter().map(|f| format!("\n{}", f.display())).collect();
            a.ask("Recovered files", format!("Lần trước chương trình thoát đột ngột. Phần code chưa lưu đã được ghi vào:\n{l}\n\nMở các file này bây giờ?"), move |a| v.iter().for_each(|f| a.open_file(f, None)));
        }
        a
    }
    /// Chương trình sắp thoát vì lỗi: cứu mọi file chưa lưu.
    fn rescue(&mut self) {
        let v = editor::rescue(self.pages.iter().filter_map(|p| if let Page::File(f) = p { Some(&**f) } else { None }), &assets::config_dir());
        if !v.is_empty() {
            v.iter().for_each(|f| eprintln!("đã cứu: {}", f.display()));
            self.files().for_each(|f| f.text.mark_saved());
            self.cfg.rescued.extend(v);
            self.store();
        }
    }

    // ------------------------------------------------------------ tiện ích
    pub fn warn(&mut self, title: &str, text: impl Into<String>) {
        self.msg = Some(MsgBox::new(MsgIcon::Warning, title, text));
    }
    pub fn error(&mut self, title: &str, text: impl Into<String>) {
        self.msg = Some(MsgBox::new(MsgIcon::Error, title, text));
    }
    /// Hỏi Yes/No rồi làm tiếp nếu đồng ý.
    pub fn ask(&mut self, title: &str, text: impl Into<String>, f: impl FnOnce(&mut App) + Send + 'static) {
        self.msg = Some(MsgBox::ask(title, text, "ask"));
        self.pending = Some(Box::new(|a, yes| if yes { f(a) }));
    }
    /// Hỏi Yes/No/Cancel; Cancel thì không làm gì.
    pub fn ask3(&mut self, title: &str, text: impl Into<String>, f: impl FnOnce(&mut App, bool) + Send + 'static) {
        self.msg = Some(MsgBox::ask(title, text, "ask").buttons(Buttons::YesNoCancel, "ask"));
        self.pending = Some(Box::new(f));
    }
    pub fn p(&mut self) -> &mut Persp {
        &mut self.persp[self.debugging as usize]
    }
    pub fn show_view(&mut self, v: View) {
        let dbg = self.debugging;
        let p = self.p();
        let (s, i) = p.find(v).unwrap_or_else(|| {
            let s = Persp::home(dbg, v) as usize;
            p.v[s].push(v);
            (s, p.v[s].len() - 1)
        });
        p.act[s] = i;
        p.min[s] = false;
        if p.max.is_some_and(|m| m as usize != s) {
            p.max = None;
        }
    }
    pub fn hide_view(&mut self, v: View) {
        for p in &mut self.persp {
            if let Some((s, i)) = p.find(v) {
                p.v[s].remove(i);
                p.act[s] = p.act[s].min(p.v[s].len().saturating_sub(1));
                if p.v[s].is_empty() && p.max == Some(SLOTS[s]) {
                    p.max = None;
                }
            }
        }
    }
    pub fn scroll(&mut self, k: &'static str) -> &mut f32 {
        self.scrolls.entry(k).or_default()
    }
    pub fn context(&mut self, at: Pos2, items: Vec<MenuItem>) {
        self.ctx_items = items;
        self.ctx_menu.popup_at(at);
    }
    pub fn workspace(&self) -> PathBuf {
        self.cfg.workspace.clone().unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("CoIDE/workspace"))
    }
    pub fn mcu(&self) -> Option<&model::Mcu> {
        self.ix.mcu(self.proj.as_ref()?.device().0)
    }

    // ------------------------------------------------------------ trang
    pub fn ed(&mut self) -> Option<&mut FileEd> {
        match self.pages.get_mut(self.cur) {
            Some(Page::File(f)) => Some(f),
            _ => None,
        }
    }
    pub fn ed_ref(&self) -> Option<&FileEd> {
        match self.pages.get(self.cur) {
            Some(Page::File(f)) => Some(f),
            _ => None,
        }
    }
    pub fn files(&mut self) -> impl Iterator<Item = &mut FileEd> {
        self.pages.iter_mut().filter_map(|p| if let Page::File(f) = p { Some(&mut **f) } else { None })
    }
    pub fn show_page(&mut self, same: impl Fn(&Page) -> bool, make: impl FnOnce(&App) -> Page) {
        let i = self.pages.iter().position(same).unwrap_or_else(|| {
            let p = make(self);
            self.pages.push(p);
            self.pages.len() - 1
        });
        self.cur = i;
        self.focus = Slot::Editor;
        let p = self.p();
        p.min[Slot::Editor as usize] = false;
        if p.max.is_some_and(|m| m != Slot::Editor) {
            p.max = None;
        }
    }
    pub fn open_file(&mut self, f: &Path, line: Option<usize>) {
        let f = model::normal(f);
        if !self.pages.iter().any(|p| matches!(p, Page::File(e) if e.path == f)) {
            match FileEd::open(f.clone(), f.file_name().unwrap_or_default().to_string_lossy().into()) {
                Ok(mut e) => {
                    e.marks = self.marks.get(&f).cloned().unwrap_or_default();
                    self.pages.push(Page::File(Box::new(e)));
                }
                Err(e) => return self.error("Problem Occurred", format!("Unable to open editor: {}\n\n{e}", f.display())),
            }
        }
        self.show_page(|p| matches!(p, Page::File(e) if e.path == f), |_| Page::Welcome);
        if let (Some(l), Some(e)) = (line, self.ed()) {
            e.go_line(l);
        }
        if self.p().find(View::Outline).is_none() && !self.debugging {
            self.p().v[Slot::Right as usize].push(View::Outline);
            self.show_view(View::Outline);
        }
        self.post.ctx.memory_mut(|m| m.request_focus(editor::id_of(&f)));
        self.mark(f, line.unwrap_or(0));
    }
    /// Ghi vị trí vào lịch sử Back/Forward.
    fn mark(&mut self, f: PathBuf, l: usize) {
        if self.hist.get(self.hist_at).is_some_and(|h| h.0 == f && h.1.abs_diff(l) < 5) {
            return;
        }
        self.hist.truncate(self.hist_at + 1);
        self.hist.push((f, l));
        self.hist_at = self.hist.len() - 1;
    }
    fn travel(&mut self, d: isize) {
        let at = self.hist_at as isize + d;
        if at < 0 || at as usize >= self.hist.len() {
            return;
        }
        if let Some(e) = self.ed_ref() {
            let h = (e.path.clone(), e.text.cur.0);
            if self.hist[self.hist_at].0 == h.0 {
                self.hist[self.hist_at] = h;
            }
        }
        self.hist_at = at as usize;
        let (f, l) = self.hist[self.hist_at].clone();
        let keep = self.hist.clone();
        self.open_file(&f, Some(l));
        self.hist = keep;
        self.hist_at = at as usize;
    }
    pub fn close_page(&mut self, i: usize) {
        let Some(p) = self.pages.get(i) else { return };
        let k = p.key();
        if matches!(p, Page::File(f) if f.text.dirty()) {
            self.cur = i;
        }
        self.ask_save(vec![k.clone()], move |a| {
            if let Some(i) = a.pages.iter().position(|p| p.key() == k) {
                a.drop_page(i);
            }
        });
    }
    /// Đóng mọi tab, hoặc mọi tab trừ tab đang mở.
    pub fn close_pages(&mut self, others: bool) {
        let keep = self.pages.get(self.cur).filter(|_| others).map(Page::key);
        let v = self.pages.iter().map(Page::key).filter(|k| Some(k) != keep.as_ref()).collect::<Vec<_>>();
        self.ask_save(v.clone(), move |a| {
            for k in v {
                if let Some(i) = a.pages.iter().position(|p| p.key() == k) {
                    a.drop_page(i);
                }
            }
        });
    }
    fn drop_page(&mut self, i: usize) {
        if let Page::File(f) = self.pages.remove(i) {
            if self.marks.contains_key(&f.path) {
                self.marks.insert(f.path, f.marks);
            }
        }
        if self.cur >= i && self.cur > 0 {
            self.cur -= 1;
        }
    }
    /// Các file đang mở chưa lưu.
    pub fn dirty(&mut self) -> Vec<PathBuf> {
        self.files().filter(|f| f.text.dirty()).map(|f| f.path.clone()).collect()
    }
    /// Sắp bỏ các file trong v: file nào chưa lưu thì hỏi Save Resource rồi mới làm tiếp, Cancel thì thôi.
    pub fn ask_save(&mut self, v: Vec<PathBuf>, then: impl FnOnce(&mut App) + Send + 'static) {
        let t: Vec<String> = self.files().filter(|f| f.text.dirty() && v.contains(&f.path)).map(|f| f.title.clone()).collect();
        let t = match &t[..] {
            [] => return then(self),
            [t] => format!("'{t}' has been modified. Save changes?"),
            _ => format!("Some files have been modified. Save changes?\n\n{}", t.join("\n")),
        };
        self.ask3("Save Resource", t, move |a, yes| if yes { a.save_then(v, Box::new(then)) } else { then(a) });
    }
    /// Lưu những file chưa lưu trong v rồi làm tiếp. File bị chương trình khác sửa thì hỏi trước khi đè.
    /// Không đồng ý hoặc không ghi được thì dừng lại, code vẫn còn trong editor.
    pub fn save_then(&mut self, v: Vec<PathBuf>, then: Act) {
        let next = self.files().find(|f| f.text.dirty() && v.contains(&f.path)).map(|f| (f.path.clone(), f.title.clone(), f.mtime));
        let Some((p, t, was)) = next else { return then(self) };
        let now = editor::mtime(&p);
        if now.is_some() && now != was {
            let name = self.proj.as_ref().map_or(String::new(), |p| format!("{}/", p.name()));
            return self.ask("Update conflict", format!("The file '{name}{t}' has been changed on the file system. Do you want to overwrite the changes made on the file system?"), move |a| {
                if a.write_file(&p) {
                    a.save_then(v, then);
                }
            });
        }
        if self.write_file(&p) {
            self.save_then(v, then);
        }
    }
    fn write_file(&mut self, p: &Path) -> bool {
        let Some(f) = self.files().find(|f| f.path == p) else { return false };
        if let Err(e) = f.save() {
            self.error("Save Problems", format!("Could not save file {}.\n\n{e}", p.display()));
            return false;
        }
        self.store();
        self.reload_syms();
        true
    }
    /// File from vừa đổi tên thành to.
    pub fn moved(&mut self, from: &Path, to: &Path) {
        for h in self.hist.iter_mut().chain(&mut self.last_edit).filter(|h| h.0 == from) {
            h.0 = to.into();
        }
        for h in self.hits.list.iter_mut().filter(|h| h.0 == from) {
            h.0 = to.into();
        }
        if let Some(v) = self.marks.remove(from) {
            self.marks.insert(to.into(), v);
        }
    }
    /// Dời breakpoint, dấu lỗi, kết quả tìm kiếm theo các dòng vừa thêm hoặc xóa trong editor.
    pub fn follow_edits(&mut self) {
        for p in &mut self.pages {
            let Page::File(f) = p else { continue };
            let ed = f.text.take_edits();
            if ed.is_empty() {
                continue;
            }
            let mv = |l: &mut usize| match ed.iter().try_fold(*l, |l, e| e.line(l)) {
                Some(n) => {
                    *l = n;
                    true
                }
                None => false,
            };
            f.marks.retain_mut(|m| mv(&mut m.0));
            self.cfg.bps.retain_mut(|b| b.file != f.path || mv(&mut b.line));
            self.cfg.bps.dedup_by(|a, b| a.file == b.file && a.line == b.line);
            for h in self.hits.list.iter_mut().filter(|h| h.0 == f.path) {
                h.1.retain_mut(|l| mv(&mut l.0));
            }
            for h in self.hist.iter_mut().chain(&mut self.last_edit).chain(&mut self.dv.pc).filter(|h| h.0 == f.path) {
                mv(&mut h.1);
            }
        }
    }
    /// Đọc lại tên hàm, kiểu, macro của cả project ở luồng nền.
    pub fn reload_syms(&self) {
        let Some(p) = &self.proj else { return };
        let v = p.by_ext(&["c", "h", "cpp", "hpp"]);
        let post = self.post.clone();
        std::thread::spawn(move || {
            let s = Arc::new(lex::Syms::load(&v));
            post.send(move |a| a.syms = s);
        });
    }

    // ------------------------------------------------------------ project
    pub fn set_project(&mut self, p: Project) {
        self.close_project();
        let f = p.file();
        self.cfg.recent.retain(|x| *x != f);
        self.cfg.recent.insert(0, f.clone());
        self.cfg.recent.truncate(8);
        self.cfg.last = Some(f);
        self.tree_open = HashSet::from([String::new()]);
        self.tree_sel.clear();
        self.repo.chip = Some(p.device().0);
        self.proj = Some(p);
        self.reload_syms();
        self.store();
    }
    pub fn open_project(&mut self, f: &Path) {
        if f.extension().is_some_and(|e| e == "uvproj") {
            return self.warn("Not Support", "Bản Linux chưa chuyển được project của MDK (*.uvproj). Hãy mở file .coproj.");
        }
        match Project::open(f) {
            Ok(p) => {
                let v = self.dirty();
                self.ask_save(v, move |a| {
                    let main = p.dir.join("main.c");
                    a.set_project(p);
                    if main.is_file() {
                        a.open_file(&main, None);
                    }
                });
            }
            Err(e) => self.error("Open Project", format!("{}\n\n{e:#}", f.display())),
        }
    }
    pub fn close_project(&mut self) {
        if self.ses.is_some() {
            self.end_debug();
        }
        self.pages.retain(|p| matches!(p, Page::Welcome | Page::Repo));
        self.cur = 0;
        self.proj = None;
        self.syms = Default::default();
        self.example = None;
        self.hide_view(View::Examples);
        self.hide_view(View::Outline);
        self.con = Default::default();
        self.hide_view(View::Console);
        self.cfg.last = None;
        (self.hist, self.hist_at) = (vec![], 0);
        (self.last_edit, self.marks) = (None, HashMap::new());
    }
    pub fn store(&self) {
        // test không được đụng vào cấu hình của người dùng
        if cfg!(test) {
            return;
        }
        assets::save_config("coide.json", &self.cfg);
    }
    pub fn save_project(&mut self) {
        if let Some(Err(e)) = self.proj.as_ref().map(|p| p.save()) {
            self.error("Save Problems", format!("{e:#}"));
        }
    }

    // ------------------------------------------------------------ lệnh
    pub fn cmd(&mut self, id: &str) {
        let has = self.proj.is_some();
        match id {
            "new-project" => self.dlg = Some(dialogs::Dlg::wizard(self)),
            "new-file" if has => self.new_file(),
            "open-file" => {
                if let Some(f) = winkit::FileDialog::new().set_title("Open File").pick_file() {
                    self.open_file(&f, None);
                }
            }
            "save" => {
                if let Some(p) = self.ed_ref().map(|e| e.path.clone()) {
                    self.save_then(vec![p], Box::new(|_| {}));
                }
            }
            "save-all" => {
                let v = self.dirty();
                self.save_then(v, Box::new(|_| {}));
            }
            "save-as" => {
                let Some(e) = self.ed_ref() else { return };
                let d = winkit::FileDialog::new().set_title("Save As").set_directory(e.path.parent().unwrap_or(Path::new("/"))).set_file_name(&e.title);
                let Some(f) = d.save_file().map(|f| model::normal(&f)) else { return };
                let cur = self.cur;
                if self.pages.iter().enumerate().any(|(i, p)| i != cur && matches!(p, Page::File(x) if x.path == f)) {
                    return self.error("Save Problems", format!("{} is open in another editor. Close it first.", f.display()));
                }
                let e = self.ed().unwrap();
                let was = (std::mem::replace(&mut e.path, f.clone()), std::mem::replace(&mut e.title, f.file_name().unwrap_or_default().to_string_lossy().into()));
                if let Err(x) = e.save() {
                    (e.path, e.title) = was;
                    return self.error("Save Problems", format!("Could not save file {}.\n\n{x}", f.display()));
                }
                e.marks.clear();
                self.reload_syms();
            }
            "exit" => self.post.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            "undo" | "redo" | "cut" | "copy" | "paste" | "select-all" => self.edit_cmd(id),
            "prefs" => self.dlg = Some(dialogs::Dlg::prefs(self)),
            "repo" => self.show_page(|p| matches!(p, Page::Repo), |_| Page::Repo),
            "welcome" => self.show_page(|p| matches!(p, Page::Welcome), |_| Page::Welcome),
            "config" if has => self.show_page(|p| matches!(p, Page::Config(_)), |a| Page::Config(Box::new(config::Config::new(a)))),
            "v-project" => self.show_view(View::Project),
            "v-components" => self.show_view(View::Components),
            "v-help" => self.show_view(View::Help),
            "v-outline" => self.show_view(View::Outline),
            "v-peripherals" => self.show_view(View::Peripherals),
            "v-breakpoints" => self.show_view(View::Breakpoints),
            "v-console" => self.show_view(View::Console),
            "v-debug" => self.show_view(View::Debug),
            "v-disassembly" => self.show_view(View::Disassembly),
            "v-expressions" => self.show_view(View::Expressions),
            "v-semihosting" => self.show_view(View::Semihosting),
            "v-membrowser" => self.show_view(View::MemoryBrowser),
            "v-registers" => self.show_view(View::Registers),
            "v-variables" => self.show_view(View::Variables),
            "layout" => {
                let d = self.debugging;
                self.persp[d as usize] = if d { Persp::debug() } else { Persp::edit() };
                if !d && self.ed_ref().is_some() {
                    self.show_view(View::Outline);
                }
            }
            "open-project" => {
                let d = self.workspace();
                let f = winkit::FileDialog::new().set_title("Select Project File").set_directory(if d.is_dir() { d } else { "/".into() }).add_filter("CoIDE Project(*.coproj;*.cob)", &["coproj", "cob"]).pick_file();
                if let Some(f) = f {
                    self.open_project(&f);
                }
            }
            "close-project" if has => {
                let v = self.dirty();
                self.ask_save(v, |a| {
                    a.close_project();
                    a.store();
                });
            }
            "toolchain" => self.dlg = Some(dialogs::Dlg::toolchain(self)),
            "build" => self.build(false, None),
            "rebuild" => self.build(true, None),
            "clean" if has => self.clean(),
            "download" => self.download(None),
            "erase" => self.erase(),
            "debug" => self.start_debug(),
            "target" if has => self.dlg = Some(dialogs::Dlg::targets(self)),
            "bp" | "bp-line" => {
                if let Some(e) = self.ed_ref() {
                    let (f, l) = (e.path.clone(), e.text.cur.0);
                    self.toggle_bp(f, l);
                }
            }
            "bp-method" => {
                let Some(e) = self.ed_ref() else { return };
                let l = e.text.cur.0;
                let at = e.outline.iter().filter(|i| i.kind == lex::What::Func && i.line <= l).next_back().map(|i| i.line);
                if let Some(l) = at {
                    let f = e.path.clone();
                    self.toggle_bp(f, l);
                }
            }
            "bp-skip" => {
                self.cfg.skip_bps ^= true;
                self.push_bps();
            }
            "bp-clear" => self.ask("Remove All Breakpoints", "Are you sure you want to remove all breakpoints?", |a| {
                a.cfg.bps.clear();
                a.push_bps();
            }),
            "search" | "search-file" => self.dlg = Some(dialogs::Dlg::search(self)),
            "find" => {
                if let Some(e) = self.ed_ref() {
                    let s = e.text.selected();
                    self.find = Some(dialogs::FindBox::new(if s.contains('\n') { "" } else { &s }, &self.found));
                }
            }
            "goto-line" => self.dlg = Some(dialogs::Dlg::goto(self)),
            "quick-outline" => self.dlg = Some(dialogs::Dlg::outline(self)),
            "open-element" => self.dlg = Some(dialogs::Dlg::elements(self)),
            "decl" => {
                if let Some(e) = self.ed_ref() {
                    let (a, b) = e.text.word_at(e.text.cur);
                    let w = e.text.slice(a, b);
                    self.go_decl(&w);
                }
            }
            "source-header" => {
                let Some(e) = self.ed_ref() else { return };
                let ext = if e.path.extension().is_some_and(|x| x == "h") { "c" } else { "h" };
                let want = e.path.with_extension(ext).file_name().map(|n| n.to_owned());
                let f = self.proj.as_ref().and_then(|p| p.by_ext(&[ext]).into_iter().find(|f| f.file_name().map(|n| n.to_owned()) == want));
                if let Some(f) = f {
                    self.open_file(&f, None);
                }
            }
            "revert" => {
                let Some(e) = self.ed() else { return };
                if let Err(x) = e.reload() {
                    let t = format!("Could not read file {}.\n\n{x}", e.path.display());
                    self.error("Revert File", t);
                }
            }
            "comment" | "block" | "unblock" | "indent" | "format" => {
                if let Some(e) = self.ed() {
                    e.act(id);
                }
            }
            "occur" => {
                self.cfg.mark_occurrences ^= true;
                self.store();
            }
            "next-mark" | "prev-mark" => {
                if let Some(e) = self.ed() {
                    let l = e.text.cur.0;
                    let mut v: Vec<usize> = e.marks.iter().map(|m| m.0).collect();
                    v.sort();
                    let to = if id == "next-mark" { v.iter().find(|&&x| x > l).or(v.first()) } else { v.iter().rev().find(|&&x| x < l).or(v.last()) };
                    if let Some(&l) = to {
                        e.go_line(l);
                    }
                }
            }
            "last-edit" => {
                if let Some((f, l)) = self.last_edit.clone() {
                    self.open_file(&f, Some(l));
                }
            }
            "back" => self.travel(-1),
            "forward" => self.travel(1),
            "help" => self.open_guide(),
            "about" => self.dlg = Some(dialogs::Dlg::About),
            "upload" | "refresh-board" | "sign-in" => self.msg = Some(MsgBox::new(MsgIcon::Info, "CoIDE", "Máy chủ CooCox đã ngừng hoạt động nên chức năng này không dùng được, kể cả trên bản Windows.")),
            "add-group" if has => self.dlg = Some(dialogs::Dlg::group(self)),
            "add-files" if has => self.add_files(),
            "rename" if has => self.dlg = dialogs::Dlg::rename(self),
            "delete" if has => self.delete_sel(),
            "refresh" => self.reload_syms(),
            "properties" => {
                let f = self.sel_path().or(self.proj.as_ref().map(|p| p.dir.clone()));
                if let Some(f) = f {
                    let m = f.metadata().ok();
                    let size = m.as_ref().map_or(0, |m| m.len());
                    self.msg = Some(MsgBox::new(MsgIcon::Info, &format!("Properties for {}", f.file_name().unwrap_or_default().to_string_lossy()), format!("Location:  {}\nType:  {}\nSize:  {} bytes", f.display(), if f.is_dir() { "Folder" } else { "File" }, size)));
                }
            }
            _ if id.starts_with("dbg-") && id != "dbg-refresh" => self.debug_cmd(id),
            _ if id.starts_with("recent:") => {
                let i: usize = id[7..].parse().unwrap_or(0);
                if let Some(f) = self.cfg.recent.get(i).cloned() {
                    if f.is_file() {
                        self.open_project(&f);
                    } else {
                        self.cfg.recent.remove(i);
                        self.warn("Problems opening project", format!("The project '{}' does not exist.", f.display()));
                    }
                }
            }
            _ => self.view_cmd(id),
        }
    }
    fn edit_cmd(&mut self, id: &str) {
        let ctx = self.post.ctx.clone();
        if self.focus == Slot::Bottom && id == "copy" {
            return ctx.copy_text(self.con.selected());
        }
        let Some(e) = self.ed() else { return };
        match id {
            "undo" | "redo" | "select-all" => drop(e.act(id)),
            "copy" | "cut" => {
                if e.text.has_sel() {
                    ctx.copy_text(e.text.selected());
                    if id == "cut" {
                        e.act("cut");
                    }
                }
            }
            _ => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
        }
        let id = editor::id_of(&e.path);
        ctx.memory_mut(|m| m.request_focus(id));
    }
    pub fn go_decl(&mut self, w: &str) {
        if let Some(Page::File(e)) = self.pages.get(self.cur) {
            if let Some(i) = e.outline.iter().find(|i| i.name == w && i.kind != lex::What::Proto && i.kind != lex::What::Include) {
                let (f, l) = (e.path.clone(), i.line);
                return self.open_file(&f, Some(l));
            }
        }
        if let Some((i, f)) = self.syms.find(w).cloned() {
            return self.open_file(&f, Some(i.line));
        }
        // #include "tên.h"
        let line = self.ed_ref().map(|e| e.text.lines[e.text.cur.0].iter().collect::<String>()).unwrap_or_default();
        if let Some(n) = line.trim().strip_prefix("#include").and_then(|s| s.split(['"', '<', '>']).nth(1)) {
            let f = self.proj.as_ref().and_then(|p| p.by_ext(&["h"]).into_iter().find(|f| f.ends_with(n)));
            if let Some(f) = f {
                self.open_file(&f, None);
            }
        }
    }
    pub fn toggle_bp(&mut self, file: PathBuf, line: usize) {
        let line = match &self.ses {
            // khi đang debug thì dời tới dòng có mã gần nhất như gdb
            Some(s) => match s.dbg.addr_of(&file.to_string_lossy(), line as u32 + 1) {
                Some((_, l)) => l as usize - 1,
                None => line,
            },
            None => line,
        };
        match self.cfg.bps.iter().position(|b| b.file == file && b.line == line) {
            Some(i) => drop(self.cfg.bps.remove(i)),
            None => self.cfg.bps.push(Bp { file, line, on: true }),
        }
        self.cfg.bps.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        self.push_bps();
    }

    // ------------------------------------------------------------ menu
    fn menus(&self) -> Vec<(&'static str, Vec<MenuItem>)> {
        let has = self.proj.is_some();
        let e = self.ed_ref();
        let ed = e.is_some();
        let dirty = |p: &Page| matches!(p, Page::File(f) if f.text.dirty());
        let i = MenuItem::new;
        let ic = |id: &str, l: &str, icon: &str| MenuItem::new(id, l).icon(&format!("coide/{icon}"));
        let mut edit = vec![ic("undo", "Undo\tCtrl+Z", "eclipse.ui/full/etool16/undo_edit").on(e.is_some_and(|e| e.text.can_undo())), MenuItem::sep()];
        let sel = e.is_some_and(|e| e.text.has_sel()) || self.focus == Slot::Bottom && self.con.has_sel();
        edit.extend([
            ic("cut", "Cut\tCtrl+X", "eclipse.ui/full/etool16/cut_edit").on(sel && self.focus == Slot::Editor),
            ic("copy", "Copy\tCtrl+C", "eclipse.ui/full/etool16/copy_edit").on(sel),
            ic("paste", "Paste\tCtrl+V", "eclipse.ui/full/etool16/paste_edit").on(ed),
            MenuItem::sep(),
            i("prefs", "Preferences"),
        ]);
        let mut view = vec![
            ic("repo", "Repository", "coocox.welcome.ui/repo"),
            ic("config", "Configuration", "coocox.builder.ui/setting2").on(has),
            ic("v-project", "Project", View::Project.icon()),
            ic("v-components", "Components", View::Components.icon()),
            ic("v-help", "Help", View::Help.icon()),
            ic("v-outline", "Outline", View::Outline.icon()),
            ic("v-peripherals", "Peripherals", View::Peripherals.icon()),
            ic("v-breakpoints", "Breakpoints", View::Breakpoints.icon()),
            MenuItem::sep(),
        ];
        if self.debugging {
            view.extend([
                ic("v-console", "Console", View::Console.icon()),
                ic("v-debug", "Debug", View::Debug.icon()),
                ic("v-disassembly", "Disassembly", View::Disassembly.icon()),
                ic("v-expressions", "Expressions", View::Expressions.icon()),
                ic("v-semihosting", "Semihosting", View::Semihosting.icon()),
                ic("v-membrowser", "Memory Browser", View::MemoryBrowser.icon()),
                ic("v-registers", "Registers", View::Registers.icon()),
                ic("v-variables", "Variables", View::Variables.icon()),
                MenuItem::sep(),
            ]);
        }
        view.push(i("layout", "Default Layout"));
        let idle = has && !self.busy && !self.debugging;
        let mut project = vec![
            ic("new-project", "New Project", "coocox.builder.ui/new_project"),
            i("open-project", "Open Project..."),
            i("close-project", "Close Project").on(has),
            MenuItem::sep(),
            i("toolchain", "Select Toolchain Path"),
            MenuItem::sep(),
            ic("build", "Build\tF7", "coocox.builder.ui/build").on(idle),
            ic("rebuild", "Rebuild\tCtrl+R", "coocox.builder.ui/build_re").on(idle),
            ic("clean", "Clean", "coocox.builder.ui/clean").on(idle),
        ];
        if !self.cfg.recent.is_empty() {
            project.push(MenuItem::sep());
            project.extend(self.cfg.recent.iter().enumerate().take(4).map(|(k, f)| i(&format!("recent:{k}"), &format!("{} {}", k + 1, f.file_name().unwrap_or_default().to_string_lossy()))));
        }
        project.extend([
            MenuItem::sep(),
            ic("upload", "Upload Component", "coocox.builder.ui/component_upload"),
            ic("upload", "Upload Board", "coocox.builder.ui/component_upload"),
            ic("upload", "Upload Example", "coocox.builder.ui/component_upload"),
            MenuItem::sep(),
            ic("refresh-board", "Refresh Board List", "coocox.builder.ui/refresh"),
        ]);
        let mut dbg = vec![ic("debug", "Debug\tCtrl+F5", "coocox.coide.rcp/debug").on(idle)];
        if self.debugging {
            dbg.push(MenuItem::sep());
            dbg.extend(self.debug_items().into_iter().map(|(id, icon, label, key, on, _)| ic(id, &format!("{label}\t{key}"), icon).on(on)));
            dbg.push(i("dbg-inst", "Instruction Stepping Mode").check(self.dv.inst));
        }
        dbg.extend([
            MenuItem::sep(),
            ic("bp", "Toggle Breakpoint\tCtrl+Shift+B", "eclipse.debug.ui/full/obj16/brkp_obj").on(ed),
            ic("bp-line", "Toggle Line Breakpoint", "eclipse.debug.ui/full/obj16/brkp_obj").on(ed),
            ic("bp-method", "Toggle Method Breakpoint", "eclipse.debug.ui/full/obj16/brkp_obj").on(ed),
            ic("bp-watch", "Toggle Watchpoint", "eclipse.debug.ui/breakpoint/readwrite_obj_E").on(false),
            ic("bp-skip", "Skip All Breakpoints", "eclipse.debug.ui/breakpoint/skip_brkp_E").check(self.cfg.skip_bps),
            ic("bp-clear", "Remove All Breakpoints", "eclipse.debug.ui/breakpoint/rem_all_E").on(!self.cfg.bps.is_empty()),
            MenuItem::sub("Breakpoint Types", vec![i("bp-type", "C/C++ Breakpoints").check(true)]),
        ]);
        vec![
            (
                "File",
                vec![
                    ic("new-file", "New File\tCtrl+Shift+N", "coocox.builder.ui/file_obj").on(has),
                    MenuItem::sep(),
                    i("open-file", "Open File..."),
                    MenuItem::sep(),
                    ic("save", "Save\tCtrl+S", "eclipse.ui/full/etool16/save_edit").on(self.pages.get(self.cur).is_some_and(dirty)),
                    ic("save-as", "Save As...", "eclipse.ui/full/etool16/saveas_edit").on(ed),
                    ic("save-all", "Save All\tCtrl+Shift+S", "eclipse.ui/full/etool16/saveall_edit").on(self.pages.iter().any(dirty)),
                    MenuItem::sep(),
                    i("exit", "Exit"),
                ],
            ),
            ("Edit", edit),
            ("View", view),
            ("Project", project),
            ("Flash", vec![ic("download", "Program Download", "coocox.codebugger.gdbjtag.ui/flashFunction/download").on(idle), ic("erase", "Flash Erase", "coocox.codebugger.gdbjtag.ui/flashFunction/erase").on(idle)]),
            ("Debug", dbg),
            (
                "Search",
                vec![
                    ic("search", "Search...\tCtrl+H", "eclipse.search/full/elcl16/tsearch_obj"),
                    ic("search-file", "File...", "eclipse.search/full/elcl16/tsearch_obj"),
                    MenuItem::sep(),
                    MenuItem::sub("Text", vec![i("search-word:workspace", "Workspace").on(ed && has), i("search-word:project", "Project").on(ed && has), i("search-word:file", "File").on(ed)]),
                ],
            ),
            ("Help", vec![ic("welcome", "Welcome", "coocox.welcome.ui/welcome"), MenuItem::sep(), ic("help", "Help Contents", "eclipse.ui/full/etool16/help_contents"), i("about", "About CoIDE")]),
        ]
    }

    // ------------------------------------------------------------ thanh công cụ
    fn toolbar(&mut self, ui: &mut Ui, y: f32) {
        let live = self.live();
        let has = self.proj.is_some();
        let idle = has && !self.busy && !self.debugging;
        let ed = self.ed_ref().is_some();
        let dirty = self.ed_ref().is_some_and(|e| e.text.dirty());
        let marks = self.ed_ref().is_some_and(|e| !e.marks.is_empty());
        let (mut run, mut occur) = (None, false);
        let sep = |ui: &Ui, x: f32, y: f32| {
            ui.painter().vline(x, y - 7.0..=y + 7.0, Stroke::new(1.0, hex(0xbcbcbc)));
        };
        let mut b = |ui: &mut Ui, x: f32, y: f32, id: &'static str, ic: &str, alt: &str, tip: &str, on: bool| {
            if ui::tool(ui, Rect::from_center_size(pos2(x, y), vec2(23.0, 22.0)), ic, alt, tip, on, false) && live {
                run = Some(id);
            }
        };
        let (a, c) = (y + 11.0, y + 33.0);
        sep(ui, 6.5, a);
        b(ui, 27.0, a, "new-project", "coocox.builder.ui/new_project", "P", "New Project", true);
        b(ui, 51.0, a, "new-file", "coocox.builder.ui/file_obj", "F", "New File", has);
        b(ui, 75.0, a, "save", if dirty { "eclipse.ui/full/etool16/save_edit" } else { "eclipse.ui/full/dtool16/save_edit" }, "S", "Save (Ctrl+S)", dirty);
        sep(ui, 96.5, a);
        b(ui, 116.0, a, "welcome", "coocox.common.ui/drivers/home", "H", "Welcome", true);
        sep(ui, 137.5, a);
        b(ui, 157.0, a, "repo", "coocox.welcome.ui/repo", "R", "Repository", true);
        b(ui, 181.0, a, "cox", "coocox.welcome.ui/welcome", "C", "CooCox Web Site", true);
        sep(ui, 201.5, a);
        let sx = if ed {
            b(ui, 222.0, a, "open-element", "eclipse.cdt.ui/etool16/opentype", "O", "Open Element (Ctrl+Shift+T)", true);
            246.0
        } else {
            222.0
        };
        b(ui, sx, a, "search", "eclipse.search/full/etool16/search", "?", "Search (Ctrl+H)", true);
        if ed {
            sep(ui, 281.5, a);
            if ui::tool(ui, Rect::from_center_size(pos2(299.0, a), vec2(23.0, 22.0)), "eclipse.cdt.ui/etool16/mark_occurrences", "M", "Toggle Mark Occurrences (Alt+Shift+O)", live, self.cfg.mark_occurrences) {
                occur = true;
            }
        }
        sep(ui, 6.5, c);
        if has {
            b(ui, 27.0, c, "build", "coocox.builder.ui/build", "B", "Build (F7)", idle);
            b(ui, 51.0, c, "rebuild", "coocox.builder.ui/build_re", "R", "Rebuild (Ctrl+R)", idle);
        }
        sep(ui, 67.5, c);
        b(ui, 83.0, c, "debug", if idle { "coocox.coide.rcp/debug" } else { "coocox.coide.rcp/drundebug" }, "D", "Start Debug (Ctrl+F5)", idle);
        sep(ui, 99.5, c);
        b(ui, 115.0, c, "download", if idle { "coocox.codebugger.gdbjtag.ui/flashFunction/download" } else { "coocox.codebugger.gdbjtag.ui/flashFunction/ddownload" }, "L", "Program Download", idle);
        b(ui, 140.0, c, "erase", if idle { "coocox.codebugger.gdbjtag.ui/flashFunction/erase" } else { "coocox.codebugger.gdbjtag.ui/flashFunction/derase" }, "E", "Flash Erase", idle);
        let mut x = 160.5;
        sep(ui, x, c);
        if self.debugging {
            for (id, icon, label, key, on, alt) in self.debug_items() {
                b(ui, x + 19.0, c, id, icon, alt, &if key.is_empty() { label.to_string() } else { format!("{label} ({key})") }, on);
                x += 24.0;
            }
            x += 14.0;
            sep(ui, x, c);
            if ui::tool(ui, Rect::from_center_size(pos2(x + 19.0, c), vec2(23.0, 22.0)), "coocox.coide.rcp/instr_step_en", "i", "Instruction Stepping Mode", live, self.dv.inst) {
                self.dv.inst ^= true;
            }
            x += 38.0;
            sep(ui, x, c);
        }
        b(ui, x + 19.5, c, "config", "coocox.builder.ui/setting2", "S", "Configuration", has);
        b(ui, x + 42.5, c, "target", "coocox.builder.ui/tt_m", "T", "Target Manage", has);
        sep(ui, x + 63.5, c);
        let d = |on: bool, n: &'static str| if on { format!("eclipse.ui.editors/full/etool16/{n}") } else { format!("eclipse.ui.editors/full/dtool16/{n}") };
        let nav = |on: bool, n: &str| if on { format!("eclipse.ui/full/elcl16/{n}") } else { format!("eclipse.ui/full/dlcl16/{n}") };
        b(ui, x + 82.5, c, "next-mark", &d(marks, "next_nav"), "v", "Next Annotation (Ctrl+.)", marks);
        b(ui, x + 118.5, c, "prev-mark", &d(marks, "prev_nav"), "^", "Previous Annotation (Ctrl+,)", marks);
        let le = self.last_edit.is_some();
        b(ui, x + 154.5, c, "last-edit", &d(le, "last_edit_pos"), "*", "Last Edit Location (Ctrl+Q)", le);
        let (bk, fw) = (self.hist_at > 0, self.hist_at + 1 < self.hist.len());
        b(ui, x + 178.5, c, "back", &nav(bk, "backward_nav"), "<", "Back (Alt+Left)", bk);
        b(ui, x + 213.5, c, "forward", &nav(fw, "forward_nav"), ">", "Forward (Alt+Right)", fw);
        let p = ui.painter();
        for (cx, cy, on) in [(sx + 17.0, a, true), (x + 99.5, c, marks), (x + 135.5, c, marks), (x + 195.5, c, bk), (x + 230.5, c, fw)] {
            let col = if on { hex(0x404040) } else { hex(0xb8b8b8) };
            p.add(egui::Shape::line(vec![pos2(cx - 3.0, cy - 1.0), pos2(cx, cy + 2.0), pos2(cx + 3.0, cy - 1.0)], Stroke::new(1.2, col)));
        }
        match run {
            Some("cox") => winkit::open_external("http://www.coocox.org"),
            None if occur => self.cmd("occur"),
            None => {}
            Some(id) => self.cmd(id),
        }
    }
    pub fn live(&self) -> bool {
        self.dlg.is_none() && self.msg.is_none() && !self.menu.is_open() && !self.ctx_menu.is_open()
    }

    fn keys(&mut self, ctx: &egui::Context) {
        const NO: Modifiers = Modifiers::NONE;
        const C: Modifiers = Modifiers::COMMAND;
        const CS: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };
        const A: Modifiers = Modifiers::ALT;
        let dbg = self.debugging;
        const AS: Modifiers = Modifiers { shift: true, ..Modifiers::ALT };
        let hit = |m: Modifiers, k: Key| press(ctx, m, k);
        let mut v = vec![];
        if dbg {
            for (m, k, id) in [(C, Key::F5, "dbg-stop"), (C, Key::F11, "dbg-return"), (NO, Key::F5, "dbg-resume"), (NO, Key::F9, "dbg-suspend"), (NO, Key::F10, "dbg-over"), (NO, Key::F11, "dbg-into"), (C, Key::R, "dbg-line")] {
                if hit(m, k) {
                    v.push(id);
                }
            }
        }
        for (m, k, id) in [
            (CS, Key::N, "new-file"),
            (CS, Key::S, "save-all"),
            (CS, Key::T, "open-element"),
            (C, Key::S, "save"),
            (C, Key::R, "rebuild"),
            (C, Key::H, "search"),
            (C, Key::F, "find"),
            (C, Key::L, "goto-line"),
            (C, Key::O, "quick-outline"),
            (C, Key::Tab, "source-header"),
            (C, Key::Period, "next-mark"),
            (C, Key::Comma, "prev-mark"),
            (C, Key::Q, "last-edit"),
            (C, Key::W, "close"),
            (C, Key::F4, "close"),
            (CS, Key::W, "close-all"),
            (CS, Key::F4, "close-all"),
            (C, Key::F6, "next-editor"),
            (CS, Key::F6, "prev-editor"),
            (C, Key::M, "maximize"),
            (AS, Key::O, "occur"),
            (CS, Key::K, "find-prev"),
            (C, Key::K, "find-next"),
            (C, Key::F5, "debug"),
            (NO, Key::F7, "build"),
            (A, Key::ArrowLeft, "back"),
            (A, Key::ArrowRight, "forward"),
            (A, Key::Enter, "properties"),
        ] {
            if hit(m, k) {
                v.push(id);
            }
        }
        if self.focus == Slot::Left {
            for (k, id) in [(Key::Delete, "delete"), (Key::F2, "rename"), (Key::F5, "refresh")] {
                if hit(NO, k) {
                    v.push(id);
                }
            }
        }
        for id in v {
            match id {
                "close" if self.focus == Slot::Editor && !self.pages.is_empty() => self.close_page(self.cur),
                "close" => {}
                "close-all" => self.close_pages(false),
                "next-editor" | "prev-editor" if self.pages.len() > 1 => {
                    let n = self.pages.len();
                    self.cur = (self.cur + if id == "next-editor" { 1 } else { n - 1 }) % n;
                    self.focus = Slot::Editor;
                }
                "next-editor" | "prev-editor" => {}
                "maximize" => {
                    let s = self.focus;
                    let p = self.p();
                    p.max = if p.max == Some(s) { None } else { Some(s) };
                }
                // không chọn chữ thì tìm tiếp chữ của lần tìm trước
                "find-next" | "find-prev" => {
                    if let Some(s) = self.ed().map(|e| e.text.selected()).filter(|s| !s.is_empty() && !s.contains('\n')) {
                        self.found.0.what = s;
                    }
                    let q = text::Find { back: id == "find-prev", wrap: true, ..self.found.0.clone() };
                    if let Some(e) = self.ed().filter(|_| !q.what.is_empty()) {
                        e.find_next(&q);
                    }
                }
                "debug" if dbg => {}
                "build" | "rebuild" | "debug" if self.busy => {}
                _ => self.cmd(id),
            }
        }
    }

    // ------------------------------------------------------------ bố cục
    fn body(&mut self, ui: &mut Ui, full: Rect) {
        let mut p = self.p().clone();
        const GAP: f32 = 4.0;
        let used = |p: &Persp, s: Slot| s == Slot::Editor || !p.v[s as usize].is_empty();
        let shown = |p: &Persp, s: Slot| used(p, s) && !p.min[s as usize] && p.max.is_none_or(|m| m == s);
        // dải nút khôi phục cho các nhóm đang thu nhỏ
        let hidden: Vec<Slot> = SLOTS.into_iter().filter(|&s| used(&p, s) && !shown(&p, s)).collect();
        let is_left = |s: &Slot| matches!(s, Slot::LeftTop | Slot::Left);
        let mut r = full;
        for left in [true, false] {
            let v: Vec<Slot> = hidden.iter().copied().filter(|s| is_left(s) == left).collect();
            if v.is_empty() {
                continue;
            }
            let x = if left { r.left() } else { r.right() - 25.0 };
            let mut y = r.top();
            for s in v {
                let views = p.v[s as usize].clone();
                let h = 24.0 + 22.0 * views.len() as f32;
                let b = Rect::from_min_size(pos2(x, y), vec2(24.0, h));
                ui.painter().rect(b, 3.0, Color32::WHITE, Stroke::new(1.0, ui::EDGE), egui::StrokeKind::Inside);
                if ui::tool(ui, Rect::from_min_size(b.min + vec2(2.0, 2.0), vec2(20.0, 20.0)), "eclipse.ui/full/elcl16/thin_restore_view", "□", "Restore", true, false) {
                    p.min[s as usize] = false;
                    p.max = None;
                }
                for (i, w) in views.iter().enumerate() {
                    if ui::tool(ui, Rect::from_min_size(b.min + vec2(2.0, 24.0 + 22.0 * i as f32), vec2(20.0, 20.0)), w.icon(), "v", &format!("{w:?}"), true, false) {
                        p.min[s as usize] = false;
                        p.max = None;
                        p.act[s as usize] = i;
                    }
                }
                y += h + GAP;
            }
            if left {
                r.min.x += 29.0;
            } else {
                r.max.x -= 29.0;
            }
        }
        let mut place: Vec<(Slot, Rect)> = vec![];
        if let Some(m) = p.max {
            place.push((m, r));
        } else {
            let on = |s| shown(&p, s);
            let (b1, b2) = (on(Slot::Bottom), on(Slot::Bottom2));
            if b1 || b2 {
                let only = !SLOTS[..5].iter().any(|&s| on(s));
                let y = if only { r.top() } else { (r.bottom() - r.height() * p.bottom).round() };
                let b = Rect::from_min_max(pos2(r.left(), y), r.max);
                let x = if b1 && b2 { (b.left() + b.width() * p.split).round() } else if b1 { b.right() } else { b.left() - GAP };
                if b1 {
                    place.push((Slot::Bottom, Rect::from_min_max(b.min, pos2(x, b.bottom()))));
                }
                if b2 {
                    place.push((Slot::Bottom2, Rect::from_min_max(pos2(x + GAP, b.top()), b.max)));
                }
                if b1 && b2 {
                    let mut v = p.split * b.width();
                    ui::sash(ui, "split", Rect::from_min_max(pos2(x, b.top()), pos2(x + GAP, b.bottom())), true, &mut v, 1.0, 80.0, b.width() - 80.0);
                    p.split = v / b.width();
                }
                let mut v = p.bottom * r.height();
                ui::sash(ui, "bottom", Rect::from_min_max(pos2(r.left(), y - GAP), pos2(r.right(), y)), false, &mut v, -1.0, 40.0, r.height() - 60.0);
                p.bottom = v / r.height();
                r.max.y = y - GAP;
            }
            let on = |s| shown(&p, s);
            let (lt, lb, tp, ed, rt) = (on(Slot::LeftTop), on(Slot::Left), on(Slot::Top), on(Slot::Editor), on(Slot::Right));
            if lt || lb {
                let w = p.left.min(r.width() * 0.45);
                let c = Rect::from_min_size(r.min, vec2(w, r.height()));
                let y = if lt && lb { (c.top() + c.height() * p.comp).round() } else { c.bottom() };
                if lt {
                    place.push((Slot::LeftTop, Rect::from_min_max(c.min, pos2(c.right(), y))));
                }
                if lb {
                    place.push((Slot::Left, Rect::from_min_max(pos2(c.left(), if lt { y + GAP } else { c.top() }), c.max)));
                }
                if lt && lb {
                    let mut v = p.comp * c.height();
                    ui::sash(ui, "comp", Rect::from_min_max(pos2(c.left(), y), pos2(c.right(), y + GAP)), false, &mut v, 1.0, 28.0, c.height() - 60.0);
                    p.comp = v / c.height();
                }
                ui::sash(ui, "left", Rect::from_min_max(pos2(c.right(), c.top()), pos2(c.right() + GAP, c.bottom())), true, &mut p.left, 1.0, 60.0, r.width() * 0.45);
                r.min.x = c.right() + GAP;
            }
            if rt {
                let w = if ed || tp { p.right.min(r.width() * 0.6) } else { r.width() };
                let c = Rect::from_min_max(pos2(r.right() - w, r.top()), r.max);
                place.push((Slot::Right, c));
                ui::sash(ui, "right", Rect::from_min_max(pos2(c.left() - GAP, c.top()), pos2(c.left(), c.bottom())), true, &mut p.right, -1.0, 60.0, r.width() * 0.6);
                r.max.x = c.left() - GAP;
            }
            let y = if tp && ed { (r.top() + r.height() * p.top).round() } else { r.bottom() };
            if tp {
                place.push((Slot::Top, Rect::from_min_max(r.min, pos2(r.right(), y))));
            }
            if ed {
                place.push((Slot::Editor, Rect::from_min_max(pos2(r.left(), if tp { y + GAP } else { r.top() }), r.max)));
            }
            if tp && ed {
                let mut v = p.top * r.height();
                ui::sash(ui, "top", Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + GAP)), false, &mut v, 1.0, 30.0, r.height() - 60.0);
                p.top = v / r.height();
            }
        }
        *self.p() = p;
        if self.live() {
            if let Some(q) = ui.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
                if let Some((s, _)) = place.iter().find(|x| x.1.contains(q)) {
                    self.focus = *s;
                }
            }
        }
        for (s, r) in place {
            self.group(ui, s, r);
        }
    }

    fn group(&mut self, ui: &mut Ui, s: Slot, r: Rect) {
        let k = s as usize;
        let dbg = self.debugging as usize;
        let focus = self.focus == s;
        let maxed = self.persp[dbg].max == Some(s);
        let views = self.persp[dbg].v[k].clone();
        let tabs: Vec<ui::Tab> = if s == Slot::Editor {
            self.pages
                .iter()
                .map(|p| match p {
                    Page::Welcome => ui::Tab { icon: "coocox.welcome.ui/welcome", text: "welcome".into(), close: true },
                    Page::Repo => ui::Tab { icon: "coocox.welcome.ui/repo", text: "Repository".into(), close: true },
                    Page::Config(_) => ui::Tab { icon: "coocox.builder.ui/setting2", text: "Configuration".into(), close: true },
                    Page::File(f) => ui::Tab { icon: views::file_icon(&f.title), text: format!("{}{}", if f.text.dirty() { "*" } else { "" }, f.title), close: true },
                })
                .collect()
        } else {
            views.iter().map(|v| ui::Tab { icon: v.icon(), text: self.view_title(*v), close: true }).collect()
        };
        let act = if s == Slot::Editor { self.cur } else { self.persp[dbg].act[k].min(views.len().saturating_sub(1)) };
        let (mut body, ev, end) = ui::folder(ui, &format!("{s:?}"), r, &tabs, act, focus, maxed);
        // đang mở hộp thoại thì cửa sổ chính không nhận chuột
        let ev = if self.live() { ev } else { Default::default() };
        if let Some(i) = ev.select {
            if s == Slot::Editor {
                self.cur = i;
                if let Some(e) = self.ed_ref() {
                    let id = editor::id_of(&e.path);
                    ui.memory_mut(|m| m.request_focus(id));
                }
            } else {
                self.persp[dbg].act[k] = i;
            }
        }
        if let Some((v, at)) = ev.more {
            let items = v.into_iter().map(|i| MenuItem::new(&format!("tabsel:{k}:{i}"), &tabs[i].text).icon(&format!("coide/{}", tabs[i].icon))).collect();
            self.context(at, items);
        }
        if ev.max {
            self.persp[dbg].max = if maxed { None } else { Some(s) };
        }
        if ev.min {
            self.persp[dbg].max = None;
            self.persp[dbg].min[k] = true;
        }
        if let Some((i, at)) = ev.context {
            if s == Slot::Editor {
                self.cur = i;
                self.context(at, vec![MenuItem::new("tab-close", "Close\tCtrl+W"), MenuItem::new("tab-others", "Close Others").on(self.pages.len() > 1), MenuItem::new("tab-all", "Close All\tCtrl+Shift+W")]);
            }
        }
        if let Some(i) = ev.close {
            if s == Slot::Editor { self.close_page(i) } else { self.hide_view(views[i]) }
            return;
        }
        if body.height() < 4.0 {
            return;
        }
        let act = if s == Slot::Editor { self.cur } else { self.persp[dbg].act[k].min(views.len().saturating_sub(1)) };
        let clip = ui.clip_rect();
        if s == Slot::Editor {
            ui.set_clip_rect(clip.intersect(body));
            self.page(ui, body);
        } else if let Some(&v) = views.get(act) {
            let tools = self.view_tools(v);
            let w = tools.len() as f32 * 22.0;
            if w > 0.0 {
                let same = end + w < r.right() - 44.0;
                let mut x = if same { r.right() - 42.0 - w } else { body.right() - w - 2.0 };
                let y = if same { r.top() + 1.5 } else { body.top() };
                let mut hit = None;
                for (id, ic, tip, on, down) in tools {
                    if ui::tool(ui, Rect::from_min_size(pos2(x, y), vec2(22.0, 21.0)), ic, "·", tip, on, down) {
                        hit = Some(id);
                    }
                    x += 22.0;
                }
                if !same {
                    body.min.y += 22.0;
                    ui.painter().hline(body.x_range(), body.top() - 0.5, Stroke::new(1.0, hex(0xd8d8d8)));
                }
                if let Some(id) = hit {
                    self.cmd(id);
                }
            }
            ui.set_clip_rect(clip.intersect(body));
            self.view(ui, v, body, focus);
        }
        ui.set_clip_rect(clip);
    }

    fn status(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter().clone();
        let y = r.top() + 13.0;
        let sep = |x: f32| {
            p.vline(x, y - 8.0..=y + 8.0, Stroke::new(1.0, hex(0xa0a0a0)));
        };
        sep(6.5);
        let mut open = false;
        if let Some(n) = self.proj.as_ref().map(|p| p.name().to_string()) {
            ui::icon(ui, Rect::from_center_size(pos2(28.0, y), vec2(16.0, 16.0)), "coocox.builder.ui/prj_obj", true);
            open = ui::link(ui, "st-proj", pos2(44.0, y - 7.0), &n, skin::ide_font(), ui::LINK).1;
        }
        if open {
            let d = self.proj.as_ref().unwrap().dir.clone();
            winkit::open_external(&d.to_string_lossy());
        }
        let right = r.right();
        if self.focus == Slot::Editor && self.ed_ref().is_some() {
            let c = self.ed_ref().unwrap().text.cur;
            let v = self.ed_ref().unwrap().text.vis(c);
            for (x, t) in [(735.0, "Writable".to_string()), (631.0, if self.ed_ref().unwrap().over { "Overwrite" } else { "Smart Insert" }.into()), (533.0, format!("{} : {}", c.0 + 1, v + 1))] {
                sep(right - x);
                skin::text(&p, pos2(right - x + 7.0, y), Align2::LEFT_CENTER, &t, skin::ide_font(), skin::TEXT);
            }
        } else if let (Some(s), Some(n)) = (self.tree_sel.last(), self.proj.as_ref()) {
            let f = if s.is_empty() { "coocox.builder.ui/prj_obj" } else if self.sel_is_dir() { "coocox.builder.ui/folder_obj" } else { views::file_icon(s) };
            ui::icon(ui, Rect::from_center_size(pos2(201.0, y), vec2(16.0, 16.0)), f, true);
            skin::text(&p, pos2(212.0, y), Align2::LEFT_CENTER, &if s.is_empty() { n.name().to_string() } else { format!("{}/{s}", n.name()) }, skin::ide_font(), skin::TEXT);
        }
        if self.busy {
            skin::text(&p, pos2(right - 440.0, y), Align2::LEFT_CENTER, if self.debugging { "" } else { "Building..." }, skin::ide_font(), skin::GRAY);
        }
        sep(right - 430.0);
        ui::icon(ui, Rect::from_center_size(pos2(right - 409.0, y), vec2(16.0, 16.0)), "coocox.userspace/user", true);
        let t = Rect::from_min_size(pos2(right - 398.0, y - 9.0), vec2(100.0, 18.0));
        skin::text(&p, t.left_center(), Align2::LEFT_CENTER, "Sign in to CooCox...", skin::ide_font(), skin::TEXT);
        if ui.interact(t, Id::unique("sign-in"), Sense::click()).clicked() {
            self.cmd("sign-in");
        }
        sep(right - 285.0);
    }

    /// File đang mở bị chương trình khác sửa thì nạp lại.
    fn watch_files(&mut self) {
        if self.checked.elapsed().as_millis() < 1000 {
            return;
        }
        self.checked = std::time::Instant::now();
        for f in self.files() {
            let m = editor::mtime(&f.path);
            if m.is_some() && m != f.mtime && !f.text.dirty() && f.reload().is_err() {
                f.mtime = m;
            }
        }
    }
}

/// Bấm đúng tổ hợp phím này, không thừa Shift hay Alt. Phím đã bắt thì không ai nhận nữa.
pub fn press(ctx: &egui::Context, m: Modifiers, k: Key) -> bool {
    ctx.input_mut(|i| {
        let n = i.events.len();
        i.events.retain(|e| !matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == k && modifiers.matches_exact(m)));
        let hit = i.events.len() < n;
        if hit && m.alt {
            // Alt+chữ kèm theo chữ đó, đừng để nó rơi vào editor
            i.events.retain(|e| !matches!(e, egui::Event::Text(_)));
        }
        hit
    })
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        // lỗi trong lúc vẽ vẫn làm chương trình thoát, nhưng code chưa lưu phải được ghi ra trước
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.frame(ui))) {
            self.rescue();
            std::panic::resume_unwind(e);
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.rescue();
        }
    }
}

impl App {
    fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        while let Ok(f) = self.rx.try_recv() {
            f(self);
        }
        let title = self.proj.as_ref().map_or("CooCox CoIDE".to_string(), |p| format!("CooCox CoIDE --- {}", p.file().display()));
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        let asked = self.msg.is_some();
        self.watch_files();
        self.follow_edits();
        let before = self.ed_ref().map(|e| (e.path.clone(), e.text.rev));
        let full = ctx.content_rect();
        ui.painter().rect_filled(full, 0.0, hex(0xf0f0f0));
        let live = self.dlg.is_none() && self.msg.is_none();
        if live && !self.ctx_menu.is_open() {
            self.menu.accel(&ctx, &self.menus().iter().map(|m| m.0).collect::<Vec<_>>());
        }
        if self.live() {
            self.keys(&ctx);
        }
        let tops = self.menus();
        ui.painter().rect_filled(Rect::from_min_size(full.min, vec2(full.width(), 21.0)), 0.0, Color32::WHITE);
        let pick = self.menu.bar(ui, Rect::from_min_size(full.min, vec2(full.width(), 21.0)), &tops, live);
        self.toolbar(ui, 21.0);
        self.status(ui, Rect::from_min_max(pos2(0.0, full.bottom() - 28.0), full.max));
        self.body(ui, Rect::from_min_max(pos2(4.0, 68.0), full.max - vec2(5.0, 29.0)));
        let items = std::mem::take(&mut self.ctx_items);
        let pick = pick.or(self.ctx_menu.popup(&ctx, &items, Skin::Win10));
        if self.ctx_items.is_empty() {
            self.ctx_items = items;
        }
        if let Some(id) = pick {
            self.cmd(&id);
        }
        if let (Some((p, r)), Some(e)) = (before, self.ed_ref()) {
            if e.path == p && e.text.rev != r {
                self.last_edit = Some((p, e.text.cur.0));
            }
        }
        if self.msg.is_none() {
            self.dialogs(&ctx);
        }
        // hộp vừa mở thì khung hình sau mới vẽ, nếu không phím Enter vừa bấm sẽ trả lời luôn hộp đó
        if !asked && self.msg.is_some() {
            ctx.request_repaint();
        } else if let Some((tag, ans)) = message_box(&ctx, &mut self.msg) {
            // hộp chỉ có OK cũng trả Yes, nên phải xem nhãn
            if let Some(f) = self.pending.take().filter(|_| tag == "ask" && ans != Answer::Cancel) {
                f(self, ans == Answer::Yes);
            }
        }
        // không ô nhập nào giữ bàn phím thì trả về editor, như Eclipse sau khi đóng tab, menu, hộp thoại
        if self.live() && self.focus == Slot::Editor && ctx.memory(|m| m.focused().is_none()) {
            if let Some(e) = self.ed_ref() {
                let id = editor::id_of(&e.path);
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // chốt chữ tiếng Việt đang gõ dở trước đã, không thì chữ đó mất
            if self.closing.is_none() {
                winkit::flush_ime();
                self.closing = Some(std::time::Instant::now());
            }
        }
        const WAIT: std::time::Duration = std::time::Duration::from_millis(80);
        if self.closing.is_some_and(|t| t.elapsed() < WAIT) {
            ctx.request_repaint_after(WAIT / 4);
        } else if self.closing.take().is_some() {
            let v = self.dirty();
            if !v.is_empty() {
                let c = ctx.clone();
                self.ask_save(v, move |a| {
                    a.files().for_each(|f| f.text.mark_saved());
                    c.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            } else {
                if self.ses.is_some() {
                    self.end_debug();
                }
                self.store();
                self.quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(1000));
    }
}

fn main() -> eframe::Result {
    let mut open = None;
    for a in std::env::args().skip(1) {
        if a == "--chip-ao" {
            std::env::set_var("STM32_CHIP_AO", "1");
        } else {
            open = std::fs::canonicalize(a).ok();
        }
    }
    winkit::run("CooCox CoIDE", "coide", vec2(1360.0, 728.0), vec2(800.0, 480.0), move |cc| App::new(&cc.egui_ctx, assets::load_config("coide.json"), model::repo_root(), open))
}

#[cfg(test)]
mod tests;
