//! Hai bộ vẽ: Win10 (chương trình có manifest) và Classic (Hercules không có manifest nên trên Win10 vẫn là nút 3D cũ).
use egui::{pos2, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Skin {
    Win10,
    Classic,
}

pub const FACE: Color32 = Color32::from_rgb(240, 240, 240);
pub const TEXT: Color32 = Color32::BLACK;
pub const GRAY: Color32 = Color32::from_rgb(131, 131, 131);
pub const SELECT: Color32 = Color32::from_rgb(0, 120, 215);
pub const BLUE: Color32 = Color32::from_rgb(0, 0, 192);

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Chữ 8pt (MS Sans Serif / MS Shell Dlg) = 11 px.
pub fn ui_font() -> FontId {
    FontId::new(11.0, FontFamily::Proportional)
}
/// Chữ 9pt (Segoe UI của Eclipse) = 12 px.
pub fn ide_font() -> FontId {
    FontId::new(12.0, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("italic".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}
pub fn mono_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("monobold".into()))
}

pub fn install(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let mut add = |name: &str, data: &'static [u8], fam: FontFamily| {
        f.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
        let list = f.families.entry(fam).or_default();
        list.insert(0, name.into());
    };
    add("sans", include_bytes!("../fonts/LiberationSans-Regular.ttf"), FontFamily::Proportional);
    add("mono", include_bytes!("../fonts/LiberationMono-Regular.ttf"), FontFamily::Monospace);
    add("bold", include_bytes!("../fonts/LiberationSans-Bold.ttf"), FontFamily::Name("bold".into()));
    add("italic", include_bytes!("../fonts/LiberationSans-Italic.ttf"), FontFamily::Name("italic".into()));
    add("monobold", include_bytes!("../fonts/LiberationMono-Bold.ttf"), FontFamily::Name("monobold".into()));
    ctx.set_fonts(f);
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|s| {
        s.visuals = egui::Visuals::light();
        s.visuals.panel_fill = FACE;
        s.visuals.window_fill = FACE;
        s.visuals.override_text_color = None;
        s.visuals.selection.bg_fill = SELECT;
        s.visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        s.visuals.extreme_bg_color = Color32::WHITE;
        s.visuals.widgets.noninteractive.fg_stroke.color = TEXT;
        for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active] {
            w.corner_radius = 0.0.into();
            w.expansion = 0.0;
            w.fg_stroke.color = TEXT;
        }
        // thanh cuộn kiểu Win10: nền F0F0F0, tay kéo CDCDCD, luôn hiện
        s.visuals.widgets.inactive.bg_fill = c(205, 205, 205);
        s.visuals.widgets.hovered.bg_fill = c(166, 166, 166);
        s.visuals.widgets.active.bg_fill = c(96, 96, 96);
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.spacing.scroll.bar_width = 15.0;
        s.spacing.scroll.foreground_color = false;
        s.spacing.item_spacing = egui::vec2(0.0, 0.0);
        s.interaction.tooltip_delay = 0.5;
        s.interaction.selectable_labels = false;
        s.text_styles.insert(egui::TextStyle::Body, ide_font());
        s.text_styles.insert(egui::TextStyle::Button, ide_font());
        s.text_styles.insert(egui::TextStyle::Monospace, mono(13.0));
    });
}

/// Bỏ dấu & đánh phím tắt trong nhãn Windows ("&&" thành "&").
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(ch) = it.next() {
        if ch != '&' {
            out.push(ch);
        } else if it.peek() == Some(&'&') {
            out.push('&');
            it.next();
        }
    }
    out
}

fn hline(p: &Painter, x0: f32, x1: f32, y: f32, col: Color32) {
    p.rect_filled(Rect::from_min_max(pos2(x0, y), pos2(x1, y + 1.0)), 0.0, col);
}
fn vline(p: &Painter, x: f32, y0: f32, y1: f32, col: Color32) {
    p.rect_filled(Rect::from_min_max(pos2(x, y0), pos2(x + 1.0, y1)), 0.0, col);
}
fn edges(p: &Painter, r: Rect, tl: Color32, br: Color32) {
    hline(p, r.left(), r.right(), r.bottom() - 1.0, br);
    vline(p, r.right() - 1.0, r.top(), r.bottom(), br);
    hline(p, r.left(), r.right() - 1.0, r.top(), tl);
    vline(p, r.left(), r.top(), r.bottom() - 1.0, tl);
}
pub fn border(p: &Painter, r: Rect, col: Color32) {
    p.rect_stroke(r, 0.0, Stroke::new(1.0, col), StrokeKind::Inside);
}

pub fn text(p: &Painter, pos: Pos2, al: Align2, s: &str, font: FontId, col: Color32) -> Rect {
    p.text(pos2(pos.x.round(), pos.y.round()), al, s, font, col)
}

#[derive(Clone, Copy, Default)]
pub struct Look {
    pub hover: bool,
    pub down: bool,
    pub disabled: bool,
    pub focus: bool,
    pub default: bool,
}

impl Skin {
    pub fn button(self, p: &Painter, r: Rect, k: Look) {
        match self {
            Skin::Win10 => {
                let (bg, bd) = if k.disabled {
                    (c(204, 204, 204), c(191, 191, 191))
                } else if k.down {
                    (c(204, 228, 247), c(0, 84, 153))
                } else if k.hover {
                    (c(229, 241, 251), SELECT)
                } else if k.focus || k.default {
                    (c(225, 225, 225), SELECT)
                } else {
                    (c(225, 225, 225), c(173, 173, 173))
                };
                let r = r.shrink(1.0);
                p.rect_filled(r, 0.0, bg);
                border(p, r, bd);
                if (k.focus || k.default) && !k.disabled && !k.hover {
                    border(p, r.shrink(1.0), bd);
                }
            }
            Skin::Classic => {
                p.rect_filled(r, 0.0, FACE);
                if k.down {
                    edges(p, r, c(105, 105, 105), Color32::WHITE);
                    edges(p, r.shrink(1.0), c(160, 160, 160), c(227, 227, 227));
                } else {
                    edges(p, r, Color32::WHITE, c(105, 105, 105));
                    edges(p, r.shrink(1.0), c(227, 227, 227), c(160, 160, 160));
                }
            }
        }
    }

    /// Khung ô nhập, danh sách, vùng chữ. Trả về phần ruột.
    pub fn field(self, p: &Painter, r: Rect, k: Look, bg: Color32) -> Rect {
        p.rect_filled(r, 0.0, bg);
        match self {
            Skin::Win10 => {
                let bd = if k.disabled { c(204, 204, 204) } else if k.focus { SELECT } else if k.hover { c(23, 23, 23) } else { c(122, 122, 122) };
                border(p, r, bd);
                r.shrink(1.0)
            }
            Skin::Classic => {
                edges(p, r, c(160, 160, 160), Color32::WHITE);
                edges(p, r.shrink(1.0), c(105, 105, 105), c(227, 227, 227));
                r.shrink(2.0)
            }
        }
    }

    pub fn check(self, p: &Painter, r: Rect, on: bool, k: Look) {
        let inner = match self {
            Skin::Win10 => {
                let bd = if k.disabled { c(204, 204, 204) } else if k.hover { SELECT } else { c(51, 51, 51) };
                p.rect_filled(r, 0.0, Color32::WHITE);
                border(p, r, bd);
                r
            }
            Skin::Classic => {
                self.field(p, r, Look::default(), if k.disabled || k.down { FACE } else { Color32::WHITE });
                r
            }
        };
        if on {
            let col = if k.disabled { GRAY } else { TEXT };
            let o = inner.min;
            let pts = vec![pos2(o.x + 3.0, o.y + 6.5), pos2(o.x + 5.3, o.y + 9.0), pos2(o.x + 10.0, o.y + 3.8)];
            p.add(egui::Shape::line(pts, Stroke::new(if self == Skin::Win10 { 1.4 } else { 2.0 }, col)));
        }
    }

    pub fn radio(self, p: &Painter, r: Rect, on: bool, k: Look) {
        let col = if k.disabled { c(204, 204, 204) } else if k.hover { SELECT } else { c(51, 51, 51) };
        p.circle(r.center(), 6.0, Color32::WHITE, Stroke::new(1.0, col));
        if on {
            p.circle_filled(r.center(), 3.0, if k.disabled { GRAY } else { TEXT });
        }
    }

    pub fn group(self, p: &Painter, r: Rect, title: &str, font: FontId, bg: Color32) {
        let top = r.top() + 6.0;
        let b = Rect::from_min_max(pos2(r.left(), top), r.max);
        match self {
            Skin::Win10 => border(p, b, c(220, 220, 220)),
            Skin::Classic => {
                border(p, Rect::from_min_max(b.min + egui::vec2(1.0, 1.0), b.max), Color32::WHITE);
                border(p, Rect::from_min_max(b.min, b.max - egui::vec2(1.0, 1.0)), c(160, 160, 160));
            }
        }
        if !title.is_empty() {
            let g = p.layout_no_wrap(title.to_owned(), font, TEXT);
            let at = pos2(r.left() + 9.0, r.top());
            p.rect_filled(Rect::from_min_size(at - egui::vec2(2.0, 0.0), g.size() + egui::vec2(4.0, 0.0)), 0.0, bg);
            p.galley(at, g, TEXT);
        }
    }

    /// Mũi tên của combobox.
    pub fn combo(self, p: &Painter, r: Rect, k: Look, editable: bool) {
        match self {
            Skin::Win10 => {
                if editable {
                    self.field(p, r, k, if k.disabled { FACE } else { Color32::WHITE });
                } else {
                    self.button(p, r.expand(1.0), Look { default: false, focus: false, ..k });
                }
                let m = pos2(r.right() - 10.0, r.center().y + 1.5);
                let col = if k.disabled { GRAY } else { c(60, 60, 60) };
                p.add(egui::Shape::line(vec![m + egui::vec2(-4.0, -2.5), m + egui::vec2(0.0, 1.5), m + egui::vec2(4.0, -2.5)], Stroke::new(1.2, col)));
            }
            Skin::Classic => {
                self.field(p, r, k, Color32::WHITE);
                let b = Rect::from_min_max(pos2(r.right() - 18.0, r.top() + 2.0), r.max - egui::vec2(2.0, 2.0));
                self.button(p, b, k);
                let m = b.center();
                let col = if k.disabled { GRAY } else { TEXT };
                p.add(egui::Shape::convex_polygon(vec![m + egui::vec2(-4.0, -2.0), m + egui::vec2(4.0, -2.0), m + egui::vec2(0.0, 2.0)], col, Stroke::NONE));
            }
        }
    }

    pub fn tab(self, p: &Painter, r: Rect, on: bool, hover: bool) {
        match self {
            Skin::Win10 => {
                let bg = if on { Color32::WHITE } else if hover { c(216, 234, 249) } else { FACE };
                p.rect_filled(r, 0.0, bg);
                border(p, r, c(217, 217, 217));
                if on {
                    hline(p, r.left() + 1.0, r.right() - 1.0, r.bottom() - 1.0, bg);
                }
            }
            Skin::Classic => {
                p.rect_filled(r, 0.0, FACE);
                hline(p, r.left() + 2.0, r.right() - 2.0, r.top(), Color32::WHITE);
                vline(p, r.left(), r.top() + 2.0, r.bottom(), Color32::WHITE);
                vline(p, r.right() - 1.0, r.top() + 2.0, r.bottom(), c(105, 105, 105));
                vline(p, r.right() - 2.0, r.top() + 1.0, r.bottom(), c(160, 160, 160));
            }
        }
    }

    pub fn progress(self, p: &Painter, r: Rect, v: f32) {
        p.rect_filled(r, 0.0, c(230, 230, 230));
        border(p, r, c(188, 188, 188));
        let i = r.shrink(1.0);
        p.rect_filled(Rect::from_min_size(i.min, egui::vec2(i.width() * v.clamp(0.0, 1.0), i.height())), 0.0, c(6, 176, 37));
    }

    pub fn panel(self, p: &Painter, r: Rect, sunken: bool) {
        p.rect_filled(r, 0.0, FACE);
        if sunken {
            edges(p, r, Color32::WHITE, c(160, 160, 160));
            edges(p, r.shrink(1.0), c(160, 160, 160), Color32::WHITE);
        } else {
            edges(p, r, Color32::WHITE, c(160, 160, 160));
        }
    }
}
