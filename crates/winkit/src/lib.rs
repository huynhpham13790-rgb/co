//! Bộ control kiểu Windows vẽ bằng egui: đọc layout trích từ phần mềm gốc và vẽ đúng tọa độ.
pub mod assets;
pub mod dialog;
pub mod files;
pub mod form;
mod ime;
pub mod menu;
pub mod scroll;
pub mod skin;
mod wm;

pub use dialog::{message_box, modal, Answer, Buttons, MsgBox, MsgIcon};
pub use files::FileDialog;
pub use wm::flush_ime;
pub use form::{Ctl, Ev, Form};
pub use menu::{MenuItem, MenuState};
pub use skin::Skin;

use egui::{vec2, Vec2};

/// Chạy một cửa sổ chính theo kích thước vùng client của bản gốc.
pub fn run<A: eframe::App + 'static>(
    title: &str,
    app_id: &str,
    size: Vec2,
    min: Vec2,
    make: impl FnOnce(&eframe::CreationContext<'_>) -> A + 'static,
) -> eframe::Result {
    if files::child(app_id) {
        return Ok(());
    }
    window(title, app_id, size, min, None, make)
}

/// owner: cửa sổ mẹ ở tiến trình khác, chỉ dùng cho hộp chọn file.
pub(crate) fn window<A: eframe::App + 'static>(
    title: &str,
    app_id: &str,
    size: Vec2,
    min: Vec2,
    owner: Option<u32>,
    make: impl FnOnce(&eframe::CreationContext<'_>) -> A + 'static,
) -> eframe::Result {
    let mut vb = egui::ViewportBuilder::default()
        .with_title(title)
        .with_app_id(app_id)
        .with_inner_size(size)
        .with_min_inner_size(min);
    if owner.is_some() {
        vb = vb.with_window_type(egui::X11WindowType::Dialog).with_maximize_button(false).with_minimize_button(false);
    }
    if let Some(icon) = assets::window_icon(app_id) {
        vb = vb.with_icon(icon);
    }
    let mut opt = eframe::NativeOptions { viewport: vb, renderer: eframe::Renderer::Glow, ..Default::default() };
    // GNOME không vẽ khung cho cửa sổ Wayland; winit tự vẽ và trừ thanh tiêu đề vào vùng nội dung,
    // hộp thoại bị che mất hàng nút dưới cùng. Qua X11 thì khung và tiêu đề do desktop vẽ.
    if std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) {
        opt.event_loop_builder = Some(Box::new(|b| {
            winit::platform::x11::EventLoopBuilderExtX11::with_x11(b);
        }));
    }
    eframe::run_native(
        title,
        opt,
        Box::new(move |cc| {
            skin::install(&cc.egui_ctx);
            cc.egui_ctx.add_plugin(ime::Order::new());
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(RawWindowHandle::Xlib(h)) = cc.window_handle().map(|h| h.as_raw()) {
                wm::init(h.window as u32);
                if let Some(o) = owner.filter(|o| *o != 0) {
                    wm::own(h.window as u32, o);
                }
            }
            Ok(Box::new(make(cc)))
        }),
    )
}

/// Mở file/thư mục/địa chỉ web bằng chương trình mặc định.
pub fn open_external(what: &str) {
    let _ = std::process::Command::new("xdg-open").arg(what).spawn();
}

/// Giờ địa phương hiện tại: năm, tháng, ngày, giờ, phút, giây.
pub fn now() -> [i32; 6] {
    // SAFETY: time chấp nhận con trỏ null.
    local(unsafe { libc::time(std::ptr::null_mut()) })
}

/// Đổi giây từ 1970 ra giờ địa phương.
pub fn local(t: i64) -> [i32; 6] {
    // SAFETY: localtime_r chỉ ghi vào biến tm cục bộ.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm
    };
    [tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec]
}

pub fn v(x: f32, y: f32) -> Vec2 {
    vec2(x, y)
}
