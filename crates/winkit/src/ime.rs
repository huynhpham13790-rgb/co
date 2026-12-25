//! Giữ đúng thứ tự giữa chữ của bộ gõ tiếng Việt với phím và chuột.
//!
//! Hai chỗ hay mất chữ: hộp thoại đọc ô nhập trước khi vẽ nên phím Enter đến cùng lúc với chữ sẽ
//! dùng chữ cũ; và bấm chuột khi đang gõ dở thì con trỏ rời đi trước khi bộ gõ chốt chữ.
use egui::{Context, Event, ImeEvent, Key, Plugin, RawInput, Ui, ViewportId};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// Chờ bộ gõ lâu nhất chừng này, phòng khi nó không trả lời.
const LIMIT: Duration = Duration::from_millis(200);
/// Xlib có thể giao phím trả về trước chữ vừa chốt vài mili giây.
const GRACE: Duration = Duration::from_millis(20);

#[derive(Default)]
struct View {
    /// Con trỏ đang ở một ô nhập chữ.
    typing: bool,
    held: Vec<Event>,
    /// Đang đợi bộ gõ chốt chữ, tới lúc này thì thôi.
    until: Option<Instant>,
    /// Vừa đưa chữ vào ô, cần vẽ lại một lần: nút đang mờ có thể vừa sáng lên.
    redraw: bool,
}

pub struct Order {
    views: HashMap<ViewportId, View>,
    /// Máy có bộ gõ X11 hay không.
    active: bool,
}

impl Order {
    pub fn new() -> Self {
        let im = std::env::var("XMODIFIERS").unwrap_or_default();
        Order { views: HashMap::new(), active: im.starts_with("@im=") && im.len() > 4 && im != "@im=none" }
    }
}

impl Plugin for Order {
    fn debug_name(&self) -> &'static str {
        "winkit-ime"
    }
    fn on_end_pass(&mut self, ui: &mut Ui) {
        self.views.entry(ui.ctx().viewport_id()).or_default().typing = ui.output(|o| o.ime.is_some());
    }
    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        let id = input.viewport_id;
        let now = Instant::now();
        let v = self.views.entry(id).or_default();
        if v.until.is_none() && v.held.is_empty() && self.active && v.typing {
            if let Some(i) = input.events.iter().position(|e| matches!(e, Event::PointerButton { pressed: true, .. })) {
                v.held = input.events.split_off(i);
                v.until = Some(now + LIMIT);
                crate::wm::flush_ime();
            }
        }
        if let Some(t) = v.until {
            // chữ của bộ gõ đi trước, mọi thứ khác xếp hàng
            for e in std::mem::take(&mut input.events) {
                match e {
                    Event::Ime(_) => {
                        v.redraw |= matches!(e, Event::Ime(ImeEvent::Commit(_)));
                        input.events.push(e);
                    }
                    Event::Key { key: Key::F24, .. } => v.until = Some(t.min(now + GRACE)),
                    e => v.held.push(e),
                }
            }
            if v.until.is_some_and(|t| t > now) {
                ctx.request_repaint_after_for(Duration::from_millis(5), id);
                return;
            }
            v.until = None;
            if !input.events.is_empty() {
                ctx.request_repaint_of(id);
                return;
            }
        }
        let late = !v.held.is_empty();
        if late {
            v.held.append(&mut input.events);
            if std::mem::take(&mut v.redraw) {
                ctx.request_repaint_of(id);
                return;
            }
            input.events = std::mem::take(&mut v.held);
        }
        input.events.retain(|e| !matches!(e, Event::Key { key: Key::F24, .. }));
        // nhấn và nhả chuột đã phải đợi thì đi riêng từng khung hình như bình thường
        let release = input.events.iter().position(|e| matches!(e, Event::PointerButton { pressed: false, .. })).filter(|i| late && *i > 0);
        if let Some(i) = [cut(&input.events), release].into_iter().flatten().min() {
            v.held = input.events.split_off(i);
            ctx.request_repaint_of(id);
        }
    }
}

/// Vị trí phím đầu tiên phải đợi khung hình sau.
fn cut(ev: &[Event]) -> Option<usize> {
    let (mut commit, mut text) = (false, false);
    ev.iter().position(|e| {
        match e {
            Event::Ime(ImeEvent::Commit(_)) => commit = true,
            Event::Text(_) | Event::Paste(_) => text = true,
            Event::Key { key, pressed: true, .. } => return commit || text && *key == Key::Enter,
            _ => {}
        }
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    #[test]
    fn keys_and_clicks_wait_for_the_text_before_them() {
        let key = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let text = |s: &str| Event::Text(s.into());
        let commit = || Event::Ime(ImeEvent::Commit("đèn".into()));
        assert_eq!(cut(&[commit(), key(Key::Enter)]), Some(1));
        assert_eq!(cut(&[commit(), key(Key::S)]), Some(1));
        assert_eq!(cut(&[key(Key::A), text("a"), key(Key::B), text("b")]), None);
        assert_eq!(cut(&[key(Key::A), text("a"), key(Key::Enter)]), Some(2));

        let ctx = Context::default();
        ctx.add_plugin(Order { views: HashMap::new(), active: true });
        let mut seen = vec![];
        for events in [vec![commit(), key(Key::Enter)], vec![], vec![]] {
            let mut out = ctx.run_ui(RawInput { events, ..Default::default() }, |ui| seen.push(ui.input(|i| i.events.clone())));
            out.textures_delta.clear();
        }
        assert_eq!(seen, [vec![commit()], vec![key(Key::Enter)], vec![]]);

        // đang gõ dở mà bấm chuột: chữ vào ô trước, cú bấm sau
        let click = |pressed| Event::PointerButton { pos: egui::pos2(5.0, 5.0), button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        let mut seen = vec![];
        for events in [vec![], vec![click(true)], vec![click(false), key(Key::F24), commit()], vec![], vec![], vec![], vec![]] {
            let mut out = ctx.run_ui(RawInput { events, ..Default::default() }, |ui| {
                seen.push(ui.input(|i| i.events.clone()));
                let r = ui.max_rect();
                ui.output_mut(|o| o.ime = Some(egui::output::IMEOutput { purpose: egui::IMEPurpose::Normal, rect: r, cursor_rect: r, should_interrupt_composition: false }));
            });
            out.textures_delta.clear();
            std::thread::sleep(GRACE);
        }
        assert_eq!(seen, [vec![], vec![], vec![commit()], vec![], vec![click(true)], vec![click(false)], vec![]]);
    }
}
