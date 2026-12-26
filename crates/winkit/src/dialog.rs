//! Hộp thoại: mỗi hộp là một cửa sổ riêng như trên Windows.
use crate::skin::{self, Look, Skin};
use egui::{pos2, vec2, Align2, Color32, Key, Rect, Sense, Stroke, Ui, Vec2, ViewportBuilder, ViewportId};

/// Mở cửa sổ con kích thước cố định. Trả về (kết quả, người dùng bấm nút X hoặc Esc).
pub fn modal<R>(ctx: &egui::Context, key: &str, title: &str, size: Vec2, mut f: impl FnMut(&mut Ui) -> R) -> (R, bool) {
    window(ctx, key, title, size, false, &mut f)
}

pub fn window<R>(ctx: &egui::Context, key: &str, title: &str, size: Vec2, resizable: bool, f: &mut dyn FnMut(&mut Ui) -> R) -> (R, bool) {
    let mut vb = ViewportBuilder::default().with_title(title).with_inner_size(size).with_resizable(resizable).with_window_type(egui::X11WindowType::Dialog);
    if !resizable {
        vb = vb.with_min_inner_size(size).with_max_inner_size(size).with_maximize_button(false).with_minimize_button(false);
    }
    if let Some(o) = ctx.input(|i| i.viewport().outer_rect) {
        let q = o.center() - size / 2.0 - vec2(0.0, 14.0);
        vb = vb.with_position(pos2(q.x.max(0.0), q.y.max(0.0)));
    }
    let n = ctx.input(|i| i.raw.viewports.len());
    if !crate::wm::adopt(n) {
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }
    ctx.show_viewport_immediate(ViewportId::from_hash_of(key), vb, |ui, _| {
        ui.painter().rect_filled(ui.ctx().content_rect(), 0.0, skin::FACE);
        let r = f(ui);
        let close = ui.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape));
        (r, close)
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MsgIcon {
    Info,
    Warning,
    Error,
    Question,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Buttons {
    Ok,
    OkCancel,
    YesNo,
    YesNoCancel,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    Yes,
    No,
    Cancel,
}

#[derive(Clone, Debug)]
pub struct MsgBox {
    pub title: String,
    pub text: String,
    pub icon: MsgIcon,
    pub buttons: Buttons,
    /// Nút đang chọn khi hộp vừa mở, tính từ 0.
    pub default: usize,
    /// Nhãn để chương trình biết câu trả lời thuộc về việc gì.
    pub tag: String,
}

impl MsgBox {
    pub fn new(icon: MsgIcon, title: &str, text: impl Into<String>) -> Self {
        MsgBox { title: title.into(), text: text.into(), icon, buttons: Buttons::Ok, default: 0, tag: String::new() }
    }
    pub fn ask(title: &str, text: impl Into<String>, tag: &str) -> Self {
        MsgBox { buttons: Buttons::YesNo, tag: tag.into(), ..Self::new(MsgIcon::Question, title, text) }
    }
    pub fn buttons(mut self, b: Buttons, tag: &str) -> Self {
        self.buttons = b;
        self.tag = tag.into();
        self
    }
    /// Chọn sẵn nút khác, như câu hỏi ghi đè file của Windows chọn sẵn No.
    pub fn default(mut self, i: usize) -> Self {
        self.default = i;
        self
    }
}

pub fn draw_icon(p: &egui::Painter, c: egui::Pos2, i: MsgIcon) {
    let white = Color32::WHITE;
    match i {
        MsgIcon::Warning => {
            let y = Color32::from_rgb(255, 200, 40);
            p.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, -15.0), c + vec2(16.0, 14.0), c + vec2(-16.0, 14.0)], y, Stroke::new(1.0, Color32::from_rgb(190, 140, 0))));
            p.text(c + vec2(0.0, 4.0), Align2::CENTER_CENTER, "!", skin::bold(20.0), Color32::BLACK);
        }
        _ => {
            let (col, s) = match i {
                MsgIcon::Error => (Color32::from_rgb(232, 17, 35), "×"),
                MsgIcon::Info => (Color32::from_rgb(0, 120, 215), "i"),
                _ => (Color32::from_rgb(0, 120, 215), "?"),
            };
            p.circle_filled(c, 15.5, col);
            p.text(c, Align2::CENTER_CENTER, s, skin::bold(if i == MsgIcon::Error { 28.0 } else { 20.0 }), white);
        }
    }
}

/// Vẽ hộp thông báo đang chờ (nếu có). Trả về (tag, câu trả lời) khi đóng.
pub fn message_box(ctx: &egui::Context, cur: &mut Option<MsgBox>) -> Option<(String, Answer)> {
    let m = cur.clone()?;
    let g = ctx.fonts_mut(|f| f.layout(m.text.clone(), skin::ide_font(), skin::TEXT, 420.0));
    let size = vec2((g.size().x + 90.0).max(180.0), g.size().y.max(32.0) + 100.0).round();
    let labels: &[&str] = match m.buttons {
        Buttons::Ok => &["OK"],
        Buttons::OkCancel => &["OK", "Cancel"],
        Buttons::YesNo => &["Yes", "No"],
        Buttons::YesNoCancel => &["Yes", "No", "Cancel"],
    };
    // nút đang chọn, đổi bằng mũi tên hoặc Tab
    let key = egui::Id::unique(("msgsel", &m.title, &m.text));
    let sel = ctx.data(|d| d.get_temp::<usize>(key)).unwrap_or(m.default).min(labels.len() - 1);
    let mut to = sel;
    let (mut ans, close) = modal(ctx, "msgbox", &m.title, size, |ui| {
        let full = Rect::from_min_size(pos2(0.0, 0.0), size);
        let top = Rect::from_min_max(full.min, pos2(full.right(), full.bottom() - 46.0));
        ui.painter().rect_filled(top, 0.0, Color32::WHITE);
        draw_icon(ui.painter(), pos2(41.0, top.center().y), m.icon);
        ui.painter().galley(pos2(68.0, (top.center().y - g.size().y / 2.0).round()), g.clone(), skin::TEXT);
        let mut out = None;
        ui.input_mut(|k| {
            let n = labels.len();
            let no = egui::Modifiers::NONE;
            if k.consume_key(no, Key::ArrowRight) || k.consume_key(no, Key::ArrowDown) || k.consume_key(no, Key::Tab) {
                to = (sel + 1) % n;
            }
            if k.consume_key(no, Key::ArrowLeft) || k.consume_key(no, Key::ArrowUp) || k.consume_key(egui::Modifiers::SHIFT, Key::Tab) {
                to = (sel + n - 1) % n;
            }
        });
        for (i, l) in labels.iter().enumerate() {
            let r = Rect::from_min_size(pos2(full.right() - 12.0 - 84.0 * (labels.len() - i) as f32, full.bottom() - 35.0), vec2(76.0, 24.0));
            let resp = ui.interact(r, egui::Id::unique(("msgbtn", i)), Sense::click());
            Skin::Win10.button(ui.painter(), r, Look { hover: resp.hovered(), down: resp.is_pointer_button_down_on(), default: i == sel, ..Default::default() });
            skin::text(ui.painter(), r.center(), Align2::CENTER_CENTER, l, skin::ide_font(), skin::TEXT);
            let letter = Key::from_name(&l[..1]).filter(|_| labels.len() > 1 && *l != "Cancel" && *l != "OK");
            if resp.clicked() || ui.input(|k| (i == sel && (k.key_pressed(Key::Enter) || k.key_pressed(Key::Space))) || letter.is_some_and(|x| k.key_pressed(x))) {
                out = Some([Answer::Yes, Answer::No, Answer::Cancel][i]);
            }
        }
        out
    });
    if to != sel {
        ctx.data_mut(|d| d.insert_temp(key, to));
    }
    if ans.is_none() && close {
        ans = Some(match m.buttons {
            Buttons::Ok => Answer::Yes,
            Buttons::YesNoCancel => Answer::Cancel,
            _ => Answer::No,
        });
    }
    ans.map(|a| {
        ctx.data_mut(|d| d.remove::<usize>(key));
        *cur = None;
        (m.tag, a)
    })
}
