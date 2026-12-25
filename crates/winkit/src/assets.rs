//! Icon và dữ liệu trích từ bộ cài gốc, do stm32-setup đặt ở máy người dùng.
//! Repo không chứa các file này; thiếu thì chương trình vẫn chạy, chỉ không có icon.
use std::{collections::HashMap, path::PathBuf, sync::Arc};

/// Thư mục dữ liệu: biến STM32_TOOLS_DATA, mặc định ~/.local/share/stm32-tools.
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("STM32_TOOLS_DATA") {
        return d.into();
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"));
    base.join("stm32-tools")
}

/// Thư mục cấu hình: ~/.config/stm32-tools.
pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config"));
    base.join("stm32-tools")
}

pub fn load_config<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    std::fs::read_to_string(config_dir().join(name)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn save_config<T: serde::Serialize>(name: &str, v: &T) {
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(s) = serde_json::to_string_pretty(v) {
        let _ = std::fs::write(dir.join(name), s);
    }
}

fn decode(rel: &str) -> Option<image::RgbaImage> {
    let base = data_dir().join("icons");
    for ext in ["gif", "png", "bmp", "ico"] {
        if let Ok(b) = std::fs::read(base.join(format!("{rel}.{ext}"))) {
            if let Ok(i) = image::load_from_memory(&b) {
                return Some(i.to_rgba8());
            }
        }
    }
    None
}

pub fn window_icon(app: &str) -> Option<egui::IconData> {
    let i = decode(&format!("{app}/app"))?;
    Some(egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() })
}

#[derive(Default, Clone)]
struct Cache(Arc<egui::mutex::Mutex<HashMap<String, Option<egui::TextureHandle>>>>);

/// Texture của icon rel (ví dụ "hercules/BitBtn1"), None nếu chưa chạy stm32-setup.
pub fn icon(ctx: &egui::Context, rel: &str) -> Option<egui::TextureHandle> {
    icon_px(ctx, rel, 0)
}

/// Như icon nhưng thu ảnh về px điểm (0 = giữ nguyên cỡ).
pub fn icon_px(ctx: &egui::Context, rel: &str, px: u32) -> Option<egui::TextureHandle> {
    let cache = ctx.data_mut(|d| d.get_temp_mut_or_default::<Cache>(egui::Id::NULL).clone());
    let key = format!("{rel}@{px}");
    if let Some(t) = cache.0.lock().get(&key) {
        return t.clone();
    }
    let tex = decode(rel).map(|mut i| {
        if px > 0 && i.width() > px {
            i = image::imageops::resize(&i, px, px * i.height() / i.width(), image::imageops::FilterType::CatmullRom);
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw());
        ctx.load_texture(&key, img, egui::TextureOptions::NEAREST)
    });
    cache.0.lock().insert(key, tex.clone());
    tex
}
