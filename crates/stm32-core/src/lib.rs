//! Lõi dùng chung: nói chuyện với chip qua ST-LINK (probe-rs, hoặc driver riêng khi firmware cũ) hoặc chip ảo, đọc/ghi file, option bytes, DWARF.
pub mod device;
pub mod dwarf;
pub mod flash;
pub mod image;
pub mod real;
pub mod sim;
pub mod stlink_v2;
pub mod target;

pub use device::{Dev, DEVICES};
pub use image::Image;
pub use target::{connect, list_probes, ConnectCfg, Info, Link, Mode, ProbeInfo, ProgOpts, ResetKind, Stage, Target};
