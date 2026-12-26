//! Bảng chip STM32 theo Device ID. Tên hiển thị giống ST-LINK Utility 4.1.0.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fpec {
    /// Khối flash kiểu F0/F1/F3: ghi theo nửa từ, option bytes ở 0x1FFFF800.
    V1,
    /// Dòng khác: nạp được qua probe-rs, chưa hỗ trợ option bytes.
    Other,
}

#[derive(Debug, Clone, Copy)]
pub struct Dev {
    pub id: u16,
    pub family: &'static str,
    /// Tiền tố tên chip để tra trong probe-rs.
    pub chips: &'static str,
    pub size_reg: u32,
    pub page: u32,
    pub ram: u32,
    pub fpec: Fpec,
    pub default_kb: u32,
}

const fn d(id: u16, family: &'static str, chips: &'static str, size_reg: u32, page: u32, ram: u32, fpec: Fpec, default_kb: u32) -> Dev {
    Dev { id, family, chips, size_reg, page, ram, fpec, default_kb }
}
const F0: u32 = 0x1fff_f7cc;
const F1: u32 = 0x1fff_f7e0;
const F4: u32 = 0x1fff_7a22;

pub const DEVICES: &[Dev] = &[
    d(0x440, "STM32F051x4/F051x6/F051x8/F030x8", "STM32F051", F0, 1024, 8192, Fpec::V1, 64),
    d(0x444, "STM32F030x4/F030x6", "STM32F030", F0, 1024, 4096, Fpec::V1, 32),
    d(0x445, "STM32F04xx", "STM32F042", F0, 1024, 6144, Fpec::V1, 32),
    d(0x448, "STM32F072xx/F078xx", "STM32F072", F0, 2048, 16384, Fpec::V1, 128),
    d(0x442, "STM32F091xB-xC/F098xC/F030xC", "STM32F091", F0, 2048, 32768, Fpec::V1, 256),
    d(0x412, "STM32F10xx Low-density", "STM32F103", F1, 1024, 10240, Fpec::V1, 32),
    d(0x410, "STM32F10xx Medium-density", "STM32F103", F1, 1024, 20480, Fpec::V1, 128),
    d(0x414, "STM32F10xx High-density", "STM32F103", F1, 2048, 65536, Fpec::V1, 512),
    d(0x418, "STM32F10xx Connectivity Line ", "STM32F107", F1, 2048, 65536, Fpec::V1, 256),
    d(0x420, "STM32F100xx Low/Medium-density", "STM32F100", F1, 1024, 8192, Fpec::V1, 128),
    d(0x430, "STM32F10xx XL-density", "STM32F103", F1, 2048, 98304, Fpec::Other, 1024),
    d(0x422, "STM32F30xx", "STM32F303", F0, 2048, 40960, Fpec::V1, 256),
    d(0x432, "STM32F37xx", "STM32F373", F0, 2048, 32768, Fpec::V1, 256),
    d(0x438, "STM32F334xx", "STM32F334", F0, 2048, 12288, Fpec::V1, 64),
    d(0x439, "STM32F302x8/F301xx", "STM32F301", F0, 2048, 16384, Fpec::V1, 64),
    d(0x446, "STM32F303xE", "STM32F303", F0, 2048, 65536, Fpec::V1, 512),
    d(0x411, "STM32F2xx", "STM32F207", F4, 0, 131072, Fpec::Other, 1024),
    d(0x413, "STM32F405xx/F407xx/F415xx/F417xx", "STM32F407", F4, 0, 131072, Fpec::Other, 1024),
    d(0x419, "STM32F42xxx/F43xxx", "STM32F429", F4, 0, 196608, Fpec::Other, 2048),
    d(0x421, "STM32F446xx", "STM32F446", F4, 0, 131072, Fpec::Other, 512),
    d(0x423, "STM32F401xB/C", "STM32F401", F4, 0, 65536, Fpec::Other, 256),
    d(0x431, "STM32F411xC/E", "STM32F411", F4, 0, 131072, Fpec::Other, 512),
    d(0x433, "STM32F401xD/E", "STM32F401", F4, 0, 98304, Fpec::Other, 512),
    d(0x417, "STM32L0xx 64k", "STM32L053", 0x1ff8_007c, 128, 8192, Fpec::Other, 64),
];

pub fn by_id(id: u16) -> Option<&'static Dev> {
    DEVICES.iter().find(|d| d.id == id)
}

/// Thanh ghi DBGMCU_IDCODE theo loại nhân.
pub fn idcode_addr(cpuid: u32) -> u32 {
    match (cpuid >> 4) & 0xfff {
        0xc20 | 0xc60 => 0x4001_5800,
        _ => 0xe004_2000,
    }
}

impl Dev {
    /// Thanh ghi DBGMCU_CR.
    pub fn dbg_cr(&self) -> u32 {
        match self.id {
            0x440 | 0x442 | 0x444 | 0x445 | 0x448 | 0x417 => 0x4001_5804,
            _ => 0xe004_2004,
        }
    }
    /// Các trang flash: (địa chỉ, kích thước).
    pub fn pages(&self, flash_kb: u32) -> Vec<(u32, u32)> {
        let total = flash_kb * 1024;
        let base = 0x0800_0000;
        if self.page > 0 {
            return (0..total / self.page).map(|i| (base + i * self.page, self.page)).collect();
        }
        // F2/F4: 4 x 16K, 64K, rồi 128K
        let mut v = vec![];
        let mut at = 0;
        while at < total {
            let s = match at % 0x10_0000 {
                0..0x1_0000 => 0x4000,
                0x1_0000 => 0x1_0000,
                _ => 0x2_0000,
            };
            v.push((base + at, s));
            at += s;
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn f0_pages() {
        let p = by_id(0x440).unwrap().pages(64);
        assert_eq!(p.len(), 64);
        assert_eq!(p[63], (0x0800_fc00, 1024));
    }
    #[test]
    fn f4_sectors() {
        let p = by_id(0x413).unwrap().pages(1024);
        assert_eq!(p.len(), 12);
        assert_eq!(p[4], (0x0801_0000, 0x1_0000));
        assert_eq!(p[11], (0x080e_0000, 0x2_0000));
    }
    #[test]
    fn ids_unique() {
        for (i, a) in DEVICES.iter().enumerate() {
            assert!(DEVICES[i + 1..].iter().all(|b| b.id != a.id), "trùng {:x}", a.id);
        }
    }
}
