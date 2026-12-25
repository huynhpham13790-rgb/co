//! Khung cửa sổ kiểu Eclipse 3.x: nhóm tab, nút thanh công cụ, cây thư mục, vách ngăn kéo được.
use egui::{epaint::PathShape, pos2, vec2, Align2, Color32, Id, Pos2, Rect, Sense, Stroke, Ui};
use winkit::{
    assets,
    form::{Ctl, Form},
    skin, Skin,
};

pub const EDGE: Color32 = Color32::from_rgb(160, 160, 160);
const HOT: Color32 = Color32::from_rgb(106, 175, 242);
pub const TAB_H: f32 = 25.0;

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
pub const LINK: Color32 = rgb(0x0000ff);
pub const TITLE: Color32 = rgb(0x1f4e79);

/// Vẽ icon trong bộ CoIDE, căn giữa ô r. Trả về false khi chưa có icon.
pub fn icon(ui: &Ui, r: Rect, name: &str, on: bool) -> bool {
    let Some(t) = assets::icon(ui.ctx(), &format!("coide/{name}")) else { return false };
    let s = t.resolution_vec2();
    let k = (r.width() / s.x).min(r.height() / s.y).min(1.0);
    let at = (r.center() - s * k / 2.0).round();
    let tint = if on { Color32::WHITE } else { Color32::from_white_alpha(130) };
    ui.painter().image(t.id(), Rect::from_min_size(at, s * k), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), tint);
    true
}

/// Nút trên thanh công cụ. alt là chữ thay khi thiếu icon.
pub fn tool(ui: &mut Ui, r: Rect, ic: &str, alt: &str, tip: &str, on: bool, down: bool) -> bool {
    let q = ui.interact(r, Id::unique(("tool", tip, r.min.x as i32, r.min.y as i32)), if on { Sense::click() } else { Sense::hover() });
    if on && (q.hovered() || down) {
        ui.painter().rect(r, 0.0, if q.is_pointer_button_down_on() || down { rgb(0xcce4f7) } else { rgb(0xe5f1fb) }, Stroke::new(1.0, rgb(0x99ccff)), egui::StrokeKind::Inside);
    }
    if !icon(ui, Rect::from_center_size(r.center(), vec2(16.0, 16.0)), ic, on) {
        skin::text(ui.painter(), r.center(), Align2::CENTER_CENTER, alt, skin::ui_font(), if on { skin::TEXT } else { skin::GRAY });
    }
    q.on_hover_text(tip).clicked()
}

pub struct Tab<'a> {
    pub icon: &'a str,
    pub text: String,
    pub close: bool,
}
#[derive(Default, Debug)]
pub struct FolderEv {
    pub select: Option<usize>,
    pub close: Option<usize>,
    pub min: bool,
    pub max: bool,
    pub context: Option<(usize, Pos2)>,
    /// Bấm nút "»": các tab đang bị ẩn và chỗ mở danh sách.
    pub more: Option<(Vec<usize>, Pos2)>,
}

/// Một nhóm tab (CTabFolder). Trả về vùng nội dung, sự kiện và mép phải của tab cuối.
pub fn folder(ui: &mut Ui, key: &str, r: Rect, tabs: &[Tab], active: usize, focus: bool, maxed: bool) -> (Rect, FolderEv, f32) {
    let mut ev = FolderEv::default();
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    p.rect(r.shrink(0.5), egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, Color32::WHITE, Stroke::new(1.0, EDGE), egui::StrokeKind::Middle);
    let bar = Rect::from_min_size(r.min + vec2(1.0, 1.0), vec2(r.width() - 2.0, TAB_H - 1.0));
    p.rect_filled(bar, egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, rgb(0xf4f4f4));
    let mut x = r.left() + 1.0;
    let mut end = r.right() - 44.0;
    let wide = |i: usize, t: &Tab| 24.0 + p.layout_no_wrap(t.text.clone(), skin::ide_font(), skin::TEXT).size().x + if t.close { 22.0 } else { 8.0 } + if i == active { 14.0 } else { 4.0 };
    let ws: Vec<f32> = tabs.iter().enumerate().map(|(i, t)| wide(i, t)).collect();
    // không đủ chỗ thì ẩn bớt tab như Eclipse, tab đang mở luôn nhìn thấy
    let mut hidden: Vec<usize> = vec![];
    if x + ws.iter().sum::<f32>() > end {
        end -= 26.0;
        let mut left = end - x - ws.get(active).copied().unwrap_or(0.0);
        for (i, w) in ws.iter().enumerate().filter(|x| x.0 != active) {
            left -= w;
            if left < 0.0 {
                hidden.push(i);
            }
        }
    }
    for (i, t) in tabs.iter().enumerate().filter(|x| !hidden.contains(&x.0)) {
        let g = p.layout_no_wrap(t.text.clone(), skin::ide_font(), skin::TEXT);
        let w = ws[i];
        let q = Rect::from_min_size(pos2(x, r.top()), vec2(w.min((end - x).max(20.0)), TAB_H));
        x += w;
        let resp = ui.interact(q, Id::unique((key, "tab", i)), Sense::click());
        if i == active {
            // cạnh phải uốn cong như Eclipse
            let (b, rr) = (q.bottom(), q.right());
            let mut v = vec![pos2(q.left(), b), pos2(q.left(), q.top() + 1.0)];
            v.extend((0..=8).map(|k| {
                let t = k as f32 / 8.0;
                let s = t * t * (3.0 - 2.0 * t);
                pos2(rr - 16.0 + 22.0 * t, q.top() + 1.0 + (TAB_H - 1.0) * s)
            }));
            let (top, low) = if focus { (rgb(0xd6e9fc), rgb(0x8ec3f7)) } else { (Color32::WHITE, Color32::WHITE) };
            let mut mesh = egui::Mesh::default();
            for q in &v {
                let k = (q.y - r.top()) / TAB_H;
                let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k) as u8;
                mesh.colored_vertex(*q, Color32::from_rgb(mix(top.r(), low.r()), mix(top.g(), low.g()), mix(top.b(), low.b())));
            }
            for k in 1..v.len() as u32 - 1 {
                mesh.add_triangle(0, k, k + 1);
            }
            p.add(mesh);
            p.add(PathShape::line(v[1..].to_vec(), Stroke::new(1.0, if focus { HOT } else { EDGE })));
        } else {
            p.vline(q.right(), q.top() + 3.0..=q.bottom() - 3.0, Stroke::new(1.0, rgb(0xd8d8d8)));
        }
        icon(ui, Rect::from_min_size(q.min + vec2(4.0, 4.0), vec2(16.0, 16.0)), t.icon, true);
        p.galley(pos2(q.left() + 24.0, (q.top() + 12.5 - g.size().y / 2.0).round()), g.clone(), skin::TEXT);
        if t.close && (i == active || resp.contains_pointer()) {
            let c = Rect::from_min_size(pos2(q.left() + 24.0 + g.size().x + 6.0, q.top() + 7.0), vec2(12.0, 12.0));
            let cr = ui.interact(c, Id::unique((key, "close", i)), Sense::click());
            let col = if cr.hovered() { rgb(0xe04343) } else { rgb(0x787878) };
            let k = c.shrink(2.5);
            p.line_segment([k.left_top(), k.right_bottom()], Stroke::new(2.0, col));
            p.line_segment([k.right_top(), k.left_bottom()], Stroke::new(2.0, col));
            if cr.clicked() {
                ev.close = Some(i);
            }
        }
        if resp.middle_clicked() && t.close {
            ev.close = Some(i);
        }
        if resp.clicked() && ev.close.is_none() {
            ev.select = Some(i);
        }
        if resp.double_clicked() {
            ev.max = true;
        }
        if resp.secondary_clicked() {
            ev.context = resp.interact_pointer_pos().map(|q| (i, q));
        }
    }
    if !hidden.is_empty() {
        let b = Rect::from_min_size(pos2(end + 2.0, r.top() + 3.0), vec2(22.0, 18.0));
        let q = ui.interact(b, Id::unique((key, "more")), Sense::click());
        if q.hovered() {
            p.rect(b, 0.0, rgb(0xe5f1fb), Stroke::new(1.0, rgb(0x99ccff)), egui::StrokeKind::Inside);
        }
        let g = skin::text(&p, b.min + vec2(2.0, 7.0), egui::Align2::LEFT_CENTER, "»", skin::ide_font(), skin::TEXT);
        skin::text(&p, pos2(g.right() + 1.0, b.top() + 11.0), egui::Align2::LEFT_CENTER, &hidden.len().to_string(), skin::ide_font(), skin::TEXT);
        x = end + 24.0;
        if q.clicked() {
            ev.more = Some((hidden, b.left_bottom()));
        }
    }
    for (k, dx) in [(0, 38.0), (1, 20.0)] {
        let b = Rect::from_min_size(pos2(r.right() - dx, r.top() + 3.0), vec2(16.0, 16.0));
        let q = ui.interact(b, Id::unique((key, "mm", k)), Sense::click());
        if q.hovered() {
            p.rect(b, 0.0, rgb(0xe5f1fb), Stroke::new(1.0, rgb(0x99ccff)), egui::StrokeKind::Inside);
        }
        let c = b.center();
        let s = Stroke::new(1.0, rgb(0x606060));
        if k == 0 {
            p.rect_stroke(Rect::from_min_size(c + vec2(-4.5, -1.5), vec2(9.0, 3.0)), 0.0, s, egui::StrokeKind::Middle);
        } else if maxed {
            p.rect_stroke(Rect::from_min_size(c + vec2(-1.5, -4.5), vec2(6.0, 5.0)), 0.0, s, egui::StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_size(c + vec2(-4.5, -1.5), vec2(6.0, 5.0)), 0.0, s, egui::StrokeKind::Middle);
        } else {
            p.rect_stroke(Rect::from_min_size(c + vec2(-4.5, -4.5), vec2(9.0, 9.0)), 0.0, s, egui::StrokeKind::Middle);
            p.hline(c.x - 4.5..=c.x + 4.5, c.y - 2.5, s);
        }
        if q.clicked() {
            if k == 0 { ev.min = true } else { ev.max = true }
        }
    }
    let body = Rect::from_min_max(pos2(r.left() + 1.0, r.top() + TAB_H), r.max - vec2(1.0, 1.0));
    p.hline(r.x_range(), body.top() - 0.5, Stroke::new(1.0, if focus { HOT } else { EDGE }));
    if focus {
        p.rect_stroke(Rect::from_min_max(pos2(r.left() + 1.0, body.top() - 0.5), r.max - vec2(1.0, 1.0)), 0.0, Stroke::new(2.0, HOT), egui::StrokeKind::Middle);
    }
    (body.shrink(if focus { 1.0 } else { 0.0 }), ev, x)
}

/// Vách ngăn kéo được giữa hai vùng.
pub fn sash(ui: &mut Ui, key: &str, r: Rect, vertical: bool, pos: &mut f32, sign: f32, min: f32, max: f32) {
    let q = ui.interact(r, Id::unique(("sash", key)), Sense::drag());
    let cur = if vertical { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical };
    if q.dragged() {
        *pos += sign * if vertical { q.drag_delta().x } else { q.drag_delta().y };
    }
    *pos = pos.clamp(min, max.max(min));
    q.on_hover_cursor(cur);
}

/// Một dòng của cây. Trả về (bấm mũi tên, response cả dòng).
#[allow(clippy::too_many_arguments)]
pub fn tree_row(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug, r: Rect, depth: usize, open: Option<bool>, ic: &str, text: &str, sel: bool, font: egui::FontId) -> (bool, egui::Response) {
    let id = Id::unique(("tree", key));
    let q = ui.interact(r, id, Sense::click());
    let x = r.left() + 3.0 + depth as f32 * 19.0;
    let a = Rect::from_center_size(pos2(x + 8.0, r.center().y), vec2(14.0, 14.0));
    let mut tog = false;
    let p = ui.painter().clone();
    if let Some(o) = open {
        let aq = ui.interact(a, id.with("a"), Sense::click());
        tog = aq.clicked();
        let c = a.center();
        let col = if aq.hovered() { rgb(0x4ec4f0) } else if o { rgb(0x404040) } else { rgb(0xa6a6a6) };
        let v = if o { [c + vec2(-4.0, -2.0), c + vec2(0.0, 2.0), c + vec2(4.0, -2.0)] } else { [c + vec2(-2.0, -4.0), c + vec2(2.0, 0.0), c + vec2(-2.0, 4.0)] };
        p.add(PathShape::line(v.to_vec(), Stroke::new(1.3, col)));
    }
    let tx = if ic.is_empty() { x + 17.0 } else { x + 37.0 };
    if !ic.is_empty() {
        icon(ui, Rect::from_min_size(pos2(x + 17.0, r.center().y - 8.0), vec2(16.0, 16.0)), ic, true);
    }
    let g = p.layout_no_wrap(text.into(), font, skin::TEXT);
    if sel || q.hovered() {
        let b = Rect::from_min_max(pos2(tx - 2.0, r.top()), pos2(tx + g.size().x + 3.0, r.bottom()));
        p.rect_filled(b, 0.0, if sel { rgb(0xcce8ff) } else { rgb(0xe5f3ff) });
    }
    p.galley(pos2(tx, (r.center().y - g.size().y / 2.0).round()), g, skin::TEXT);
    (tog, q)
}

/// Chữ liên kết gạch chân; bấm được.
pub fn link(ui: &mut Ui, key: impl std::hash::Hash + std::fmt::Debug, at: Pos2, text: &str, font: egui::FontId, col: Color32) -> (Rect, bool) {
    let g = ui.painter().layout_no_wrap(text.into(), font, col);
    let r = Rect::from_min_size(at, g.size());
    let q = ui.interact(r, Id::unique(("link", key)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().galley(at, g, col);
    ui.painter().hline(r.x_range(), r.bottom() - 1.0, Stroke::new(1.0, col));
    (r, q.clicked())
}

/// Dòng mô tả control: loại, id, x, y, w, h, chữ.
pub type Row = (&'static str, &'static str, i32, i32, i32, i32, &'static str);

/// Dựng form từ bảng tọa độ. Id "x>" neo cả hai cạnh ngang, "x|" neo cạnh phải.
pub fn form(id: &str, w: i32, h: i32, rows: &[Row]) -> Form {
    let mut children = vec![];
    for &(kind, name, x, y, cw, ch, text) in rows {
        let anchors: Vec<String> = match name.chars().last() {
            Some('>') => vec!["left".into(), "right".into(), "top".into()],
            Some('|') => vec!["right".into(), "top".into()],
            _ => vec![],
        };
        let (kind, align) = kind.split_once(':').unwrap_or((kind, ""));
        let (text, items) = if kind == "combo" { (text.split('|').next().unwrap_or(""), text.split('|').filter(|s| !s.is_empty()).map(String::from).collect()) } else { (text, vec![]) };
        children.push(Ctl {
            id: name.trim_end_matches(['>', '|']).into(),
            kind: kind.into(),
            x: x as f32,
            y: y as f32,
            w: cw as f32,
            h: ch as f32,
            text: text.into(),
            sel: (kind == "combo").then_some(0),
            items,
            anchors,
            align: align.replace("ro", "").replace("def", ""),
            readonly: align == "ro",
            default: align == "def",
            ..Default::default()
        });
    }
    let root = Ctl { id: id.into(), kind: "form".into(), w: w as f32, h: h as f32, children, ..Default::default() };
    let mut f = Form::from_ctl(root, Skin::Win10, "coide");
    f.font = skin::ide_font();
    f
}

/// Thanh tiêu đề xanh nhạt của Configuration và Repository.
pub fn header(ui: &Ui, r: Rect) {
    let p = ui.painter();
    let mut m = egui::Mesh::default();
    let (a, b) = (Color32::WHITE, rgb(0xe3f0fd));
    m.colored_vertex(r.left_top(), a);
    m.colored_vertex(r.right_top(), a);
    m.colored_vertex(r.right_bottom(), b);
    m.colored_vertex(r.left_bottom(), b);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
    p.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, rgb(0xb9d6f2)));
}
pub const fn hex(v: u32) -> Color32 {
    rgb(v)
}
