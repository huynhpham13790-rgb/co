//! Ô soạn thảo C: vẽ, bàn phím, chuột, gợi ý code, thanh đánh dấu bên trái.
use crate::{
    lex::{self, Syms, Tok, What},
    text::{Find, Pos, Text},
    ui::hex,
};
use egui::{pos2, text::LayoutJob, vec2, Align2, Color32, Event, Id, Key, Pos2, Rect, Sense, Stroke, TextFormat, Ui};
use std::{path::PathBuf, time::SystemTime};
use winkit::{
    scroll::{self, BAR},
    skin,
};

pub const ROW: f32 = 15.0;
const RULER: f32 = 13.0;

pub struct FileEd {
    pub path: PathBuf,
    pub title: String,
    pub text: Text,
    pub mtime: Option<SystemTime>,
    pub scroll: (f32, f32),
    /// Trạng thái "đang trong chú thích" ở đầu mỗi dòng, tính theo rev.
    states: (u64, Vec<bool>),
    pub outline: Vec<lex::Item>,
    outline_rev: u64,
    ensure: bool,
    /// Bảng gợi ý: (danh sách, mục chọn, số ký tự đã gõ).
    assist: Option<(Vec<(String, String, What)>, usize, usize)>,
    /// Dòng có lỗi/cảnh báo sau lần build cuối.
    pub marks: Vec<(usize, bool, String)>,
    drag: bool,
    blink: f64,
}

pub enum EdEv {
    ToggleBp(usize),
    Decl(String),
    Context(Pos2),
    /// Người dùng bấm vào editor.
    Focus,
}

/// Những thứ editor cần biết khi vẽ.
pub struct Env<'a> {
    pub syms: &'a Syms,
    /// Dòng có breakpoint và nó có bật không.
    pub bps: &'a [(usize, bool)],
    /// Dòng CPU đang dừng.
    pub pc: Option<usize>,
    pub live: bool,
    pub hover: &'a dyn Fn(&str) -> Option<String>,
}

pub fn id_of(p: &std::path::Path) -> Id {
    Id::unique(("editor", p))
}

impl FileEd {
    pub fn open(path: PathBuf, title: String) -> std::io::Result<Self> {
        let d = std::fs::read(&path)?;
        // file cũ trên Windows có thể không phải UTF-8
        let s = String::from_utf8(d).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect());
        let mtime = path.metadata().ok().and_then(|m| m.modified().ok());
        Ok(FileEd { path, title, text: Text::new(&s), mtime, scroll: (0.0, 0.0), states: (u64::MAX, vec![]), outline: vec![], outline_rev: u64::MAX, ensure: false, assist: None, marks: vec![], drag: false, blink: 0.0 })
    }
    pub fn save(&mut self) -> std::io::Result<()> {
        std::fs::write(&self.path, self.text.to_file())?;
        self.text.mark_saved();
        self.mtime = self.path.metadata().ok().and_then(|m| m.modified().ok());
        Ok(())
    }
    pub fn go(&mut self, a: Pos, b: Pos) {
        self.text.sel = self.text.clamp(a);
        self.text.cur = self.text.clamp(b);
        self.ensure = true;
    }
    pub fn go_line(&mut self, l: usize) {
        self.go((l, 0), (l, 0));
    }
    pub fn is_c(&self) -> bool {
        self.path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e, "c" | "h" | "cpp" | "hpp" | "cc"))
    }
    pub fn sync(&mut self) {
        if self.states.0 != self.text.rev {
            let mut open = false;
            let v = self
                .text
                .lines
                .iter()
                .map(|l| {
                    let was = open;
                    open = lex::line(l, open).1;
                    was
                })
                .collect();
            self.states = (self.text.rev, v);
        }
        if self.outline_rev != self.text.rev {
            self.outline = if self.is_c() { lex::outline(&self.text.all()) } else { vec![] };
            self.outline_rev = self.text.rev;
        }
    }
    pub fn find_next(&mut self, q: &Find) -> bool {
        let (a, b) = self.text.range();
        match self.text.find(q, if q.back { a } else { b }) {
            Some((a, b)) => {
                self.go(a, b);
                true
            }
            None => false,
        }
    }

    fn assist_open(&mut self, syms: &Syms, auto: bool) {
        let t = &self.text;
        let before: String = t.lines[t.cur.0][..t.cur.1].iter().collect();
        let (n, v) = syms.complete(&before, &t.all());
        if v.len() == 1 && !auto {
            let s = v[0].0.clone();
            return self.accept(&s, n, v[0].2);
        }
        self.assist = (!v.is_empty()).then_some((v, 0, n));
    }
    fn accept(&mut self, s: &str, n: usize, k: What) {
        let (l, c) = self.text.cur;
        self.text.end_group();
        self.text.replace((l, c - n), (l, c), s);
        if matches!(k, What::Func | What::Proto) && self.text.lines[l].get(self.text.cur.1) != Some(&'(') {
            self.text.type_char('(');
        }
        self.text.end_group();
        self.assist = None;
    }

    /// Xử lý phím khi editor đang giữ bàn phím.
    fn keys(&mut self, ui: &Ui, env: &Env, rows: usize, ev: &mut Vec<EdEv>) {
        for e in ui.input(|i| i.events.clone()) {
            let t = &mut self.text;
            match e {
                Event::Copy | Event::Cut => {
                    if t.has_sel() {
                        ui.ctx().copy_text(t.selected());
                        if matches!(e, Event::Cut) {
                            t.end_group();
                            t.insert("");
                            t.end_group();
                        }
                    }
                }
                Event::Paste(s) => {
                    t.end_group();
                    t.insert(&s);
                    t.end_group();
                    self.ensure = true;
                }
                Event::Text(s) => {
                    for c in s.chars().filter(|c| !c.is_control()) {
                        self.text.type_char(c);
                    }
                    self.ensure = true;
                    let t = &self.text;
                    let before: String = t.lines[t.cur.0][..t.cur.1].iter().collect();
                    if self.is_c() && (before.ends_with("->") || before.ends_with('.')) {
                        self.assist_open(env.syms, true);
                    } else if self.assist.is_some() {
                        if s.chars().all(|c| c.is_alphanumeric() || c == '_') {
                            self.assist_open(env.syms, true);
                        } else {
                            self.assist = None;
                        }
                    }
                }
                Event::Key { key, pressed: true, modifiers: m, .. } => {
                    self.ensure |= !matches!(key, Key::Escape);
                    let ctrl = m.command || m.ctrl;
                    if let Some((v, i, n)) = &mut self.assist {
                        let pick = matches!(key, Key::Enter | Key::Tab);
                        match key {
                            Key::ArrowDown => *i = (*i + 1) % v.len(),
                            Key::ArrowUp => *i = (*i + v.len() - 1) % v.len(),
                            Key::PageDown => *i = (*i + 9).min(v.len() - 1),
                            Key::PageUp => *i = i.saturating_sub(9),
                            Key::Escape => self.assist = None,
                            _ if pick => {
                                let (s, _, k) = v[*i].clone();
                                let n = *n;
                                self.accept(&s, n, k);
                            }
                            Key::Backspace => {
                                self.backspace(false);
                                self.assist_open(env.syms, true);
                            }
                            Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End => self.assist = None,
                            _ => {}
                        }
                        if pick || matches!(key, Key::ArrowDown | Key::ArrowUp | Key::PageDown | Key::PageUp | Key::Escape | Key::Backspace) {
                            continue;
                        }
                    }
                    let cur = self.text.cur;
                    let t = &self.text;
                    let vert = |d: isize| {
                        let l = (cur.0 as isize + d).clamp(0, t.lines.len() as isize - 1) as usize;
                        t.from_vis(l, t.vis(cur) as f32)
                    };
                    let to = match key {
                        Key::ArrowLeft if ctrl => Some(t.word_left(cur)),
                        Key::ArrowRight if ctrl => Some(t.word_right(cur)),
                        Key::ArrowLeft if t.has_sel() && !m.shift => Some(t.range().0),
                        Key::ArrowRight if t.has_sel() && !m.shift => Some(t.range().1),
                        Key::ArrowLeft => Some(t.left(cur)),
                        Key::ArrowRight => Some(t.right(cur)),
                        Key::ArrowUp if !m.alt && !ctrl => Some(vert(-1)),
                        Key::ArrowDown if !m.alt && !ctrl => Some(vert(1)),
                        Key::PageUp => Some(vert(-(rows as isize))),
                        Key::PageDown => Some(vert(rows as isize)),
                        Key::Home if ctrl => Some((0, 0)),
                        Key::End if ctrl => Some((t.lines.len() - 1, t.lines.last().unwrap().len())),
                        // Home nhảy tới chữ đầu dòng, bấm nữa thì về cột 0
                        Key::Home => {
                            let f = t.lines[cur.0].iter().position(|c| !c.is_whitespace()).unwrap_or(0);
                            Some((cur.0, if cur.1 == f { 0 } else { f }))
                        }
                        Key::End => Some((cur.0, t.lines[cur.0].len())),
                        _ => None,
                    };
                    if let Some(p) = to {
                        let t = &mut self.text;
                        t.cur = p;
                        if !m.shift {
                            t.sel = p;
                        }
                        t.end_group();
                        continue;
                    }
                    let t = &mut self.text;
                    match key {
                        Key::Enter if m.shift => {
                            let e = (cur.0, t.lines[cur.0].len());
                            (t.cur, t.sel) = (e, e);
                            t.enter();
                        }
                        Key::Enter if !ctrl => t.enter(),
                        Key::Tab if !ctrl => t.tab(m.shift),
                        Key::Backspace => self.backspace(ctrl),
                        Key::Delete => {
                            if !t.has_sel() {
                                t.sel = if ctrl { t.word_right(cur) } else { t.right(cur) };
                            }
                            t.insert("");
                        }
                        Key::A if ctrl => (t.sel, t.cur) = ((0, 0), (t.lines.len() - 1, t.lines.last().unwrap().len())),
                        Key::Z if ctrl && !m.shift => t.undo(),
                        Key::Y if ctrl => t.redo(),
                        Key::D if ctrl => t.delete_line(),
                        Key::Slash if ctrl => t.comment(),
                        Key::I if ctrl => t.reindent(),
                        Key::F if ctrl && m.shift => t.reindent(),
                        Key::ArrowUp if m.alt => t.move_lines(false),
                        Key::ArrowDown if m.alt => t.move_lines(true),
                        Key::Space if ctrl => self.assist_open(env.syms, false),
                        Key::B if ctrl && m.shift => ev.push(EdEv::ToggleBp(cur.0)),
                        Key::F3 => {
                            let (a, b) = t.word_at(cur);
                            ev.push(EdEv::Decl(t.slice(a, b)));
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
    fn backspace(&mut self, word: bool) {
        let t = &mut self.text;
        if !t.has_sel() {
            let (l, c) = t.cur;
            // cặp ngoặc rỗng vừa tự sinh thì xóa cả hai
            let near = (c > 0).then(|| (t.lines[l][c - 1], t.lines[l].get(c).copied()));
            if matches!(near, Some(('(', Some(')')) | ('[', Some(']')) | ('"', Some('"')) | ('\'', Some('\'')))) {
                t.cur = (l, c + 1);
            }
            t.sel = if word { t.word_left((l, c)) } else { t.left((l, c)) };
        }
        t.insert("");
    }

    pub fn show(&mut self, ui: &mut Ui, r: Rect, env: &Env) -> Vec<EdEv> {
        self.sync();
        let mut ev = vec![];
        let id = id_of(&self.path);
        let font = skin::mono(13.0);
        let cw = ui.ctx().fonts_mut(|f| f.layout_no_wrap("M".repeat(64), font.clone(), Color32::BLACK).size().x) / 64.0;
        let digits = self.text.lines.len().to_string().len().max(2);
        let gut = RULER + digits as f32 * cw + 3.0;
        let view = Rect::from_min_max(pos2(r.left() + gut, r.top()), r.max - vec2(BAR + 14.0, BAR));
        let rows = (view.height() / ROW) as usize;
        let full = Rect::from_min_max(r.min, view.max);

        let q = ui.interact(full, id, if env.live { Sense::click_and_drag() } else { Sense::hover() });
        let focus = ui.memory(|m| m.has_focus(id));
        if focus {
            ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true }));
            if env.live {
                let before = (self.text.rev, self.text.cur);
                self.keys(ui, env, rows.max(2) - 1, &mut ev);
                if before != (self.text.rev, self.text.cur) {
                    self.blink = ui.input(|i| i.time);
                }
                self.sync();
            }
        }
        if q.contains_pointer() && env.live {
            let d = ui.input(|i| i.smooth_scroll_delta());
            self.scroll.1 -= d.y;
            self.scroll.0 -= d.x;
        }
        let total_h = self.text.lines.len() as f32 * ROW;
        let at = |s: &Self, p: Pos2| {
            let l = (((p.y - r.top() + s.scroll.1) / ROW).max(0.0) as usize).min(s.text.lines.len() - 1);
            s.text.from_vis(l, (p.x - view.left() + s.scroll.0) / cw)
        };
        if let Some(p) = q.interact_pointer_pos() {
            let ruler = p.x < view.left();
            if ui.input(|i| i.pointer.any_pressed()) {
                ui.memory_mut(|m| m.request_focus(id));
                ev.push(EdEv::Focus);
                self.assist = None;
                let c = at(self, p);
                let (a, b) = self.text.range();
                let keep = ui.input(|i| i.pointer.secondary_down()) && a <= c && c <= b && a != b;
                if !ruler && !keep {
                    self.text.end_group();
                    self.text.cur = c;
                    if !ui.input(|i| i.modifiers.shift) {
                        self.text.sel = c;
                    }
                    self.drag = true;
                    self.blink = ui.input(|i| i.time);
                    if ui.input(|i| i.modifiers.command) {
                        let (a, b) = self.text.word_at(c);
                        ev.push(EdEv::Decl(self.text.slice(a, b)));
                    }
                }
            } else if q.dragged_by(egui::PointerButton::Primary) && self.drag {
                self.text.cur = at(self, p);
                self.ensure = true;
            }
            if q.double_clicked() {
                let c = at(self, p);
                if ruler {
                    ev.push(EdEv::ToggleBp(c.0));
                } else {
                    (self.text.sel, self.text.cur) = self.text.word_at(c);
                }
            } else if q.triple_clicked() && !ruler {
                let l = at(self, p).0;
                (self.text.sel, self.text.cur) = ((l, 0), (l, self.text.lines[l].len()));
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            self.drag = false;
        }
        if q.secondary_clicked() {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                ev.push(EdEv::Context(p));
            }
        }

        // cuộn cho thấy con trỏ
        let max_w = self.text.lines.iter().map(|l| l.len()).max().unwrap_or(0) as f32 * cw * 1.3 + 40.0;
        if self.ensure {
            let y = self.text.cur.0 as f32 * ROW;
            if y < self.scroll.1 {
                self.scroll.1 = if self.scroll.1 - y > view.height() { y - view.height() / 2.0 } else { y };
            } else if y + ROW > self.scroll.1 + view.height() {
                self.scroll.1 = if y - self.scroll.1 > 2.0 * view.height() { y - view.height() / 2.0 } else { y + ROW - view.height() };
            }
            let x = self.text.vis(self.text.cur) as f32 * cw;
            if x < self.scroll.0 {
                self.scroll.0 = (x - 20.0).max(0.0);
            } else if x > self.scroll.0 + view.width() - 10.0 {
                self.scroll.0 = x - view.width() + 40.0;
            }
            self.ensure = false;
        }
        self.scroll.1 = self.scroll.1.clamp(0.0, (total_h - view.height()).max(0.0)).round();
        self.scroll.0 = self.scroll.0.clamp(0.0, (max_w - view.width()).max(0.0)).round();

        // ---------------------------------------------------------- vẽ
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        p.rect_filled(r, 0.0, Color32::WHITE);
        let ruler = Rect::from_min_max(r.min, pos2(r.left() + RULER, view.bottom()));
        p.rect_filled(ruler, 0.0, hex(0xf0f0f0));
        let tp = p.with_clip_rect(Rect::from_min_max(view.min, view.max));
        let first = (self.scroll.1 / ROW) as usize;
        let (a, b) = self.text.range();
        let y0 = r.top() - self.scroll.1;
        let x0 = view.left() - self.scroll.0;
        for l in first..(first + rows + 2).min(self.text.lines.len()) {
            let y = y0 + l as f32 * ROW;
            let lr = Rect::from_min_size(pos2(view.left(), y), vec2(view.width(), ROW));
            if env.pc == Some(l) {
                tp.rect_filled(lr, 0.0, hex(0xc6dbae));
            } else if l == self.text.cur.0 && !self.text.has_sel() {
                tp.rect_filled(lr, 0.0, hex(0xe8f2fe));
            }
            if a != b && a.0 <= l && l <= b.0 {
                let s = if l == a.0 { self.text.vis(a) } else { 0 } as f32 * cw;
                let e = if l == b.0 { x0 + self.text.vis(b) as f32 * cw } else { view.right() };
                tp.rect_filled(Rect::from_min_max(pos2(x0 + s, y), pos2(e, y + ROW)), 0.0, if focus { hex(0x3399ff) } else { hex(0xc8d8ea) });
            }
            let job = self.job(l, env.syms, if focus { Some((a, b)) } else { None });
            if !job.is_empty() {
                tp.galley(pos2(x0, y), ui.ctx().fonts_mut(|f| f.layout_job(job)), Color32::BLACK);
            }
            skin::text(&p.with_clip_rect(Rect::from_min_max(r.min, view.max)), pos2(view.left() - 3.0, y), Align2::RIGHT_TOP, &(l + 1).to_string(), font.clone(), hex(0x787878));
            let c = pos2(r.left() + RULER / 2.0, y + ROW / 2.0);
            let rp = p.with_clip_rect(ruler);
            if let Some((_, warn, _)) = self.marks.iter().find(|m| m.0 == l) {
                rp.circle_filled(c, 5.0, if *warn { hex(0xf0b000) } else { hex(0xd83030) });
                skin::text(&rp, c, Align2::CENTER_CENTER, if *warn { "!" } else { "x" }, skin::bold(9.0), Color32::WHITE);
            }
            if let Some((_, on)) = env.bps.iter().find(|b| b.0 == l) {
                let ic = if *on { "eclipse.debug.ui/full/obj16/brkp_obj" } else { "eclipse.debug.ui/full/obj16/brkpd_obj" };
                if !crate::ui::icon(ui, Rect::from_center_size(c, vec2(16.0, 16.0)), ic, true) {
                    rp.circle(c, 5.0, if *on { hex(0xd8200c) } else { Color32::WHITE }, Stroke::new(1.0, hex(0x901000)));
                }
            }
            if env.pc == Some(l) {
                rp.add(egui::Shape::convex_polygon(vec![c + vec2(-4.0, -4.0), c + vec2(4.0, 0.0), c + vec2(-4.0, 4.0)], hex(0x3f9f3f), Stroke::NONE));
            }
        }
        if focus {
            let t = ui.input(|i| i.time) - self.blink;
            if (t * 2.0) as i64 % 2 == 0 {
                let c = self.text.cur;
                let q = pos2((x0 + self.text.vis(c) as f32 * cw).round(), y0 + c.0 as f32 * ROW);
                tp.rect_filled(Rect::from_min_size(q, vec2(1.5, ROW)), 0.0, Color32::BLACK);
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        }
        p.vline(view.left() - 1.5, r.top()..=view.bottom(), Stroke::new(1.0, hex(0xe8e8e8)));

        // thanh tổng quan bên phải
        let ov = Rect::from_min_max(pos2(r.right() - 14.0, r.top()), pos2(r.right(), view.bottom()));
        p.rect_filled(ov, 0.0, hex(0xf0f0f0));
        for (l, warn, _) in &self.marks {
            let y = ov.top() + 17.0 + (*l as f32 / self.text.lines.len() as f32) * (ov.height() - 34.0);
            let m = Rect::from_min_size(pos2(ov.left() + 2.0, y), vec2(10.0, 4.0));
            p.rect_filled(m, 0.0, if *warn { hex(0xf4c25b) } else { hex(0xe06060) });
            if ui.interact(m, id.with(("ov", l)), Sense::click()).clicked() {
                self.text.cur = (*l, 0);
                self.text.sel = self.text.cur;
                self.ensure = true;
            }
        }
        scroll::bar(ui, "ed-v", Rect::from_min_max(pos2(view.right(), r.top()), pos2(view.right() + BAR, view.bottom())), true, total_h, view.height(), ROW, &mut self.scroll.1);
        scroll::bar(ui, "ed-h", Rect::from_min_max(pos2(r.left(), view.bottom()), pos2(r.right() - 14.0, r.bottom())), false, max_w, view.width(), 24.0, &mut self.scroll.0);

        // rê chuột: xem lỗi hoặc giá trị biến khi debug
        if let Some(h) = q.hover_pos().filter(|_| env.live && self.assist.is_none()) {
            let c = at(self, h);
            let tip = if h.x < view.left() {
                self.marks.iter().filter(|m| m.0 == c.0).map(|m| m.2.clone()).reduce(|a, b| a + "\n" + &b)
            } else {
                let (a, b) = self.text.word_at(c);
                let over = h.y < y0 + total_h && self.text.vis(b) as f32 * cw + x0 >= h.x && a != b;
                over.then(|| (env.hover)(&self.text.slice(a, b))).flatten()
            };
            if let Some(t) = tip {
                q.clone().on_hover_text_at_pointer(t);
            }
        }
        self.popup(ui, pos2(x0 + self.text.vis(self.text.cur) as f32 * cw, y0 + (self.text.cur.0 + 1) as f32 * ROW), focus);
        ev
    }

    fn popup(&mut self, ui: &mut Ui, at: Pos2, focus: bool) {
        let Some((v, i, n)) = self.assist.clone() else { return };
        if !focus {
            self.assist = None;
            return;
        }
        let rows = v.len().min(10);
        let size = vec2(330.0, rows as f32 * 18.0 + 2.0);
        let scr = ui.ctx().content_rect();
        let y = if at.y + size.y > scr.bottom() { at.y - ROW - size.y } else { at.y };
        let full = Rect::from_min_size(pos2(at.x.min(scr.right() - size.x), y), size);
        let top = i.saturating_sub(rows - 1);
        let mut pick = None;
        egui::Area::new(Id::unique("assist")).order(egui::Order::Tooltip).fixed_pos(full.min).constrain(false).show(ui.ctx(), |ui| {
            ui.set_clip_rect(full);
            let p = ui.painter().clone();
            p.rect(full, 0.0, Color32::WHITE, Stroke::new(1.0, hex(0x808080)), egui::StrokeKind::Inside);
            for k in 0..rows {
                let (name, sig, kind) = &v[top + k];
                let r = Rect::from_min_size(full.min + vec2(1.0, 1.0 + k as f32 * 18.0), vec2(size.x - 2.0, 18.0));
                let on = top + k == i;
                if on {
                    p.rect_filled(r, 0.0, hex(0x3399ff));
                }
                crate::ui::icon(ui, Rect::from_min_size(r.min + vec2(2.0, 1.0), vec2(16.0, 16.0)), item_icon(*kind), true);
                let g = skin::text(&p, pos2(r.left() + 22.0, r.center().y), Align2::LEFT_CENTER, name, skin::ide_font(), if on { Color32::WHITE } else { Color32::BLACK });
                skin::text(&p, pos2(g.right(), r.center().y), Align2::LEFT_CENTER, sig, skin::ide_font(), if on { Color32::WHITE } else { hex(0x907040) });
                if ui.interact(r, Id::unique(("assist", k)), Sense::click()).clicked() {
                    pick = Some((name.clone(), *kind));
                }
            }
        });
        if let Some((s, k)) = pick {
            self.accept(&s, n, k);
            ui.memory_mut(|m| m.request_focus(id_of(&self.path)));
        }
    }

    /// Một dòng đã tô màu.
    fn job(&self, l: usize, syms: &Syms, sel: Option<(Pos, Pos)>) -> LayoutJob {
        let line = &self.text.lines[l];
        let c = self.is_c() || self.path.extension().is_some_and(|e| e == "s" || e == "S");
        let toks = if c { lex::line(line, self.states.1.get(l).copied().unwrap_or(false)).0 } else { vec![(Tok::Plain, 0, line.len())] };
        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        let mut col = 0;
        for (k, s, e) in toks {
            let w: String = line[s..e].iter().collect();
            let (mut f, mut color, mut it) = (skin::mono(13.0), Color32::BLACK, false);
            match k {
                Tok::Keyword => (f, color) = (skin::mono_bold(13.0), hex(0x7f0055)),
                Tok::Comment => color = hex(0x3f7f5f),
                Tok::Str => color = hex(0x2a00ff),
                Tok::Field => color = hex(0x0000c0),
                Tok::Ident if syms.enums.contains(&w) => (color, it) = (hex(0x0000c0), true),
                Tok::Ident if self.outline.iter().any(|i| matches!(i.kind, What::Func | What::Proto) && i.line == l && i.name == w) => f = skin::mono_bold(13.0),
                _ => {}
            }
            let mut out = String::new();
            let mut run = |out: &mut String, on: bool| {
                if !out.is_empty() {
                    job.append(out, 0.0, TextFormat { font_id: f.clone(), color: if on { Color32::WHITE } else { color }, italics: it, line_height: Some(ROW), ..Default::default() });
                    out.clear();
                }
            };
            let inside = |i: usize| sel.is_some_and(|(a, b)| a <= (l, i) && (l, i) < b);
            let mut was = inside(s);
            for (i, &ch) in line[s..e].iter().enumerate() {
                let on = inside(s + i);
                if on != was {
                    run(&mut out, was);
                    was = on;
                }
                if ch == '\t' {
                    let n = crate::text::TAB - col % crate::text::TAB;
                    out.extend(std::iter::repeat_n(' ', n));
                    col += n;
                } else {
                    out.push(ch);
                    col += 1;
                }
            }
            run(&mut out, was);
        }
        job
    }
}

pub fn item_icon(k: What) -> &'static str {
    match k {
        What::Include => "eclipse.cdt.ui/obj16/include_obj",
        What::Macro => "eclipse.cdt.ui/obj16/define_obj",
        What::Func => "eclipse.cdt.ui/obj16/function_obj",
        What::Proto => "eclipse.cdt.ui/obj16/cdeclaration_obj",
        What::Var => "eclipse.cdt.ui/obj16/variable_obj",
        What::Type => "eclipse.cdt.ui/obj16/typedef_obj",
        What::Enum => "eclipse.cdt.ui/obj16/enumerator_obj",
    }
}
