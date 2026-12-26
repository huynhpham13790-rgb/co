//! Bảng xem bộ nhớ: cột địa chỉ, dữ liệu 8/16/32 bit và ASCII.
use egui::{pos2, vec2, Align2, Color32, Id, Key, Rect, Sense, Ui};
use winkit::{
    scroll::{self, BAR},
    skin,
};

const ROW: f32 = 18.0;
const HEAD: Color32 = Color32::from_rgb(0xf5, 0xde, 0xb3);
const CELL: Color32 = Color32::from_rgb(0xfd, 0xfa, 0xf0);
const ZERO: Color32 = Color32::from_rgb(0xe6, 0xff, 0xe6);
const FULL: Color32 = Color32::from_rgb(0xe6, 0xe6, 0xff);
const LINE: Color32 = Color32::from_rgb(192, 192, 192);
const DARK: Color32 = Color32::from_rgb(106, 106, 106);
pub const RED: Color32 = Color32::from_rgb(0xff, 0xc8, 0xc8);
pub const PURPLE: Color32 = Color32::from_rgb(0xee, 0xa8, 0xee);

#[derive(Default)]
pub struct View {
    pub y: f32,
    pub x: f32,
    /// Địa chỉ ô đang chọn.
    pub sel: Option<u32>,
    /// Đầu kia của vùng chọn nhiều ô.
    pub from: Option<u32>,
    edit: Option<(u32, String, bool)>,
}
impl View {
    /// Vùng đang chọn: địa chỉ đầu và số byte, tròn theo ô w byte.
    pub fn range(&self, w: u32) -> Option<(u32, u32)> {
        let s = self.sel? & !(w - 1);
        let f = self.from.map_or(s, |f| f & !(w - 1));
        Some((s.min(f), s.abs_diff(f) + w))
    }
    pub fn go(&mut self, a: u32) {
        (self.sel, self.from) = (Some(a), None);
    }
}

/// Nguồn dữ liệu của bảng.
pub struct Data<'a> {
    pub start: u32,
    pub end: u32,
    pub get: &'a dyn Fn(u32) -> Option<u8>,
    pub mark: &'a dyn Fn(u32) -> Option<Color32>,
}

pub fn value(d: &Data, a: u32, w: u32) -> Option<String> {
    let v: Option<Vec<u8>> = (0..w).rev().map(|i| (d.get)(a + i)).collect();
    match v {
        Some(b) => Some(b.iter().map(|b| format!("{b:02X}")).collect()),
        // ô cuối thiếu byte: chỉ hiện phần có
        None => {
            let s: String = (0..w).rev().filter_map(|i| (d.get)(a + i)).map(|b| format!("{b:02X}")).collect();
            (!s.is_empty()).then_some(s)
        }
    }
}

/// Ký tự Windows-1252, ký tự không in được hiện dấu chấm.
fn ansi(b: u8) -> char {
    const HI: &str = "€.‚ƒ„…†‡ˆ‰Š‹Œ.Ž..‘’“”•–—˜™š›œ.žŸ";
    match b {
        0x20..=0x7e | 0xa1..=0xff => b as char,
        0x80..=0x9f => HI.chars().nth(b as usize - 0x80).unwrap_or('.'),
        _ => '.',
    }
}

pub fn empty(ui: &Ui, r: Rect) {
    ui.painter().rect_filled(r, 0.0, Color32::from_rgb(166, 166, 166));
    skin::border(ui.painter(), r, DARK);
}

/// Vẽ bảng. Trả về (địa chỉ, giá trị) khi người dùng sửa xong một ô.
pub fn show(ui: &mut Ui, key: &str, r: Rect, d: &Data, w: u32, v: &mut View, live: bool) -> Option<(u32, Vec<u8>)> {
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    p.rect_filled(r, 0.0, Color32::WHITE);
    skin::border(&p, r, DARK);
    let r = r.shrink(1.0);
    let cw = match w {
        1 => 35.0,
        2 => 50.0,
        _ => 80.0,
    };
    let n = 16 / w;
    let addr_w = 104.0;
    let ascii_x = n as f32 * cw;
    let total_w = ascii_x + 350.0;
    let base = d.start & !15;
    let rows = (d.end.saturating_sub(base)).div_ceil(16) as f32;
    let body = Rect::from_min_max(pos2(r.left() + addr_w, r.top() + ROW), pos2(r.right() - BAR, r.bottom() - BAR));
    let page = (body.height() / ROW).floor().max(1.0);

    if live && ui.rect_contains_pointer(r) {
        let s = ui.input(|i| i.smooth_scroll_delta());
        v.y -= s.y / ROW;
        v.x -= s.x;
    }
    scroll::bar(ui, &format!("{key}v"), Rect::from_min_max(pos2(r.right() - BAR, r.top()), pos2(r.right(), r.bottom() - BAR)), true, rows, page, 1.0, &mut v.y);
    scroll::bar(ui, &format!("{key}h"), Rect::from_min_max(pos2(r.left(), r.bottom() - BAR), pos2(r.right() - BAR, r.bottom())), false, total_w.max(1.0), body.width(), cw, &mut v.x);
    let font = skin::ui_font();
    let head = p.with_clip_rect(Rect::from_min_max(pos2(body.left(), r.top()), pos2(body.right(), body.top())).intersect(p.clip_rect()));
    let cells = p.with_clip_rect(body.intersect(p.clip_rect()));
    let side = p.with_clip_rect(Rect::from_min_max(r.min, pos2(body.left(), body.bottom())).intersect(p.clip_rect()));
    let cell = |p: &egui::Painter, c: Rect, bg: Color32, line: Color32| {
        p.rect_filled(c, 0.0, bg);
        p.hline(c.x_range(), c.bottom() - 0.5, egui::Stroke::new(1.0, line));
        p.vline(c.right() - 0.5, c.y_range(), egui::Stroke::new(1.0, line));
    };
    let hc = Rect::from_min_size(r.min, vec2(addr_w, ROW));
    cell(&side, hc, HEAD, DARK);
    skin::text(&side, pos2(hc.center().x - 12.0, hc.center().y), Align2::CENTER_CENTER, "Address", font.clone(), skin::TEXT);
    for i in 0..=n {
        let x = body.left() - v.x + i as f32 * cw;
        let c = Rect::from_min_size(pos2(x, r.top()), vec2(if i == n { 350.0 } else { cw }, ROW));
        cell(&head, c, HEAD, DARK);
        let t = if i == n { "ASCII".into() } else { format!("{:X}", i * w) };
        skin::text(&head, pos2(c.left() + 4.0, c.center().y), Align2::LEFT_CENTER, &t, font.clone(), skin::TEXT);
    }
    let hit = ui.interact(body, Id::unique((key, "body")), Sense::click_and_drag());
    let (press, shift) = ui.input(|i| (i.pointer.primary_pressed(), i.modifiers.shift));
    let at = hit.interact_pointer_pos().filter(|_| live && (hit.clicked() || ui.input(|i| i.pointer.primary_down())));
    if live && v.edit.is_none() && ui.memory(|m| m.has_focus(hit.id)) {
        ui.memory_mut(|m| m.set_focus_lock_filter(hit.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        keys(ui, d, w, page, v);
    }
    let first = v.y.floor() as u32;
    let mut out = None;
    let mut commit = false;
    let mut drawn = false;
    let range = v.range(w);
    for k in 0..(body.height() / ROW).ceil() as u32 {
        if (first + k) as f32 >= rows {
            break;
        }
        let a = base + 16 * (first + k);
        let y = body.top() + k as f32 * ROW;
        let c = Rect::from_min_size(pos2(r.left(), y), vec2(addr_w, ROW));
        cell(&side, c, HEAD, DARK);
        skin::text(&side, pos2(c.left() + 4.0, c.center().y), Align2::LEFT_CENTER, &format!("0x{a:08X}"), font.clone(), skin::TEXT);
        for i in 0..n {
            let ca = a + i * w;
            let c = Rect::from_min_size(pos2(body.left() - v.x + i as f32 * cw, y), vec2(cw, ROW));
            let t = if ca + w > d.start && ca < d.end { value(d, ca, w) } else { None };
            let mut bg = (0..w).find_map(|j| (d.mark)(ca + j)).unwrap_or(match t.as_deref() {
                Some("00") => ZERO,
                Some("FF") => FULL,
                _ => CELL,
            });
            let sel = range.is_some_and(|(s, n)| ca >= s && ca - s < n);
            if sel {
                bg = skin::SELECT;
            }
            cell(&cells, c, bg, LINE);
            if let Some(q) = at {
                if c.contains(q) && body.contains(q) && t.is_some() {
                    if v.edit.as_ref().is_some_and(|e| e.0 != ca) {
                        commit = true;
                    }
                    if press {
                        v.from = if shift { v.from.or(v.sel) } else { Some(ca) };
                    }
                    v.sel = Some(ca);
                    if hit.double_clicked() {
                        v.from = None;
                        v.edit = Some((ca, t.clone().unwrap_or_default(), true));
                    }
                }
            }
            if let Some((_, buf, fresh)) = v.edit.as_mut().filter(|e| e.0 == ca) {
                let id = Id::unique((key, "edit"));
                let resp = ui.put(c.shrink(1.0), egui::TextEdit::singleline(buf).id(id).font(font.clone()).margin(vec2(3.0, 1.0)).char_limit(2 * w as usize));
                drawn = true;
                if std::mem::take(fresh) {
                    // chọn hết để gõ là thay luôn; ô đã đủ chữ nên không chọn thì gõ không vào
                    resp.request_focus();
                    winkit::form::select(ui.ctx(), id, 0, buf.len());
                } else if live && !resp.has_focus() {
                    let (esc, enter) = ui.input(|i| (i.key_pressed(Key::Escape), i.key_pressed(Key::Enter)));
                    commit = !esc;
                    if esc {
                        v.edit = None;
                    }
                    if esc || enter {
                        ui.memory_mut(|m| m.request_focus(hit.id));
                    }
                }
            } else if let Some(t) = t {
                skin::text(&cells, pos2(c.left() + 4.0, c.center().y), Align2::LEFT_CENTER, &t, font.clone(), if sel { Color32::WHITE } else { skin::TEXT });
            }
        }
        let c = Rect::from_min_size(pos2(body.left() - v.x + ascii_x, y), vec2(350.0, ROW));
        cell(&cells, c, Color32::from_rgb(255, 255, 250), LINE);
        for i in 0..16 {
            if let Some(b) = (d.get)(a + i) {
                let ch = ansi(b);
                skin::text(&cells, pos2(c.left() + 7.5 + 7.5 * i as f32, c.center().y), Align2::CENTER_CENTER, &ch.to_string(), font.clone(), skin::TEXT);
            }
        }
    }
    // cuộn mất ô đang sửa thì coi như sửa xong
    if commit || (live && !drawn && v.edit.is_some()) {
        if let Some((a, s, _)) = v.edit.take() {
            if let Ok(x) = u32::from_str_radix(s.trim(), 16) {
                let new = x.to_le_bytes()[..w as usize].to_vec();
                if (0..w).any(|i| (d.get)(a + i).is_some_and(|o| o != new[i as usize])) {
                    out = Some((a, new));
                }
            }
        }
    }
    if at.is_some() && v.edit.is_none() {
        ui.memory_mut(|m| m.request_focus(hit.id));
    }
    out
}

/// Dời ô chọn bằng phím; giữ Shift để chọn nhiều ô.
fn keys(ui: &Ui, d: &Data, w: u32, page: f32, v: &mut View) {
    const K: [(Key, i64); 6] = [(Key::ArrowLeft, -1), (Key::ArrowRight, 1), (Key::ArrowUp, -16), (Key::ArrowDown, 16), (Key::PageUp, -1000), (Key::PageDown, 1000)];
    let Some(old) = v.sel.map(|s| s & !(w - 1)) else { return };
    let Some(k) = ui.input(|i| K.iter().find(|k| i.key_pressed(k.0)).map(|k| k.1)) else { return };
    let by = match k {
        -1 | 1 => k * w as i64,
        -1000 | 1000 => k.signum() * 16 * page as i64,
        _ => k,
    };
    let to = old as i64 + by;
    if to < (d.start & !(w - 1)) as i64 || to >= d.end as i64 {
        return;
    }
    v.from = if ui.input(|i| i.modifiers.shift) { v.from.or(Some(old)) } else { None };
    v.sel = Some(to as u32);
    let row = ((to - (d.start & !15) as i64) / 16) as f32;
    v.y = v.y.min(row).max(row + 1.0 - page);
}

/// Danh sách có ô chọn ở cột đầu. Trả về dòng vừa bấm.
pub fn check_list(ui: &mut Ui, key: &str, r: Rect, heads: &[(&str, f32)], rows: &[(bool, Vec<String>)], pos: &mut f32, live: bool) -> Option<usize> {
    let p = ui.painter().with_clip_rect(r);
    skin::Skin::Win10.field(&p, r, Default::default(), Color32::WHITE);
    let r = r.shrink(1.0);
    let rh = 17.0;
    let hh = 22.0;
    let body = Rect::from_min_max(pos2(r.left(), r.top() + hh), pos2(r.right() - BAR, r.bottom()));
    if ui.rect_contains_pointer(r) {
        *pos -= ui.input(|i| i.smooth_scroll_delta().y) / rh;
    }
    let page = (body.height() / rh).floor();
    scroll::bar(ui, key, Rect::from_min_max(pos2(r.right() - BAR, body.top()), r.max), true, rows.len() as f32, page, 1.0, pos);
    let mut x = r.left();
    for (t, w) in heads {
        skin::text(&p, pos2(x + 6.0, r.top() + hh / 2.0), Align2::LEFT_CENTER, t, skin::ui_font(), skin::TEXT);
        x += w;
        p.vline(x - 0.5, r.top()..=body.top(), egui::Stroke::new(1.0, Color32::from_rgb(229, 229, 229)));
    }
    let q = p.with_clip_rect(body);
    let resp = ui.interact(body, Id::unique((key, "rows")), Sense::click());
    let first = pos.floor() as usize;
    let mut out = None;
    for (k, (on, cols)) in rows.iter().enumerate().skip(first).take(page as usize + 1) {
        let y = body.top() + (k - first) as f32 * rh;
        let mut x = r.left();
        let line = Rect::from_min_size(pos2(x, y), vec2(body.width(), rh));
        if resp.hover_pos().is_some_and(|m| line.contains(m)) {
            q.rect_filled(line, 0.0, Color32::from_rgb(229, 243, 255));
        }
        skin::Skin::Win10.check(&q, Rect::from_min_size(pos2(x + 4.0, y + 2.0), vec2(13.0, 13.0)), *on, Default::default());
        for (i, (_, w)) in heads.iter().enumerate() {
            let dx = if i == 0 { 22.0 } else { 6.0 };
            skin::text(&q, pos2(x + dx, line.center().y), Align2::LEFT_CENTER, cols.get(i).map_or("", |s| s.as_str()), skin::ui_font(), skin::TEXT);
            x += w;
        }
        if live && resp.clicked() && resp.interact_pointer_pos().is_some_and(|m| line.contains(m)) {
            out = Some(k);
        }
    }
    out
}
