//! Thanh cuộn kiểu Windows 10, dùng cho các bảng tự vẽ.
use egui::{pos2, vec2, Color32, Id, Rect, Sense, Stroke, Ui};

pub const BAR: f32 = 17.0;

/// Vẽ thanh cuộn và cập nhật pos trong khoảng 0..=total-page.
pub fn bar(ui: &mut Ui, key: &str, r: Rect, vertical: bool, total: f32, page: f32, step: f32, pos: &mut f32) {
    let max = (total - page).max(0.0);
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, Color32::from_rgb(240, 240, 240));
    let (a, b) = if vertical {
        (Rect::from_min_size(r.min, vec2(BAR, BAR)), Rect::from_min_size(pos2(r.left(), r.bottom() - BAR), vec2(BAR, BAR)))
    } else {
        (Rect::from_min_size(r.min, vec2(BAR, BAR)), Rect::from_min_size(pos2(r.right() - BAR, r.top()), vec2(BAR, BAR)))
    };
    for (i, q) in [a, b].into_iter().enumerate() {
        let resp = ui.interact(q, Id::unique((key, "btn", i)), Sense::click_and_drag());
        if resp.hovered() && max > 0.0 {
            p.rect_filled(q, 0.0, Color32::from_rgb(218, 218, 218));
        }
        if resp.is_pointer_button_down_on() {
            *pos += if i == 0 { -step } else { step };
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
        }
        let c = q.center();
        let s = if i == 0 { 1.0 } else { -1.0 };
        let d = |x: f32, y: f32| if vertical { c + vec2(x, y * s) } else { c + vec2(y * s, x) };
        let col = if max > 0.0 { Color32::from_rgb(96, 96, 96) } else { Color32::from_rgb(190, 190, 190) };
        p.line_segment([d(-3.5, 1.8), d(0.0, -1.7)], Stroke::new(1.5, col));
        p.line_segment([d(0.0, -1.7), d(3.5, 1.8)], Stroke::new(1.5, col));
    }
    if max > 0.0 {
        let track = if vertical { Rect::from_min_max(a.left_bottom(), b.right_top()) } else { Rect::from_min_max(a.right_top(), b.left_bottom()) };
        let len = if vertical { track.height() } else { track.width() };
        let th = (len * page / total).max(17.0);
        let off = *pos / max * (len - th);
        let thumb = if vertical { Rect::from_min_size(track.min + vec2(0.0, off), vec2(BAR, th)) } else { Rect::from_min_size(track.min + vec2(off, 0.0), vec2(th, BAR)) };
        let back = ui.interact(track, Id::unique((key, "track")), Sense::click());
        let resp = ui.interact(thumb, Id::unique((key, "thumb")), Sense::drag());
        if resp.dragged() {
            let d = resp.drag_delta();
            *pos += (if vertical { d.y } else { d.x }) * max / (len - th).max(1.0);
        } else if back.clicked() {
            if let Some(m) = back.interact_pointer_pos() {
                let before = if vertical { m.y < thumb.top() } else { m.x < thumb.left() };
                *pos += if before { -page } else { page };
            }
        }
        let g = if resp.dragged() { 96 } else if resp.hovered() { 166 } else { 205 };
        p.rect_filled(thumb, 0.0, Color32::from_gray(g));
    }
    *pos = pos.clamp(0.0, max);
}
