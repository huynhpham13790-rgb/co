//! Thanh menu và menu chuột phải kiểu Windows.
use crate::skin::{self, Skin};
use egui::{pos2, vec2, Align2, Color32, Id, Key, Order, Pos2, Rect, Sense, Stroke, Ui};

#[derive(Clone, Default, Debug)]
pub struct MenuItem {
    pub id: String,
    pub label: String,
    pub shortcut: String,
    pub icon: Option<String>,
    pub checked: bool,
    pub enabled: bool,
    pub sub: Vec<MenuItem>,
}

impl MenuItem {
    pub fn new(id: &str, label: &str) -> Self {
        let (l, s) = label.split_once('\t').unwrap_or((label, ""));
        MenuItem { id: id.into(), label: skin::plain(l), shortcut: s.trim().into(), enabled: true, ..Default::default() }
    }
    pub fn sep() -> Self {
        MenuItem::default()
    }
    pub fn sub(label: &str, sub: Vec<MenuItem>) -> Self {
        MenuItem { sub, ..MenuItem::new(label, label) }
    }
    pub fn on(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    pub fn check(mut self, c: bool) -> Self {
        self.checked = c;
        self
    }
    pub fn icon(mut self, i: &str) -> Self {
        self.icon = Some(i.into());
        self
    }
    fn is_sep(&self) -> bool {
        self.label.is_empty()
    }
}

#[derive(Default, Clone)]
pub struct MenuState {
    open: Option<(usize, Pos2)>,
    sub: Option<usize>,
    fresh: bool,
}

impl MenuState {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
    pub fn close(&mut self) {
        *self = Self::default();
    }
    /// Mở như menu chuột phải tại pos.
    pub fn popup_at(&mut self, pos: Pos2) {
        *self = MenuState { open: Some((0, pos)), sub: None, fresh: true };
    }

    /// Vẽ thanh menu; trả về id mục được chọn.
    pub fn bar(&mut self, ui: &mut Ui, rect: Rect, tops: &[(&str, Vec<MenuItem>)], enabled: bool) -> Option<String> {
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, Color32::WHITE);
        let mut x = rect.left();
        for (i, (label, _)) in tops.iter().enumerate() {
            let label = skin::plain(label);
            let g = p.layout_no_wrap(label, skin::ide_font(), if enabled { skin::TEXT } else { skin::GRAY });
            let r = Rect::from_min_size(pos2(x, rect.top()), vec2(g.size().x + 14.0, rect.height()));
            let resp = ui.interact(r, Id::unique(("menubar", i)), Sense::click());
            let is_open = self.open.map(|o| o.0) == Some(i);
            if enabled && (is_open || resp.hovered()) {
                p.rect_filled(r, 0.0, if is_open { Color32::from_rgb(204, 232, 255) } else { Color32::from_rgb(229, 243, 255) });
                p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_rgb(153, 209, 255)), egui::StrokeKind::Inside);
            }
            p.galley(pos2(x + 7.0, (rect.center().y - g.size().y / 2.0).round()), g, skin::TEXT);
            if enabled {
                let at = pos2(r.left(), r.bottom());
                if ui.input(|i| i.pointer.primary_pressed()) && resp.contains_pointer() {
                    let was = is_open;
                    self.close();
                    if !was {
                        *self = MenuState { open: Some((i, at)), sub: None, fresh: true };
                    }
                } else if self.open.is_some() && !is_open && ui.input(|s| s.pointer.hover_pos()).is_some_and(|q| r.contains(q)) {
                    *self = MenuState { open: Some((i, at)), sub: None, fresh: false };
                }
            }
            x = r.right();
        }
        let (i, _) = self.open?;
        self.popup(ui.ctx(), &tops[i].1, Skin::Win10)
    }

    /// Vẽ menu đang mở; trả về id mục được chọn.
    pub fn popup(&mut self, ctx: &egui::Context, items: &[MenuItem], sk: Skin) -> Option<String> {
        let (_, pos) = self.open?;
        let screen = ctx.content_rect();
        let mut rects = vec![];
        let mut hit = self.column(ctx, 0, pos, screen, items, sk, &mut rects);
        if let Some(si) = self.sub {
            if let Some((it, r)) = items.get(si).zip(rects.get(si + 1).copied()) {
                let h = self.column(ctx, 1, pos2(r.right() - 3.0, r.top() - 3.0), Rect::from_min_max(pos2(r.left(), screen.top()), screen.max), &it.sub, sk, &mut rects);
                hit = hit.or(h);
            }
        }
        let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|q| !rects.iter().any(|r| r.contains(q))));
        if (outside && !self.fresh) || ctx.input(|i| i.key_pressed(Key::Escape)) || hit.is_some() {
            self.close();
        }
        self.fresh = false;
        hit
    }

    #[allow(clippy::too_many_arguments)]
    fn column(&mut self, ctx: &egui::Context, depth: usize, pos: Pos2, screen: Rect, items: &[MenuItem], sk: Skin, rects: &mut Vec<Rect>) -> Option<String> {
        let row = if sk == Skin::Win10 { 22.0 } else { 18.0 };
        let font = if sk == Skin::Win10 { skin::ide_font() } else { skin::ui_font() };
        let m = |s: &str| ctx.fonts_mut(|f| f.layout_no_wrap(s.to_owned(), font.clone(), skin::TEXT).size().x);
        let lw = items.iter().map(|i| m(&i.label)).fold(0.0, f32::max);
        let sw = items.iter().map(|i| m(&i.shortcut)).fold(0.0, f32::max);
        let w = (30.0 + lw + if sw > 0.0 { sw + 24.0 } else { 0.0 } + 22.0).round();
        let h: f32 = items.iter().map(|i| if i.is_sep() { 7.0 } else { row }).sum::<f32>() + 6.0;
        // menu con không đủ chỗ bên phải thì lật sang trái như Windows
        let x = if depth > 0 && pos.x + w > screen.right() { (screen.left() + 3.0 - w).max(0.0) } else { pos.x.min(screen.right() - w).max(screen.left()) };
        let at = pos2(x, pos.y.min(screen.bottom() - h).max(screen.top()));
        let full = Rect::from_min_size(at, vec2(w, h));
        let mut hit = None;
        let mut own = vec![full];
        egui::Area::new(Id::unique(("winmenu", depth))).order(Order::Tooltip).fixed_pos(at).constrain(false).show(ctx, |ui| {
            ui.allocate_rect(full, Sense::click());
            let p = ui.painter();
            p.rect_filled(full.translate(vec2(3.0, 3.0)), 0.0, Color32::from_black_alpha(30));
            p.rect_filled(full, 0.0, Color32::from_rgb(242, 242, 242));
            skin::border(p, full, Color32::from_rgb(204, 204, 204));
            let mut y = at.y + 3.0;
            for (i, it) in items.iter().enumerate() {
                let rh = if it.is_sep() { 7.0 } else { row };
                let r = Rect::from_min_size(pos2(at.x + 3.0, y), vec2(w - 6.0, rh));
                own.push(r);
                y += rh;
                if it.is_sep() {
                    ui.painter().hline((r.left() + 26.0)..=r.right(), r.center().y.floor() + 0.5, Stroke::new(1.0, Color32::from_rgb(215, 215, 215)));
                    continue;
                }
                let resp = ui.interact(r, Id::unique(("winmenu", depth, i)), Sense::click());
                if resp.hovered() && depth == 0 {
                    self.sub = (!it.sub.is_empty() && it.enabled).then_some(i);
                }
                let hot = resp.hovered() || (depth == 0 && self.sub == Some(i));
                if hot && it.enabled {
                    ui.painter().rect_filled(r, 0.0, Color32::from_rgb(145, 201, 247));
                }
                let col = if it.enabled { skin::TEXT } else { Color32::from_rgb(109, 109, 109) };
                let cy = r.center().y;
                if it.checked {
                    let o = pos2(r.left() + 7.0, cy - 6.0);
                    ui.painter().add(egui::Shape::line(vec![o + vec2(1.0, 6.0), o + vec2(4.0, 9.0), o + vec2(10.0, 2.5)], Stroke::new(1.5, col)));
                } else if let Some(t) = it.icon.as_ref().and_then(|n| crate::assets::icon(ctx, n)) {
                    let tint = if it.enabled { Color32::WHITE } else { Color32::from_white_alpha(90) };
                    let ir = Rect::from_center_size(pos2(r.left() + 13.0, cy), vec2(16.0, 16.0));
                    ui.painter().image(t.id(), ir, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint);
                }
                skin::text(ui.painter(), pos2(r.left() + 28.0, cy), Align2::LEFT_CENTER, &it.label, font.clone(), col);
                if !it.shortcut.is_empty() {
                    skin::text(ui.painter(), pos2(r.left() + 28.0 + lw + 24.0, cy), Align2::LEFT_CENTER, &it.shortcut, font.clone(), col);
                }
                if !it.sub.is_empty() {
                    let o = pos2(r.right() - 9.0, cy);
                    ui.painter().add(egui::Shape::line(vec![o + vec2(-2.0, -3.5), o + vec2(1.5, 0.0), o + vec2(-2.0, 3.5)], Stroke::new(1.1, col)));
                }
                if resp.clicked() && it.enabled && it.sub.is_empty() {
                    hit = Some(it.id.clone());
                }
            }
        });
        rects.extend(own);
        hit
    }
}
