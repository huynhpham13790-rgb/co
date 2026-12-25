//! Việc với trình quản lý cửa sổ X11 mà egui không có: gắn hộp thoại vào cửa sổ mẹ như trên Windows.
use std::sync::Mutex;
use x11rb::{
    protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, KeyButMask, KeyPressEvent, PropMode, KEY_PRESS_EVENT, KEY_RELEASE_EVENT},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

struct Wm {
    c: RustConnection,
    root: u32,
    /// Cửa sổ của chương trình theo thứ tự mở; cái đầu là cửa sổ chính.
    known: Vec<u32>,
}
static WM: Mutex<Option<Wm>> = Mutex::new(None);

/// Gọi một lần khi cửa sổ chính vừa tạo.
pub fn init(main: u32) {
    let Ok((c, n)) = x11rb::connect(None) else { return };
    let root = x11rb::connection::Connection::setup(&c).roots[n].root;
    let w = Wm { c, root, known: vec![main] };
    w.no_ping(main);
    *WM.lock().unwrap() = Some(w);
}

/// Đặt cửa sổ vừa tạo thuộc về cửa sổ của tiến trình khác, trước khi nó hiện ra.
pub fn own(win: u32, owner: u32) {
    if let Some(w) = WM.lock().unwrap().as_ref() {
        let _ = w.c.change_property32(PropMode::REPLACE, win, AtomEnum::WM_TRANSIENT_FOR, AtomEnum::WINDOW, &[owner]);
        let _ = w.c.sync();
    }
}

/// Cửa sổ mở sau cùng còn đang hiện, 0 nếu không chạy trên X11.
pub fn top() -> u32 {
    let g = WM.lock().unwrap();
    let Some(w) = g.as_ref() else { return 0 };
    let list = w.words(w.root, "_NET_CLIENT_LIST").unwrap_or_default();
    w.known.iter().rev().find(|x| list.contains(x)).or(w.known.first()).copied().unwrap_or(0)
}

/// Gắn các hộp thoại vừa hiện vào cửa sổ mở trước nó. false nghĩa là còn phải gọi lại,
/// vì n cửa sổ của chương trình chưa hiện đủ.
pub fn adopt(n: usize) -> bool {
    let mut g = WM.lock().unwrap();
    let Some(w) = g.as_mut() else { return true };
    let Some(list) = w.words(w.root, "_NET_CLIENT_LIST") else { return true };
    w.known = w.known.iter().enumerate().filter(|(i, x)| *i == 0 || list.contains(x)).map(|x| *x.1).collect();
    for x in list {
        if w.known.contains(&x) || w.words(x, "_NET_WM_PID") != Some(vec![std::process::id()]) {
            continue;
        }
        let _ = w.c.change_property32(PropMode::REPLACE, x, AtomEnum::WM_TRANSIENT_FOR, AtomEnum::WINDOW, &[*w.known.last().unwrap()]);
        if let Some(a) = w.atom("_MOTIF_WM_HINTS") {
            // chỉ cho dời và đóng, không có nút thu nhỏ, phóng to
            let _ = w.c.change_property32(PropMode::REPLACE, x, a, a, &[3, 4 | 32, 1, 0, 0]);
        }
        w.no_ping(x);
        w.focus(x);
        w.known.push(x);
    }
    w.known.len() >= n
}

/// Mã phím F24, phím không bàn phím nào có.
const F24: u8 = 202;

/// Báo bộ gõ chốt chữ đang gõ dở. Bộ gõ X11 tự vẽ chữ đó và chương trình không thấy, cũng không có
/// lệnh nào để chốt; nhưng gặp một phím lạ thì bộ gõ nhả chữ ra. Chữ tới sau vài mili giây.
pub fn flush_ime() {
    let g = WM.lock().unwrap();
    let Some(w) = g.as_ref() else { return };
    let Some(win) = w.c.get_input_focus().ok().and_then(|r| r.reply().ok()).map(|r| r.focus).filter(|x| w.known.contains(x)) else { return };
    for (kind, mask) in [(KEY_PRESS_EVENT, EventMask::KEY_PRESS), (KEY_RELEASE_EVENT, EventMask::KEY_RELEASE)] {
        let e = KeyPressEvent { response_type: kind, detail: F24, sequence: 0, time: 0, root: w.root, event: win, child: 0, root_x: 0, root_y: 0, event_x: 0, event_y: 0, state: KeyButMask::default(), same_screen: true };
        let _ = w.c.send_event(false, win, mask, e);
    }
    let _ = w.c.sync();
}

impl Wm {
    fn atom(&self, n: &str) -> Option<u32> {
        Some(self.c.intern_atom(false, n.as_bytes()).ok()?.reply().ok()?.atom)
    }
    fn words(&self, win: u32, prop: &str) -> Option<Vec<u32>> {
        let r = self.c.get_property(false, win, self.atom(prop)?, AtomEnum::ANY, 0, 4096).ok()?.reply().ok()?;
        let v = r.value32()?.collect();
        Some(v)
    }
    fn focus(&self, win: u32) {
        let Some(a) = self.atom("_NET_ACTIVE_WINDOW") else { return };
        let e = ClientMessageEvent::new(32, win, a, [2, 0, 0, 0, 0]);
        let _ = self.c.send_event(false, self.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, e);
    }
    /// Hộp chọn file làm giao diện đứng chờ, giống hộp thoại modal. Không nhận _NET_WM_PING
    /// thì GNOME không tưởng nhầm là chương trình bị treo.
    fn no_ping(&self, win: u32) {
        let (Some(p), Some(ping)) = (self.atom("WM_PROTOCOLS"), self.atom("_NET_WM_PING")) else { return };
        let Some(v) = self.words(win, "WM_PROTOCOLS") else { return };
        let v: Vec<u32> = v.into_iter().filter(|a| *a != ping).collect();
        let _ = self.c.change_property32(PropMode::REPLACE, win, p, AtomEnum::ATOM, &v);
        let _ = self.c.sync();
    }
}
