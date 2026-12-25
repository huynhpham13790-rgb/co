//! Form: đọc layout JSON, giữ trạng thái từng control theo id và vẽ đúng tọa độ gốc.
use crate::skin::{self, Look, Skin};
use egui::{pos2, vec2, Align2, Color32, Id, Key, Pos2, Rect, Sense, TextEdit, Ui, UiBuilder};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Ctl {
    pub id: String,
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub text: String,
    pub items: Vec<String>,
    pub sel: Option<i32>,
    pub hint: String,
    pub enabled: Option<bool>,
    pub visible: Option<bool>,
    pub checked: bool,
    pub readonly: bool,
    pub maxlen: Option<usize>,
    pub glyph: Option<String>,
    pub anchors: Vec<String>,
    pub align: String,
    pub sunken: bool,
    pub flat: bool,
    /// Combobox gõ được chữ (csDropDown).
    pub editable: bool,
    /// Cỡ chữ của memo, 0 = mặc định.
    pub font: f32,
    pub default: bool,
    pub group: bool,
    pub children: Vec<Ctl>,
}

/// Trạng thái thay đổi được của một control.
#[derive(Clone, Debug, Default)]
pub struct St {
    pub text: String,
    pub items: Vec<String>,
    pub sel: Option<usize>,
    pub checked: bool,
    pub enabled: bool,
    pub visible: bool,
    pub progress: f32,
    pub color: Option<Color32>,
    pub runs: Vec<(String, Color32)>,
    pub wrap: bool,
    pub hint: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Click(String),
    /// Ô nhập đổi chữ, checkbox/radio/combobox đổi giá trị, đổi tab.
    Change(String),
    Enter(String),
    Context(String, Pos2),
    DoubleClick(String),
}

pub struct Form {
    pub root: Ctl,
    pub skin: Skin,
    /// Tiền tố thư mục icon, ví dụ "hercules".
    pub icons: String,
    pub st: HashMap<String, St>,
    pub rects: HashMap<String, Rect>,
    /// memo đang giữ bàn phím (để gửi phím như terminal).
    pub focus_memo: Option<String>,
    page_colors: HashMap<String, Color32>,
    /// false khi có hộp thoại đang mở: vẫn vẽ bình thường nhưng không nhận thao tác.
    live: bool,
    pub memo_font: egui::FontId,
    /// Font chữ của mọi control.
    pub font: egui::FontId,
    /// Màu nền form.
    pub bg: Color32,
    open_combo: Option<String>,
    prefix: String,
}

fn collect(c: &Ctl, st: &mut HashMap<String, St>) {
    st.insert(
        c.id.clone(),
        St {
            text: c.text.clone(),
            items: if c.kind == "pages" { c.children.iter().map(|p| p.text.clone()).collect() } else { c.items.clone() },
            sel: match c.sel {
                Some(i) if i >= 0 => Some(i as usize),
                _ if c.kind == "pages" => Some(0),
                _ => None,
            },
            checked: c.checked,
            enabled: c.enabled.unwrap_or(true),
            visible: c.visible.unwrap_or(true),
            hint: c.hint.clone(),
            ..Default::default()
        },
    );
    c.children.iter().for_each(|k| collect(k, st));
}

fn find<'a>(c: &'a mut Ctl, id: &str) -> Option<&'a mut Ctl> {
    if c.id == id {
        return Some(c);
    }
    c.children.iter_mut().find_map(|k| find(k, id))
}

fn remove(c: &mut Ctl, id: &str) {
    c.children.retain(|k| k.id != id);
    c.children.iter_mut().for_each(|k| remove(k, id));
}

impl Form {
    pub fn new(json: &str, skin: Skin, icons: &str) -> Self {
        Self::from_ctl(serde_json::from_str(json).expect("layout JSON hỏng"), skin, icons)
    }
    pub fn from_ctl(root: Ctl, skin: Skin, icons: &str) -> Self {
        let mut st = HashMap::new();
        collect(&root, &mut st);
        Form { prefix: format!("{icons}/{}", root.id), root, skin, icons: icons.into(), st, rects: HashMap::new(), focus_memo: None, live: true, page_colors: HashMap::new(), memo_font: skin::mono(13.0), font: skin::ui_font(), bg: skin::FACE, open_combo: None }
    }

    pub fn size(&self) -> egui::Vec2 {
        vec2(self.root.w, self.root.h)
    }
    pub fn title(&self) -> &str {
        &self.root.text
    }
    /// Sửa layout tĩnh (neo cạnh, dời chỗ...).
    pub fn ctl(&mut self, id: &str) -> &mut Ctl {
        find(&mut self.root, id).unwrap_or_else(|| panic!("không có control {id}"))
    }
    pub fn remove(&mut self, id: &str) {
        remove(&mut self.root, id);
    }
    pub fn anchor(&mut self, id: &str, sides: &str) {
        self.ctl(id).anchors = sides.split(' ').map(Into::into).collect();
    }
    pub fn s(&mut self, id: &str) -> &mut St {
        self.st.get_mut(id).unwrap_or_else(|| panic!("không có control {id}"))
    }
    pub fn text(&self, id: &str) -> &str {
        self.st.get(id).map(|s| s.text.as_str()).unwrap_or("")
    }
    pub fn set(&mut self, id: &str, t: impl Into<String>) {
        self.s(id).text = t.into();
    }
    pub fn checked(&self, id: &str) -> bool {
        self.st.get(id).is_some_and(|s| s.checked)
    }
    pub fn check(&mut self, id: &str, on: bool) {
        self.s(id).checked = on;
    }
    pub fn sel(&self, id: &str) -> usize {
        self.st.get(id).and_then(|s| s.sel).unwrap_or(0)
    }
    pub fn sel_text(&self, id: &str) -> String {
        self.st.get(id).and_then(|s| s.sel.and_then(|i| s.items.get(i)).cloned()).unwrap_or_default()
    }
    pub fn select(&mut self, id: &str, i: usize) {
        let s = self.s(id);
        s.sel = Some(i);
        if let Some(t) = s.items.get(i) {
            s.text = t.clone();
        }
    }
    pub fn items(&mut self, id: &str, items: Vec<String>, sel: usize) {
        self.s(id).items = items;
        self.select(id, sel);
    }
    pub fn enable(&mut self, id: &str, on: bool) {
        self.s(id).enabled = on;
    }
    pub fn show_ctl(&mut self, id: &str, on: bool) {
        self.s(id).visible = on;
    }
    pub fn rect(&self, id: &str) -> Rect {
        self.rects.get(id).copied().unwrap_or(Rect::NOTHING)
    }

    /// Thêm chữ có màu vào vùng log; tự cắt bớt phần cũ khi quá dài.
    pub fn log(&mut self, id: &str, t: &str, col: Color32) {
        const MAX: usize = 200_000;
        let s = self.s(id);
        match s.runs.last_mut() {
            Some((prev, c)) if *c == col => prev.push_str(t),
            _ => s.runs.push((t.into(), col)),
        }
        let mut total: usize = s.runs.iter().map(|r| r.0.len()).sum();
        while total > MAX {
            let first = &mut s.runs[0].0;
            let mut cut = (total - MAX + MAX / 10).min(first.len());
            while !first.is_char_boundary(cut) {
                cut += 1;
            }
            total -= cut;
            first.drain(..cut);
            if first.is_empty() {
                s.runs.remove(0);
            }
        }
    }
    /// Xóa lùi một ký tự trong vùng log (ký tự BS).
    pub fn log_back(&mut self, id: &str) {
        let runs = &mut self.s(id).runs;
        if let Some(r) = runs.last_mut() {
            r.0.pop();
            if r.0.is_empty() {
                runs.pop();
            }
        }
    }
    pub fn clear_log(&mut self, id: &str) {
        self.s(id).runs.clear();
    }
    pub fn log_text(&self, id: &str) -> String {
        self.st.get(id).map(|s| s.runs.iter().map(|r| r.0.as_str()).collect()).unwrap_or_default()
    }

    /// Vẽ cả form vào rect, trả về các sự kiện trong khung hình này.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, live: bool) -> Vec<Ev> {
        let mut ev = vec![];
        self.focus_memo = None;
        self.live = live;
        let root = std::mem::take(&mut self.root);
        ui.painter().rect_filled(rect, 0.0, self.bg);
        let (dw, dh) = (rect.width() - root.w, rect.height() - root.h);
        self.children(ui, &root, rect.min, dw, dh, true, self.bg, &mut ev);
        // Enter bấm nút mặc định của hộp thoại, trừ khi vừa bấm nút khác
        if live && self.open_combo.is_none() && ui.input(|i| i.key_pressed(Key::Enter)) && !ev.iter().any(|e| matches!(e, Ev::Click(_))) {
            if let Some(id) = self.default_button(&root, true) {
                ev.push(Ev::Click(id));
            }
        }
        self.root = root;
        self.combo_popup(ui, &mut ev);
        ev
    }

    /// Nút có viền đậm đang hiện và bấm được.
    fn default_button(&self, c: &Ctl, on: bool) -> Option<String> {
        let st = self.st.get(&c.id);
        let on = on && st.is_none_or(|s| s.visible && s.enabled);
        if !on {
            return None;
        }
        if c.default && c.kind == "button" {
            return Some(c.id.clone());
        }
        let cur = if c.kind == "pages" { Some(self.sel(&c.id)) } else { None };
        c.children.iter().enumerate().filter(|(i, _)| cur.is_none_or(|k| k == *i)).find_map(|(_, k)| self.default_button(k, on))
    }

    #[allow(clippy::too_many_arguments)]
    fn children(&mut self, ui: &mut Ui, parent: &Ctl, org: Pos2, dw: f32, dh: f32, enabled: bool, bg: Color32, ev: &mut Vec<Ev>) {
        for (i, c) in parent.children.iter().enumerate() {
            let has = |s: &str| c.anchors.iter().any(|a| a == s);
            let (mut x, mut y, mut w, mut h) = (c.x, c.y, c.w, c.h);
            match (has("left") || c.anchors.is_empty(), has("right")) {
                (true, true) => w += dw,
                (false, true) => x += dw,
                _ => {}
            }
            match (has("top") || c.anchors.is_empty(), has("bottom")) {
                (true, true) => h += dh,
                (false, true) => y += dh,
                _ => {}
            }
            let r = Rect::from_min_size(org + vec2(x, y), vec2(w, h));
            let Some(st) = self.st.get(&c.id) else { continue };
            if !st.visible {
                continue;
            }
            let on = enabled && st.enabled;
            self.rects.insert(c.id.clone(), r);
            self.one(ui, c, parent, i, r, on, bg, ev);
            let (kw, kh) = (r.width() - c.w, r.height() - c.h);
            match c.kind.as_str() {
                "pages" => {
                    let cur = self.sel(&c.id);
                    if let Some(pg) = c.children.get(cur) {
                        let o = r.min + vec2(pg.x, pg.y);
                        let pbg = self.page_colors.get(&c.id).copied().unwrap_or(bg);
                        self.children(ui, pg, o, kw, kh, on, pbg, ev);
                    }
                }
                _ if !c.children.is_empty() => self.children(ui, c, r.min, kw, kh, on, bg, ev),
                _ => {}
            }
        }
    }

    pub fn wid(&self, id: &str) -> Id {
        Id::unique((&self.prefix, id))
    }

    #[allow(clippy::too_many_arguments)]
    fn one(&mut self, ui: &mut Ui, c: &Ctl, parent: &Ctl, idx: usize, r: Rect, on: bool, bg: Color32, ev: &mut Vec<Ev>) {
        let sk = self.skin;
        let font = self.font.clone();
        let id = self.wid(&c.id);
        let st = self.st[&c.id].clone();
        let col = st.color.unwrap_or(if on { skin::TEXT } else { skin::GRAY });
        let p = ui.painter().clone();
        let live = self.live;
        let sense = if on && live { Sense::click() } else { Sense::hover() };
        let look = |q: &egui::Response| Look { hover: on && live && q.hovered(), down: on && live && q.is_pointer_button_down_on(), disabled: !on, focus: q.has_focus(), default: c.default };
        let tip = |q: egui::Response| if st.hint.is_empty() { q } else { q.on_hover_text(st.hint.clone()) };
        match c.kind.as_str() {
            "label" => {
                let t = skin::plain(&st.text);
                let (pos, al) = match c.align.as_str() {
                    "center" => (pos2(r.center().x, r.top()), Align2::CENTER_TOP),
                    "right" => (pos2(r.right(), r.top()), Align2::RIGHT_TOP),
                    _ => (r.min, Align2::LEFT_TOP),
                };
                skin::text(&p, pos, al, &t, font, col);
            }
            "link" => {
                let q = ui.interact(r, id, sense);
                let t = st.text.replace("<a>", "").replace("</a>", "");
                let g = skin::text(&p, r.min, Align2::LEFT_TOP, t.trim(), font, Color32::from_rgb(0, 102, 204));
                p.hline(g.x_range(), g.bottom() - 1.0, egui::Stroke::new(1.0, Color32::from_rgb(0, 102, 204)));
                if q.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    ev.push(Ev::Click(c.id.clone()));
                }
            }
            "button" => {
                let q = tip(ui.interact(r, id, sense));
                let k = look(&q);
                sk.button(&p, r, k);
                let sh = if k.down && sk == Skin::Classic { vec2(1.0, 1.0) } else { vec2(0.0, 0.0) };
                let g = p.layout_no_wrap(skin::plain(&st.text), font, col);
                let ic = c.glyph.as_ref().and_then(|n| {
                    let base = format!("{}/{n}", self.icons);
                    let off = (!on).then(|| crate::assets::icon(ui.ctx(), &format!("{base}_off"))).flatten();
                    off.or_else(|| crate::assets::icon(ui.ctx(), &base))
                });
                let iw = ic.as_ref().map(|t| t.resolution_vec2()).unwrap_or_default();
                let gap = if ic.is_some() && !st.text.is_empty() { 4.0 } else { 0.0 };
                let mut x = (r.center().x - (iw.x + gap + g.size().x) / 2.0).round();
                if let Some(t) = ic {
                    let ir = Rect::from_min_size(pos2(x, (r.center().y - iw.y / 2.0).round()) + sh, iw);
                    let tint = if on { Color32::WHITE } else { Color32::from_white_alpha(100) };
                    p.image(t.id(), ir, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint);
                    x += iw.x + gap;
                }
                let at = pos2(x, (r.center().y - g.size().y / 2.0).round()) + sh;
                if !on && sk == Skin::Classic {
                    p.galley_with_override_text_color(at + vec2(1.0, 1.0), g.clone(), Color32::WHITE);
                }
                p.galley(at, g, col);
                if q.clicked() {
                    q.request_focus();
                    ev.push(Ev::Click(c.id.clone()));
                }
            }
            "check" | "radio" => {
                let q = tip(ui.interact(r, id, sense));
                let b = Rect::from_min_size(pos2(r.left(), (r.center().y - 6.5).floor()), vec2(13.0, 13.0));
                if c.kind == "check" {
                    sk.check(&p, b, st.checked, look(&q));
                } else {
                    sk.radio(&p, b, st.checked, look(&q));
                }
                skin::text(&p, pos2(b.right() + 4.0, r.center().y), Align2::LEFT_CENTER, &skin::plain(&st.text), font, col);
                if q.clicked() {
                    if c.kind == "check" {
                        self.s(&c.id).checked = !st.checked;
                    } else {
                        for k in radio_group(parent, idx) {
                            self.s(&parent.children[k].id.clone()).checked = k == idx;
                        }
                    }
                    ev.push(Ev::Change(c.id.clone()));
                }
            }
            "group" => sk.group(&p, r, &skin::plain(st.text.trim()), font, bg),
            "edit" => {
                let fill = if sk == Skin::Classic || on && !c.readonly { Color32::WHITE } else { skin::FACE };
                let hov = on && live && ui.rect_contains_pointer(r);
                let foc = ui.memory(|m| m.has_focus(id));
                let inner = sk.field(&p, r, Look { hover: hov, disabled: !on, focus: foc, ..Default::default() }, fill);
                let mut t = st.text.clone();
                let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
                child.set_clip_rect(inner.intersect(ui.clip_rect()));
                let te = TextEdit::singleline(&mut t)
                    .id(id)
                    .font(font)
                    .text_color(col)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin { left: 3, right: 3, top: ((inner.height() - 11.0) / 2.0).max(0.0) as i8, bottom: 0 })
                    .desired_width(inner.width() - 6.0)
                    .char_limit(c.maxlen.unwrap_or(usize::MAX))
                    .align(if c.align == "center" { Align2::CENTER_TOP } else { Align2::LEFT_TOP })
                    .interactive(on && live);
                let q = child.put(inner.translate(vec2(0.0, 2.0)), te);
                let q = tip(q);
                if t != st.text && !c.readonly {
                    self.s(&c.id).text = t;
                    ev.push(Ev::Change(c.id.clone()));
                }
                if q.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    ev.push(Ev::Enter(c.id.clone()));
                }
            }
            "combo" => {
                let r = Rect::from_min_size(r.min, vec2(r.width(), 21.0));
                self.rects.insert(c.id.clone(), r);
                let q = tip(ui.interact(r, id, sense));
                let editable = c.editable;
                sk.combo(&p, r, look(&q), editable || sk == Skin::Classic);
                if editable && on && live {
                    let inner = Rect::from_min_max(r.min + vec2(2.0, 2.0), pos2(r.right() - 20.0, r.bottom() - 2.0));
                    let mut t = st.text.clone();
                    let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
                    let te = TextEdit::singleline(&mut t).id(id.with("e")).font(font).frame(egui::Frame::NONE).margin(egui::Margin::symmetric(3, 3)).desired_width(inner.width() - 6.0);
                    let e = child.put(inner.translate(vec2(0.0, 2.0)), te);
                    if t != st.text {
                        self.s(&c.id).text = t;
                        ev.push(Ev::Change(c.id.clone()));
                    }
                    if e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        ev.push(Ev::Enter(c.id.clone()));
                    }
                } else {
                    let clip = p.with_clip_rect(Rect::from_min_max(r.min, pos2(r.right() - 18.0, r.bottom())));
                    skin::text(&clip, pos2(r.left() + 5.0, r.center().y), Align2::LEFT_CENTER, &st.text, font, col);
                }
                if q.clicked() {
                    self.open_combo = if self.open_combo.as_deref() == Some(&c.id) { None } else { Some(c.id.clone()) };
                }
            }
            "memo" | "list" => {
                let inner = sk.field(&p, r, Look::default(), if c.readonly { skin::FACE } else { Color32::WHITE });
                if c.kind == "list" {
                    self.list(ui, c, inner, on && live, ev);
                } else {
                    self.memo(ui, c, inner, ev);
                }
            }
            "grid" | "custom" => {
                sk.field(&p, r, Look::default(), Color32::from_rgb(160, 160, 160));
            }
            "panel" if !c.flat => sk.panel(&p, r, c.sunken),
            "bevel" => {
                p.hline(r.x_range(), r.top() + 0.5, egui::Stroke::new(1.0, Color32::from_rgb(160, 160, 160)));
                p.hline(r.x_range(), r.top() + 1.5, egui::Stroke::new(1.0, Color32::WHITE));
            }
            "progress" => sk.progress(&p, r, st.progress),
            "image" => {
                if let Some(t) = c.glyph.as_ref().and_then(|n| crate::assets::icon(ui.ctx(), &format!("{}/{n}", self.icons))) {
                    p.image(t.id(), Rect::from_min_size(r.min, t.resolution_vec2()), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                } else if (r.width() - r.height()).abs() < 4.0 && r.width() < 24.0 {
                    // chưa có icon gốc: vẽ đèn LED thay thế
                    let lit = c.visible.is_some();
                    let fill = if lit { Color32::from_rgb(0, 255, 0) } else { Color32::from_rgb(0, 80, 0) };
                    p.circle(r.center(), r.width() / 2.0 - 1.0, fill, egui::Stroke::new(1.5, Color32::BLACK));
                }
                if !st.hint.is_empty() {
                    ui.interact(r, id, Sense::hover()).on_hover_text(st.hint.clone());
                }
            }
            "pages" | "tabs" => self.tabs(ui, c, r, on && live, &st, ev),
            _ => {}
        }
    }

    fn tabs(&mut self, ui: &mut Ui, c: &Ctl, r: Rect, on: bool, st: &St, ev: &mut Vec<Ev>) {
        let sk = self.skin;
        let p = ui.painter().clone();
        let mut x = r.left() + 2.0;
        let body = Rect::from_min_max(pos2(r.left(), r.top() + 20.0), r.max);
        if c.kind == "pages" {
            match sk {
                Skin::Classic => {
                    p.rect_filled(body, 0.0, skin::FACE);
                    p.hline(body.x_range(), body.top() + 0.5, egui::Stroke::new(1.0, Color32::WHITE));
                    p.vline(body.left() + 0.5, body.y_range(), egui::Stroke::new(1.0, Color32::WHITE));
                    p.hline(body.x_range(), body.bottom() - 0.5, egui::Stroke::new(1.0, Color32::from_rgb(105, 105, 105)));
                    p.vline(body.right() - 0.5, body.y_range(), egui::Stroke::new(1.0, Color32::from_rgb(105, 105, 105)));
                }
                Skin::Win10 => {
                    p.rect_filled(body, 0.0, Color32::WHITE);
                    skin::border(&p, body, Color32::from_rgb(220, 220, 220));
                }
            }
        }
        for (i, t) in st.items.iter().enumerate() {
            let g = p.layout_no_wrap(skin::plain(t), self.font.clone(), skin::TEXT);
            let cur = st.sel == Some(i);
            let mut b = Rect::from_min_size(pos2(x, r.top() + 2.0), vec2(if sk == Skin::Classic { (g.size().x + 12.0).max(50.0) } else { g.size().x + 14.0 }, 19.0)).round();
            x = b.right();
            let q = ui.interact(b, self.wid(&c.id).with(i), Sense::click());
            if cur {
                b = Rect::from_min_max(b.min - vec2(2.0, 2.0), b.max + vec2(2.0, 1.0));
            }
            sk.tab(&p, b, cur, q.hovered());
            p.galley(pos2((b.center().x - g.size().x / 2.0).round(), (b.center().y - g.size().y / 2.0).round()), g, skin::TEXT);
            if on && !cur && pressed(ui, &q) {
                self.s(&c.id).sel = Some(i);
                ev.push(Ev::Change(c.id.clone()));
            }
        }
    }

    fn list(&mut self, ui: &mut Ui, c: &Ctl, inner: Rect, on: bool, ev: &mut Vec<Ev>) {
        let st = self.st[&c.id].clone();
        let id = self.wid(&c.id);
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt(id));
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical().auto_shrink(false).show(&mut child, |ui| {
            for (i, t) in st.items.iter().enumerate() {
                let (r, q) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::click());
                let cur = st.sel == Some(i);
                if cur {
                    ui.painter().rect_filled(r, 0.0, skin::SELECT);
                }
                skin::text(ui.painter(), pos2(r.left() + 3.0, r.center().y), Align2::LEFT_CENTER, t, self.font.clone(), if cur { Color32::WHITE } else { skin::TEXT });
                if on && q.clicked() {
                    self.s(&c.id).sel = Some(i);
                    ev.push(Ev::Change(c.id.clone()));
                }
                if on && q.double_clicked() {
                    ev.push(Ev::DoubleClick(c.id.clone()));
                }
            }
        });
    }

    fn memo(&mut self, ui: &mut Ui, c: &Ctl, inner: Rect, ev: &mut Vec<Ev>) {
        let id = self.wid(&c.id);
        let st = &self.st[&c.id];
        let wrap = st.wrap;
        let font = if c.font > 0.0 { egui::FontId::proportional(c.font) } else { self.memo_font.clone() };
        let mut job = egui::text::LayoutJob::default();
        for (t, col) in &st.runs {
            job.append(t, 0.0, egui::TextFormat { font_id: font.clone(), color: *col, ..Default::default() });
        }
        job.wrap.max_width = if wrap { inner.width() - 20.0 } else { f32::INFINITY };
        let bg = ui.interact(inner, id, Sense::click());
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt(id));
        child.set_clip_rect(inner.intersect(ui.clip_rect()));
        let sa = if wrap { egui::ScrollArea::vertical() } else { egui::ScrollArea::both() };
        let mut lab = None;
        sa.auto_shrink(false).stick_to_bottom(true).show(&mut child, |ui| {
            ui.add_space(2.0);
            let l = egui::Label::new(job).selectable(true);
            lab = Some(ui.add(if wrap { l.wrap() } else { l.extend() }));
        });
        let ctx_click = bg.secondary_clicked() || lab.as_ref().is_some_and(|l| l.secondary_clicked());
        if ctx_click {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()) {
                ev.push(Ev::Context(c.id.clone(), p));
            }
        }
        if bg.clicked() || lab.is_some_and(|l| l.clicked()) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        if ui.memory(|m| m.has_focus(id)) {
            self.focus_memo = Some(c.id.clone());
            ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false }));
        }
    }

    fn combo_popup(&mut self, ui: &mut Ui, ev: &mut Vec<Ev>) {
        let Some(id) = self.open_combo.clone() else { return };
        let r = self.rect(&id);
        let st = self.st[&id].clone();
        let fresh = ui.input(|i| i.pointer.any_released());
        let rows = st.items.len().max(1) as f32;
        let h = (rows * 15.0 + 2.0).min(200.0);
        let screen = ui.ctx().content_rect();
        let y = if r.bottom() + h > screen.bottom() && r.top() - h > screen.top() { r.top() - h } else { r.bottom() };
        let full = Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), h));
        let mut pick = None;
        egui::Area::new(self.wid("combo-popup")).order(egui::Order::Tooltip).fixed_pos(full.min).constrain(false).show(ui.ctx(), |ui| {
            ui.set_clip_rect(full);
            ui.painter().rect_filled(full, 0.0, Color32::WHITE);
            let mut child = ui.new_child(UiBuilder::new().max_rect(full.shrink(1.0)));
            egui::ScrollArea::vertical().auto_shrink(false).show(&mut child, |ui| {
                for (i, t) in st.items.iter().enumerate() {
                    let (rr, q) = ui.allocate_exact_size(vec2(ui.available_width(), 15.0), Sense::click());
                    let hot = q.hovered() || (st.sel == Some(i) && !ui.rect_contains_pointer(full));
                    if hot {
                        ui.painter().rect_filled(rr, 0.0, skin::SELECT);
                    }
                    skin::text(ui.painter(), pos2(rr.left() + 3.0, rr.center().y), Align2::LEFT_CENTER, t, self.font.clone(), if hot { Color32::WHITE } else { skin::TEXT });
                    if q.clicked() {
                        pick = Some(i);
                    }
                }
            });
            skin::border(ui.painter(), full, skin::SELECT);
            ui.allocate_rect(full, Sense::hover());
        });
        if let Some(i) = pick {
            self.select(&id, i);
            self.open_combo = None;
            ev.push(Ev::Change(id));
        } else if !fresh && ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !full.contains(q) && !r.contains(q))) || ui.input(|i| i.key_pressed(Key::Escape)) {
            self.open_combo = None;
        }
    }
}

/// Vừa nhấn chuột trái lên control (kể cả khi nhấn và nhả trong cùng một khung hình).
pub(crate) fn pressed(ui: &Ui, q: &egui::Response) -> bool {
    q.clicked() || (q.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()))
}

/// Các radio cùng nhóm: từ mốc WS_GROUP gần nhất phía trước tới mốc kế tiếp.
fn radio_group(parent: &Ctl, idx: usize) -> Vec<usize> {
    let k = &parent.children;
    let start = (0..=idx).rev().find(|&i| k[i].group).unwrap_or(0);
    let end = (idx + 1..k.len()).find(|&i| k[i].group).unwrap_or(k.len());
    (start..end).filter(|&i| k[i].kind == "radio").collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radio_groups_follow_ws_group() {
        let mk = |g| Ctl { kind: "radio".into(), group: g, ..Default::default() };
        let p = Ctl { children: vec![mk(true), mk(false), mk(true), mk(false)], ..Default::default() };
        assert_eq!(radio_group(&p, 1), vec![0, 1]);
        assert_eq!(radio_group(&p, 2), vec![2, 3]);
    }

    #[test]
    fn log_merges_runs_and_trims() {
        let mut f = Form::new(r#"{"id":"f","kind":"form","children":[{"id":"m","kind":"memo"}]}"#, Skin::Win10, "t");
        f.log("m", "a", Color32::BLACK);
        f.log("m", "b", Color32::BLACK);
        assert_eq!(f.log_text("m"), "ab");
        f.log("m", &"x".repeat(300_000), Color32::BLACK);
        assert!(f.log_text("m").len() <= 200_000);
    }
}
