//! Bộ control kiểu Windows vẽ bằng egui: đọc layout trích từ phần mềm gốc và vẽ đúng tọa độ.
pub mod assets;
pub mod dialog;
pub mod form;
pub mod menu;
pub mod skin;

pub use dialog::{message_box, modal, Answer, Buttons, MsgBox, MsgIcon};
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
    let mut vb = egui::ViewportBuilder::default()
        .with_title(title)
        .with_app_id(app_id)
        .with_inner_size(size)
        .with_min_inner_size(min);
    if let Some(icon) = assets::window_icon(app_id) {
        vb = vb.with_icon(icon);
    }
    let opt = eframe::NativeOptions { viewport: vb, renderer: eframe::Renderer::Glow, ..Default::default() };
    eframe::run_native(
        title,
        opt,
        Box::new(move |cc| {
            skin::install(&cc.egui_ctx);
            Ok(Box::new(make(cc)))
        }),
    )
}

/// Mở file/thư mục/địa chỉ web bằng chương trình mặc định.
pub fn open_external(what: &str) {
    let _ = std::process::Command::new("xdg-open").arg(what).spawn();
}

pub fn v(x: f32, y: f32) -> Vec2 {
    vec2(x, y)
}
