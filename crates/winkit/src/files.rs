//! Hộp Open, Save As, Select Folder kiểu Windows.
//!
//! Hộp chạy ở một tiến trình con là chính chương trình đang chạy, nhận yêu cầu qua biến môi trường
//! và in kết quả ra stdout. Bên gọi đứng chờ như với hộp modal của Windows.
use crate::{assets, dialog, form::Form, skin, Ev, MsgBox, MsgIcon, Skin};
use egui::{pos2, vec2, Align2, Color32, Id, Key, Rect, Sense, Stroke, Ui};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

const ENV: &str = "STM32_HOP_FILE";
const SIZE: egui::Vec2 = vec2(760.0, 480.0);

#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Debug)]
enum Mode {
    #[default]
    Open,
    Many,
    Save,
    Folder,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct FileDialog {
    title: Option<String>,
    dir: Option<PathBuf>,
    name: String,
    /// (nhãn, đuôi không có dấu chấm); "*" là mọi file.
    filters: Vec<(String, Vec<String>)>,
    mode: Mode,
    owner: u32,
}

#[derive(Serialize, Deserialize, Default)]
struct Last {
    dir: Option<PathBuf>,
}

impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set_title(mut self, t: impl Into<String>) -> Self {
        self.title = Some(t.into());
        self
    }
    pub fn set_directory(mut self, d: impl AsRef<Path>) -> Self {
        self.dir = Some(d.as_ref().into());
        self
    }
    pub fn set_file_name(mut self, n: impl Into<String>) -> Self {
        self.name = n.into();
        self
    }
    pub fn add_filter(mut self, n: impl Into<String>, ext: &[&str]) -> Self {
        self.filters.push((n.into(), ext.iter().map(|e| e.to_string()).collect()));
        self
    }
    pub fn pick_file(self) -> Option<PathBuf> {
        self.ask(Mode::Open)?.pop()
    }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        self.ask(Mode::Many)
    }
    pub fn save_file(self) -> Option<PathBuf> {
        self.ask(Mode::Save)?.pop()
    }
    pub fn pick_folder(self) -> Option<PathBuf> {
        self.ask(Mode::Folder)?.pop()
    }

    fn ask(mut self, mode: Mode) -> Option<Vec<PathBuf>> {
        self.mode = mode;
        self.owner = crate::wm::top();
        let o = std::process::Command::new("/proc/self/exe").env(ENV, serde_json::to_string(&self).ok()?).stderr(std::process::Stdio::inherit()).output().ok()?;
        let v: Vec<PathBuf> = serde_json::from_slice(&o.stdout).ok()?;
        (!v.is_empty()).then_some(v)
    }
}

/// Tiến trình này được mở để làm hộp chọn file: chạy hộp rồi trả true.
pub(crate) fn child(app_id: &str) -> bool {
    let Some(d) = std::env::var(ENV).ok().and_then(|s| serde_json::from_str::<FileDialog>(&s).ok()) else { return false };
    let title = d.title.clone().unwrap_or_else(|| if d.mode == Mode::Save { "Save As" } else { "Open" }.into());
    let owner = d.owner;
    // chương trình mẹ bị tắt ngang thì hộp này không được ở lại một mình
    let mom = std::os::unix::process::parent_id();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if std::os::unix::process::parent_id() != mom {
            std::process::exit(1);
        }
    });
    let _ = crate::window(&title, app_id, SIZE, vec2(520.0, 320.0), Some(owner), move |_| Pick::new(d));
    true
}

/// Mỗi chương trình nhớ thư mục riêng, như trên Windows.
fn last_file() -> String {
    let e = std::env::current_exe().unwrap_or_default();
    format!("files-{}.json", e.file_stem().unwrap_or_default().to_string_lossy())
}

struct Row {
    name: String,
    dir: bool,
    size: u64,
    time: SystemTime,
}

struct Pick {
    d: FileDialog,
    f: Form,
    cwd: PathBuf,
    rows: Vec<Row>,
    err: Option<String>,
    sel: Vec<usize>,
    anchor: usize,
    /// Cột đang sắp xếp và chiều.
    sort: (usize, bool),
    back: Vec<PathBuf>,
    places: Vec<(String, PathBuf)>,
    msg: Option<MsgBox>,
    /// File đã chọn, chờ đồng ý ghi đè.
    over: Option<PathBuf>,
    frames: u32,
    see: bool,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
}

/// Đuôi của file có hợp với bộ lọc không.
fn fits(name: &str, ext: &[String]) -> bool {
    ext.is_empty() || ext.iter().any(|e| e == "*" || Path::new(name).extension().is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case(e)))
}

/// Thêm đuôi của bộ lọc khi người dùng không gõ đuôi.
fn with_ext(p: PathBuf, ext: Option<&str>) -> PathBuf {
    match ext {
        Some(e) if e != "*" && p.extension().is_none() => p.with_extension(e),
        _ => p,
    }
}

fn kind(r: &Row) -> String {
    if r.dir {
        return "File folder".into();
    }
    match Path::new(&r.name).extension() {
        Some(e) => format!("{} File", e.to_string_lossy().to_uppercase()),
        None => "File".into(),
    }
}

fn kb(n: u64) -> String {
    let s = n.div_ceil(1024).to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            o.push(',');
        }
        o.push(c);
    }
    o + " KB"
}

fn when(t: SystemTime) -> String {
    let s = t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let [y, mo, d, h, mi, _] = crate::local(s);
    format!("{mo}/{d}/{y} {}:{mi:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}

impl Pick {
    fn new(d: FileDialog) -> Self {
        let ctl = |id: &str, kind: &str, x: f32, y: f32, w: f32, h: f32, text: &str, anchors: &str, more: &str| {
            let a: Vec<String> = anchors.split(' ').map(|s| format!("\"{s}\"")).collect();
            format!(r#"{{"id":"{id}","kind":"{kind}","x":{x},"y":{y},"w":{w},"h":{h},"text":"{text}","anchors":[{}]{more}}}"#, a.join(","))
        };
        let (w, h) = (SIZE.x, SIZE.y);
        let go = match d.mode {
            Mode::Save => "Save",
            Mode::Folder => "Select Folder",
            _ => "Open",
        };
        let kids = [
            ctl("addr", "edit", 74.0, 8.0, w - 184.0, 24.0, "", "left top right", ""),
            ctl("new", "button", w - 102.0, 8.0, 94.0, 24.0, "New folder", "top right", ""),
            ctl("lname", "label", 12.0, h - 68.0, 80.0, 14.0, if d.mode == Mode::Folder { "Folder:" } else { "File name:" }, "left bottom", ""),
            ctl("name", "edit", 92.0, h - 73.0, w - 306.0, 23.0, "", "left right bottom", ""),
            ctl("type", "combo", w - 206.0, h - 72.0, 194.0, 21.0, "", "right bottom", ""),
            ctl("ok", "button", w - 206.0, h - 38.0, 94.0, 26.0, go, "right bottom", r#","default":true"#),
            ctl("cancel", "button", w - 106.0, h - 38.0, 94.0, 26.0, "Cancel", "right bottom", ""),
        ];
        let mut f = Form::new(&format!(r#"{{"id":"files","kind":"form","w":{w},"h":{h},"children":[{}]}}"#, kids.join(",")), Skin::Win10, "files");
        f.font = skin::ide_font();
        let names: Vec<String> = d.filters.iter().map(|x| x.0.clone()).collect();
        if names.is_empty() {
            f.show_ctl("type", d.mode != Mode::Folder);
            f.items("type", vec!["All Files (*.*)".into()], 0);
        } else {
            let k = Path::new(&d.name).extension().and_then(|x| d.filters.iter().position(|t| t.1.iter().any(|e| x.eq_ignore_ascii_case(e))));
            f.items("type", names, k.unwrap_or(0));
        }
        f.set("name", d.name.clone());
        let last: Last = assets::load_config(&last_file());
        let cwd = d.dir.clone().filter(|p| p.is_dir()).or(last.dir.filter(|p| p.is_dir())).unwrap_or_else(home);
        let h = home();
        let mut places: Vec<(String, PathBuf)> = ["Desktop", "Downloads", "Documents"].iter().map(|n| (n.to_string(), h.join(n))).filter(|x| x.1.is_dir()).collect();
        places.push(("CoIDE workspace".into(), h.join("CoIDE/workspace")));
        places.push(("Home".into(), h));
        places.push(("Computer".into(), "/".into()));
        for base in ["/media", "/run/media"] {
            let u = Path::new(base).join(std::env::var("USER").unwrap_or_default());
            for e in std::fs::read_dir(u).into_iter().flatten().flatten() {
                places.push((e.file_name().to_string_lossy().into(), e.path()));
            }
        }
        places.retain(|p| p.1.is_dir());
        let mut a = Pick { d, f, cwd: PathBuf::new(), rows: vec![], err: None, sel: vec![], anchor: 0, sort: (0, true), back: vec![], places, msg: None, over: None, frames: 0, see: false };
        a.go(cwd, false);
        a
    }

    fn ext(&self) -> Vec<String> {
        self.d.filters.get(self.f.sel("type")).map(|x| x.1.clone()).unwrap_or_default()
    }

    fn go(&mut self, p: PathBuf, keep: bool) {
        let p = p.canonicalize().unwrap_or(p);
        if keep && p != self.cwd {
            self.back.push(self.cwd.clone());
        }
        self.cwd = p;
        self.f.set("addr", self.cwd.display().to_string());
        self.load();
    }

    fn load(&mut self) {
        self.sel.clear();
        self.anchor = 0;
        self.rows.clear();
        let ext = self.ext();
        let rd = match std::fs::read_dir(&self.cwd) {
            Ok(r) => r,
            Err(e) => return self.err = Some(if e.kind() == std::io::ErrorKind::PermissionDenied { "You don't have permission to open this folder.".into() } else { e.to_string() }),
        };
        self.err = None;
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // metadata đi theo liên kết, nên thư mục được liên kết vẫn là thư mục
            let Ok(m) = std::fs::metadata(e.path()) else { continue };
            if name.starts_with('.') || !m.is_dir() && (self.d.mode == Mode::Folder || !fits(&name, &ext)) {
                continue;
            }
            self.rows.push(Row { name, dir: m.is_dir(), size: m.len(), time: m.modified().unwrap_or(SystemTime::UNIX_EPOCH) });
        }
        self.resort();
    }

    /// Đổi kiểu file khi lưu thì đuôi trong ô tên đổi theo.
    fn retype(&mut self) {
        let n = PathBuf::from(self.f.text("name").trim());
        let known = n.extension().is_some_and(|x| self.d.filters.iter().any(|f| f.1.iter().any(|e| x.eq_ignore_ascii_case(e))));
        if let (Mode::Save, true, Some(e)) = (self.d.mode, known, self.ext().first().filter(|e| *e != "*")) {
            self.f.set("name", n.with_extension(e).display().to_string());
        }
    }

    fn resort(&mut self) {
        let (c, up) = self.sort;
        self.rows.sort_by(|a, b| {
            let k = match c {
                1 => a.time.cmp(&b.time),
                2 => kind(a).cmp(&kind(b)),
                3 => a.size.cmp(&b.size),
                _ => std::cmp::Ordering::Equal,
            };
            let k = k.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            b.dir.cmp(&a.dir).then(if up { k } else { k.reverse() })
        });
        self.sel.clear();
    }

    /// Ghi tên các dòng đang chọn vào ô File name.
    fn show_sel(&mut self) {
        let want = self.d.mode == Mode::Folder;
        let v: Vec<&str> = self.sel.iter().map(|&i| &self.rows[i]).filter(|r| r.dir == want).map(|r| r.name.as_str()).collect();
        let t = match v.len() {
            0 => return,
            1 => v[0].to_string(),
            _ => v.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(" "),
        };
        self.f.set("name", t);
    }

    fn warn(&mut self, t: String) {
        self.msg = Some(MsgBox::new(MsgIcon::Warning, self.d.title.as_deref().unwrap_or("Open"), t));
    }

    fn path(&self, t: &str) -> PathBuf {
        match t.strip_prefix('~') {
            Some(r) if r.is_empty() || r.starts_with('/') => home().join(r.trim_start_matches('/')),
            _ => self.cwd.join(t),
        }
    }

    /// Bấm Open, Save hoặc Select Folder.
    fn accept(&mut self) -> Option<Vec<PathBuf>> {
        let t = self.f.text("name").trim().to_string();
        if self.d.mode == Mode::Folder {
            let p = if t.is_empty() { self.cwd.clone() } else { self.path(&t) };
            if p.is_dir() {
                return Some(vec![p]);
            }
            self.warn(format!("{t}\nPath does not exist.\nCheck the path and try again."));
            return None;
        }
        if t.is_empty() {
            // đang chọn một thư mục thì mở nó
            if let [i] = self.sel[..] {
                if self.rows[i].dir {
                    self.go(self.cwd.join(&self.rows[i].name), true);
                }
            }
            return None;
        }
        if self.d.mode == Mode::Many && t.starts_with('"') {
            return Some(t.split('"').map(str::trim).filter(|s| !s.is_empty()).map(|s| self.path(s)).collect());
        }
        let p = self.path(t.trim_matches('"'));
        if p.is_dir() {
            self.go(p, true);
            self.f.set("name", "");
            return None;
        }
        let ext = self.ext();
        let q = with_ext(p.clone(), ext.first().map(String::as_str));
        if self.d.mode == Mode::Save {
            if !q.parent().is_some_and(Path::is_dir) {
                self.warn(format!("{}\nPath does not exist.\nCheck the path and try again.", q.display()));
            } else if q.exists() {
                self.msg = Some(MsgBox::ask("Confirm Save As", format!("{} already exists.\nDo you want to replace it?", q.file_name().unwrap_or_default().to_string_lossy()), "over").default(1));
                if let Some(m) = &mut self.msg {
                    m.icon = MsgIcon::Warning;
                }
                self.over = Some(q);
            } else {
                return Some(vec![q]);
            }
            return None;
        }
        let more = ext.iter().map(|e| with_ext(p.clone(), Some(e))).collect::<Vec<_>>();
        match [p].into_iter().chain(more).find(|x| x.is_file()) {
            Some(p) => Some(vec![p]),
            None => {
                self.warn(format!("{t}\nFile not found.\nCheck the file name and try again."));
                None
            }
        }
    }

    fn list(&mut self, ui: &mut Ui, r: Rect, live: bool) -> bool {
        let mut open = false;
        let p = ui.painter().clone();
        skin::border(&p, r, Color32::from_rgb(217, 217, 217));
        let r = r.shrink(1.0);
        p.rect_filled(r, 0.0, Color32::WHITE);
        let cols = [(r.width() - 370.0).max(140.0), 140.0, 120.0, 80.0];
        let mut x = r.left();
        for (i, n) in ["Name", "Date modified", "Type", "Size"].iter().enumerate() {
            let h = Rect::from_min_size(pos2(x, r.top()), vec2(cols[i], 22.0));
            let q = ui.interact(h, Id::unique(("head", i)), if live { Sense::click() } else { Sense::hover() });
            if q.hovered() && live {
                p.rect_filled(h, 0.0, Color32::from_rgb(217, 235, 249));
            }
            let c = p.with_clip_rect(h);
            let g = skin::text(&c, pos2(x + 8.0, h.center().y), Align2::LEFT_CENTER, n, skin::ide_font(), Color32::from_rgb(76, 96, 122));
            if self.sort.0 == i {
                let m = pos2(g.right() + 10.0, h.center().y);
                let s = if self.sort.1 { 1.0 } else { -1.0 };
                p.add(egui::Shape::line(vec![m + vec2(-3.0, 1.5 * s), m + vec2(0.0, -1.5 * s), m + vec2(3.0, 1.5 * s)], Stroke::new(1.0, skin::GRAY)));
            }
            p.vline(h.right() - 0.5, h.y_range(), Stroke::new(1.0, Color32::from_rgb(229, 229, 229)));
            if q.clicked() {
                self.sort = (i, self.sort.0 != i || !self.sort.1);
                self.resort();
            }
            x += cols[i];
        }
        let body = Rect::from_min_max(pos2(r.left(), r.top() + 23.0), r.max);
        if let Some(t) = self.err.as_deref().or(self.rows.is_empty().then_some("This folder is empty.")) {
            skin::text(&p, pos2(body.center().x, body.top() + 24.0), Align2::CENTER_CENTER, t, skin::ide_font(), skin::GRAY);
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(&self.cwd));
        child.set_clip_rect(body);
        const H: f32 = 21.0;
        let see = std::mem::take(&mut self.see).then(|| self.sel.last().copied()).flatten();
        egui::ScrollArea::vertical().auto_shrink(false).show(&mut child, |ui| {
            let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), H * self.rows.len() as f32), Sense::hover());
            if let Some(i) = see {
                ui.scroll_to_rect(Rect::from_min_size(all.min + vec2(0.0, H * i as f32), vec2(10.0, H)), None);
            }
            let clip = ui.clip_rect();
            let a = ((clip.top() - all.top()) / H).floor().max(0.0) as usize;
            let b = (((clip.bottom() - all.top()) / H).ceil().max(0.0) as usize).min(self.rows.len());
            for i in a..b {
                let rr = Rect::from_min_size(all.min + vec2(0.0, H * i as f32), vec2(all.width(), H));
                let q = ui.interact(rr, Id::unique(("row", i)), if live { Sense::click() } else { Sense::hover() });
                let on = self.sel.contains(&i);
                let p = ui.painter();
                if on || q.hovered() && live {
                    p.rect_filled(rr, 0.0, if on { Color32::from_rgb(204, 232, 255) } else { Color32::from_rgb(229, 243, 255) });
                }
                let row = &self.rows[i];
                icon(p, pos2(rr.left() + 8.0, rr.top() + 3.0), row.dir);
                let mut x = rr.left();
                let cells = [row.name.clone(), when(row.time), kind(row), if row.dir { String::new() } else { kb(row.size) }];
                for (k, t) in cells.iter().enumerate() {
                    let c = p.with_clip_rect(clip.intersect(Rect::from_min_size(pos2(x, rr.top()), vec2(cols[k] - 4.0, H))));
                    let (px, al) = match k {
                        0 => (x + 28.0, Align2::LEFT_CENTER),
                        3 => (x + cols[k] - 10.0, Align2::RIGHT_CENTER),
                        _ => (x + 8.0, Align2::LEFT_CENTER),
                    };
                    skin::text(&c, pos2(px, rr.center().y), al, t, skin::ide_font(), if k == 0 { skin::TEXT } else { Color32::from_rgb(109, 109, 109) });
                    x += cols[k];
                }
                if q.double_clicked() {
                    self.sel = vec![i];
                    self.show_sel();
                    open = true;
                } else if q.clicked() {
                    let m = ui.input(|k| k.modifiers);
                    if self.d.mode == Mode::Many && m.command {
                        match self.sel.iter().position(|&k| k == i) {
                            Some(k) => drop(self.sel.remove(k)),
                            None => self.sel.push(i),
                        }
                        self.anchor = i;
                    } else if self.d.mode == Mode::Many && m.shift {
                        self.sel = (self.anchor.min(i)..=self.anchor.max(i)).collect();
                    } else {
                        self.sel = vec![i];
                        self.anchor = i;
                    }
                    self.show_sel();
                    ui.memory_mut(|m| m.request_focus(Id::unique("list")));
                }
            }
        });
        open
    }

    fn side(&mut self, ui: &mut Ui, r: Rect, live: bool) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0.0, Color32::WHITE);
        skin::border(&p, r, Color32::from_rgb(217, 217, 217));
        let mut go = None;
        for (i, (n, d)) in self.places.iter().enumerate() {
            let b = Rect::from_min_size(r.min + vec2(1.0, 5.0 + 24.0 * i as f32), vec2(r.width() - 2.0, 24.0));
            let q = ui.interact(b, Id::unique(("place", i)), if live { Sense::click() } else { Sense::hover() });
            if *d == self.cwd {
                p.rect_filled(b, 0.0, Color32::from_rgb(217, 217, 217));
            } else if q.hovered() && live {
                p.rect_filled(b, 0.0, Color32::from_rgb(229, 243, 255));
            }
            icon(&p, b.min + vec2(9.0, 4.0), true);
            skin::text(&p.with_clip_rect(b), pos2(b.left() + 30.0, b.center().y), Align2::LEFT_CENTER, n, skin::ide_font(), skin::TEXT);
            if q.clicked() {
                go = Some(d.clone());
            }
        }
        if let Some(d) = go {
            self.go(d, true);
        }
    }

    fn arrows(&mut self, ui: &Ui, live: bool) {
        for (i, on) in [!self.back.is_empty(), self.cwd.parent().is_some()].into_iter().enumerate() {
            let b = Rect::from_min_size(pos2(8.0 + 32.0 * i as f32, 8.0), vec2(28.0, 24.0));
            let q = ui.interact(b, Id::unique(("nav", i)), if live && on { Sense::click() } else { Sense::hover() }).on_hover_text(["Back", "Up one level"][i]);
            if q.hovered() && on && live {
                ui.painter().rect_filled(b, 0.0, Color32::from_rgb(229, 243, 255));
            }
            let (m, s) = (b.center(), Stroke::new(1.6, if on { Color32::from_rgb(60, 60, 60) } else { Color32::from_rgb(190, 190, 190) }));
            let d = |x: f32, y: f32| if i == 0 { m + vec2(x, y) } else { m + vec2(y, x) };
            ui.painter().line_segment([d(-6.0, 0.0), d(6.0, 0.0)], s);
            ui.painter().line_segment([d(-6.0, 0.0), d(-1.5, -4.5)], s);
            ui.painter().line_segment([d(-6.0, 0.0), d(-1.5, 4.5)], s);
            if q.clicked() {
                self.move_to(i == 1);
            }
        }
    }
    fn move_to(&mut self, up: bool) {
        if up {
            if let Some(p) = self.cwd.parent().map(Path::to_path_buf) {
                self.go(p, true);
            }
        } else if let Some(p) = self.back.pop() {
            self.go(p, false);
        }
    }

    fn mkdir(&mut self) {
        let n = (1..).map(|i| if i == 1 { "New folder".to_string() } else { format!("New folder ({i})") }).find(|n| !self.cwd.join(n).exists()).unwrap();
        // gõ sẵn tên ở ô File name thì dùng tên đó
        let t = self.f.text("name").trim().to_string();
        let n = if self.d.mode == Mode::Folder && !t.is_empty() && !self.path(&t).exists() { t } else { n };
        if let Err(e) = std::fs::create_dir(self.cwd.join(&n)) {
            return self.warn(format!("Unable to create the folder '{n}'.\n{e}"));
        }
        self.load();
        self.sel = self.rows.iter().position(|r| r.name == n).into_iter().collect();
        self.see = true;
        self.show_sel();
    }
}

fn icon(p: &egui::Painter, at: egui::Pos2, dir: bool) {
    let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(at + vec2(x, y), vec2(w, h));
    if dir {
        p.rect_filled(r(0.0, 1.0, 7.0, 4.0), 0.0, Color32::from_rgb(232, 178, 60));
        p.rect_filled(r(0.0, 3.0, 15.0, 11.0), 0.0, Color32::from_rgb(232, 178, 60));
        p.rect_filled(r(0.0, 5.0, 15.0, 9.0), 0.0, Color32::from_rgb(255, 217, 118));
    } else {
        p.rect_filled(r(2.0, 0.0, 11.0, 15.0), 0.0, Color32::WHITE);
        skin::border(p, r(2.0, 0.0, 11.0, 15.0), Color32::from_rgb(150, 150, 150));
        for y in [4.0, 7.0, 10.0] {
            p.rect_filled(r(4.0, y, 7.0, 1.0), 0.0, Color32::from_rgb(180, 190, 205));
        }
    }
}

impl eframe::App for Pick {
    fn ui(&mut self, ui: &mut Ui, _f: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let full = Rect::from_min_size(pos2(0.0, 0.0), ctx.content_rect().size());
        let live = self.msg.is_none();
        self.frames += 1;
        if self.frames == 1 {
            let id = self.f.wid("name");
            let n = self.f.text("name").chars().count();
            let stem = Path::new(self.f.text("name")).file_stem().map_or(n, |s| s.to_string_lossy().chars().count());
            ctx.memory_mut(|m| m.request_focus(id));
            let mut s = egui::text_edit::TextEditState::default();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(stem))));
            s.store(&ctx, id);
        }
        let on_list = ctx.memory(|m| m.has_focus(Id::unique("list")));
        let addr = ctx.memory(|m| m.has_focus(self.f.wid("addr")));
        let mut ok = false;
        let mut done = None;
        for e in self.f.show(ui, full, live) {
            match e {
                Ev::Click(i) if i == "ok" => ok = !addr,
                Ev::Click(i) if i == "cancel" => done = Some(vec![]),
                Ev::Click(i) if i == "new" => self.mkdir(),
                Ev::Change(i) if i == "type" => {
                    self.load();
                    self.retype();
                }
                Ev::Change(i) if i == "name" => self.sel.clear(),
                Ev::Enter(i) if i == "addr" => {
                    let t = self.f.text("addr").trim().to_string();
                    let p = self.path(&t);
                    if p.is_dir() {
                        self.go(p, true);
                    } else {
                        self.warn(format!("Can't find '{t}'. Check the spelling and try again."));
                    }
                }
                _ => {}
            }
        }
        self.arrows(ui, live);
        let (top, bot) = (40.0, full.bottom() - 82.0);
        self.side(ui, Rect::from_min_max(pos2(8.0, top), pos2(160.0, bot)), live);
        let area = Rect::from_min_max(pos2(166.0, top), pos2(full.right() - 8.0, bot));
        ui.interact(Rect::from_min_size(area.min, vec2(1.0, 1.0)), Id::unique("list"), Sense::focusable_noninteractive());
        if self.list(ui, area, live) {
            let i = self.sel[0];
            if self.rows[i].dir {
                self.go(self.cwd.join(&self.rows[i].name), true);
                if self.d.mode != Mode::Save {
                    self.f.set("name", "");
                }
            } else {
                ok = true;
            }
        }
        if live && on_list {
            ctx.memory_mut(|m| m.set_focus_lock_filter(Id::unique("list"), egui::EventFilter { vertical_arrows: true, ..Default::default() }));
            let (up, dn, back) = ctx.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Backspace)));
            let cur = self.sel.last().copied();
            let to = if up { cur.map(|i| i.saturating_sub(1)) } else if dn { Some(cur.map_or(0, |i| i + 1)) } else { None };
            if let Some(i) = to.filter(|i| *i < self.rows.len()) {
                self.sel = vec![i];
                self.anchor = i;
                self.see = true;
                self.show_sel();
            }
            if back {
                self.move_to(true);
            }
            // Enter trên một thư mục đang chọn là mở thư mục đó
            if let ([i], true) = (&self.sel[..], ok) {
                if self.rows[*i].dir && self.d.mode != Mode::Folder {
                    self.go(self.cwd.join(&self.rows[*i].name), true);
                    ok = false;
                }
            }
        }
        if ok {
            done = self.accept();
        }
        let was = self.msg.is_some();
        if let Some((t, a)) = dialog::message_box(&ctx, &mut self.msg) {
            if let (Some(p), true) = (self.over.take(), t == "over" && a == dialog::Answer::Yes) {
                done = Some(vec![p]);
            }
        } else if !was && done.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            done = Some(vec![]);
        }
        if let Some(v) = done {
            if !v.is_empty() {
                assets::save_config(&last_file(), &Last { dir: Some(self.cwd.clone()) });
            }
            println!("{}", serde_json::to_string(&v).unwrap());
            std::process::exit(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_names() {
        let e = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(fits("BAI1.HEX", &e(&["bin", "hex"])) && !fits("a.txt", &e(&["hex"])) && fits("a", &e(&["*"])) && fits("a", &[]));
        assert_eq!(with_ext("/a/b".into(), Some("c")), PathBuf::from("/a/b.c"));
        assert_eq!(with_ext("/a/b.h".into(), Some("c")), PathBuf::from("/a/b.h"));
        assert_eq!(with_ext("/a/b".into(), Some("*")), PathBuf::from("/a/b"));
        assert_eq!((kb(1), kb(1025), kb(1234567)), ("1 KB".into(), "2 KB".into(), "1,206 KB".into()));
    }

    #[test]
    fn save_and_open_rules() {
        let t = std::env::temp_dir().join(format!("stm32-hop-file-{}", std::process::id()));
        std::fs::create_dir_all(t.join("con")).unwrap();
        std::fs::write(t.join("cu.c"), "").unwrap();
        let mk = |m, n: &str| {
            let mut p = Pick::new(FileDialog { mode: m, dir: Some(t.clone()), filters: vec![("*.c".into(), vec!["c".into()])], ..Default::default() });
            p.f.set("name", n);
            p
        };
        let d = t.canonicalize().unwrap();
        assert_eq!(mk(Mode::Save, "moi").accept(), Some(vec![d.join("moi.c")]));
        let mut p = mk(Mode::Save, "cu");
        assert_eq!((p.accept(), p.over.clone()), (None, Some(d.join("cu.c"))));
        assert_eq!(mk(Mode::Open, "cu").accept(), Some(vec![d.join("cu.c")]));
        let mut p = mk(Mode::Open, "khong co");
        assert!(p.accept().is_none() && p.msg.is_some());
        let mut p = mk(Mode::Open, "con");
        assert!(p.accept().is_none() && p.cwd == d.join("con"));
        assert_eq!(mk(Mode::Folder, "").accept(), Some(vec![d.clone()]));
        assert_eq!(mk(Mode::Many, "\"cu.c\" \"b.c\"").accept(), Some(vec![d.join("cu.c"), d.join("b.c")]));
        std::fs::remove_dir_all(t).unwrap();
    }
}
