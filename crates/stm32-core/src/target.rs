//! Giao diện chung cho chip thật và chip ảo.
use crate::{device, flash, image::Image, real, sim::Sim, Dev};
use anyhow::{bail, Context, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize, Default)]
pub enum Mode {
    #[default]
    Normal,
    HotPlug,
    UnderReset,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ResetKind {
    System,
    Core,
    Hardware,
}
#[derive(Clone, Debug)]
pub struct ConnectCfg {
    pub serial: Option<String>,
    pub mode: Mode,
    pub khz: u32,
    pub jtag: bool,
    /// Tên chip nếu đã biết (CoIDE), None thì tự nhận.
    pub chip: Option<String>,
}
impl Default for ConnectCfg {
    fn default() -> Self {
        ConnectCfg { serial: None, mode: Mode::Normal, khz: 4000, jtag: false, chip: None }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct ProbeInfo {
    pub serial: String,
    pub name: String,
    pub sim: bool,
}
pub const SIM_SERIAL: &str = "CHIP-AO";

#[derive(Clone, Debug)]
pub struct Info {
    pub probe: String,
    pub serial: String,
    pub voltage: Option<f32>,
    pub khz: u32,
    pub dev_id: u16,
    pub rev_id: u16,
    pub flash_kb: u32,
    pub dev: &'static Dev,
    pub sim: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Erase,
    Program,
    Verify,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct ProgOpts {
    pub skip_erase: bool,
    pub chip_erase: bool,
    pub verify: bool,
}
pub type Progress<'a> = &'a mut dyn FnMut(Stage, f32);

/// Các thao tác thô mà chip thật hoặc chip ảo phải có. Địa chỉ của read/write có thể lẻ.
pub trait Link: Send {
    fn read(&mut self, addr: u32, buf: &mut [u8]) -> Result<()>;
    fn write(&mut self, addr: u32, data: &[u8]) -> Result<()>;
    fn read32(&mut self, addr: u32) -> Result<u32>;
    fn write32(&mut self, addr: u32, v: u32) -> Result<()>;
    fn write16(&mut self, addr: u32, v: u16) -> Result<()>;
    fn halt(&mut self) -> Result<()>;
    fn run(&mut self) -> Result<()>;
    fn step(&mut self) -> Result<()>;
    fn halted(&mut self) -> Result<bool>;
    fn reset(&mut self, kind: ResetKind, halt: bool) -> Result<()>;
    /// 0–15 = R0–R15, 16 = xPSR, 17 = MSP, 18 = PSP
    fn reg(&mut self, n: u8) -> Result<u32>;
    fn set_reg(&mut self, n: u8, v: u32) -> Result<()>;
    /// Số breakpoint phần cứng.
    fn bp_slots(&mut self) -> Result<u32>;
    fn set_bp(&mut self, slot: usize, addr: Option<u32>) -> Result<()>;
    /// Ghi một khối vào flash đã xóa, mở khóa và bật PG.
    fn write_flash(&mut self, addr: u32, data: &[u8]) -> Result<()> {
        flash::write_halves(self, addr, data)
    }
    /// Ghi flash. Mặc định ghi qua thanh ghi FPEC.
    fn program(&mut self, img: &Image, o: ProgOpts, info: &Info, cb: Progress) -> Result<()> {
        flash::program(self, img, o, info, cb)
    }
    fn erase_all(&mut self, info: &Info) -> Result<()> {
        flash::mass_erase(self, info)
    }
    fn erase_page(&mut self, addr: u32, _size: u32, info: &Info) -> Result<()> {
        flash::page_erase(self, addr, info)
    }
}

/// Bật thêm bit trong một thanh ghi DBGMCU.
/// F0 và L0 bỏ qua lệnh ghi nếu DBGMCU chưa có clock trong RCC, mà không báo lỗi.
pub fn set_dbgmcu<L: Link + ?Sized>(l: &mut L, info: &Info, reg: u32, bits: u32) -> Result<()> {
    let clock = match info.dev_id {
        0x440 | 0x442 | 0x444 | 0x445 | 0x448 => Some(0x4002_1018),
        0x417 => Some(0x4002_1034),
        _ => None,
    };
    let old = clock.map(|c| l.read32(c)).transpose()?;
    if let (Some(c), Some(v)) = (clock, old) {
        l.write32(c, v | 1 << 22)?;
    }
    let v = l.read32(reg)?;
    l.write32(reg, v | bits)?;
    if let (Some(c), Some(v)) = (clock, old) {
        l.write32(c, v)?;
    }
    Ok(())
}

pub struct Target {
    pub link: Box<dyn Link>,
    pub info: Info,
}

/// Các ST-LINK đang cắm. Chip ảo chỉ có mặt khi bật (biến STM32_CHIP_AO=1 hoặc tham số --chip-ao).
pub fn list_probes() -> Vec<ProbeInfo> {
    let mut v = real::list();
    if std::env::var_os("STM32_CHIP_AO").is_some_and(|x| x == "1") {
        v.push(ProbeInfo { serial: SIM_SERIAL.into(), name: "Chip ảo STM32F051R8".into(), sim: true });
    }
    v
}

pub fn connect(cfg: &ConnectCfg) -> Result<Target> {
    connect_with(cfg, ResetKind::System)
}

/// Như connect, chọn được cách reset của chế độ Normal.
pub fn connect_with(cfg: &ConnectCfg, reset: ResetKind) -> Result<Target> {
    let probes = list_probes();
    let p = match &cfg.serial {
        Some(s) => probes.iter().find(|p| p.serial == *s),
        None => probes.first(),
    };
    let Some(p) = p else { bail!("No ST-LINK device detected on the USB") };
    if p.sim {
        return Ok(sim_target(Sim::stored(sim_file())));
    }
    real::connect_with(cfg, p, reset)
}

/// Nơi chip ảo cất nội dung flash.
fn sim_file() -> std::path::PathBuf {
    let home = || std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    std::env::var_os("STM32_TOOLS_DATA").map(Into::into).unwrap_or_else(|| std::env::var_os("XDG_DATA_HOME").map_or_else(|| home().join(".local/share"), Into::into).join("stm32-tools")).join("chip-ao.bin")
}

pub fn sim_target(s: Sim) -> Target {
    let dev = device::by_id(0x440).unwrap();
    Target {
        link: Box::new(s),
        info: Info { probe: "Chip ảo".into(), serial: SIM_SERIAL.into(), voltage: Some(2.9), khz: 4000, dev_id: 0x440, rev_id: 0x2000, flash_kb: 64, dev, sim: true },
    }
}

impl Target {
    pub fn rev_name(&self) -> String {
        match (self.info.dev_id, self.info.rev_id) {
            (0x440, 0x1000) => "Rev 1.0".into(),
            (0x440, 0x2000) => "Rev 2.0".into(),
            (0x410, 0x2003) => "Rev X".into(),
            (_, r) if r & 0xfff == 0 => format!("Rev {}.0", r >> 12),
            (_, r) => format!("0x{r:04X}"),
        }
    }
    pub fn read_vec(&mut self, addr: u32, len: usize) -> Result<Vec<u8>> {
        let mut v = vec![0; len];
        self.link.read(addr, &mut v)?;
        Ok(v)
    }
    pub fn is_flash(&self, addr: u32) -> bool {
        (0x0800_0000..0x0800_0000 + self.info.flash_kb * 1024).contains(&addr)
    }

    /// Nạp ảnh: phần thuộc flash thì ghi flash, phần thuộc RAM thì ghi thẳng.
    pub fn program(&mut self, img: &Image, o: ProgOpts, cb: Progress) -> Result<()> {
        let top = 0x0800_0000 + self.info.flash_kb * 1024;
        let (ram, fl): (Vec<_>, Vec<_>) = img.segs.iter().cloned().partition(|s| s.0 >= 0x2000_0000);
        if let Some(s) = fl.iter().find(|s| s.0 < 0x0800_0000) {
            bail!("The address 0x{:08X} is not in the flash memory!", s.0);
        }
        if fl.iter().any(|s| s.0 as u64 + s.1.len() as u64 > top as u64) {
            bail!("File size is bigger than the flash memory size.");
        }
        if !matches!(self.link.halted(), Ok(true)) {
            self.link.halt()?;
        }
        if !fl.is_empty() {
            let f = Image { segs: fl };
            self.link.program(&f, o, &self.info, cb)?;
            if o.verify {
                if let Some(a) = self.compare(&f, cb)? {
                    bail!("Programming error @ 0x{a:08X}!");
                }
            }
        }
        for (a, d) in ram {
            self.link.write(a, &d)?;
        }
        Ok(())
    }

    /// Địa chỉ đầu tiên khác nhau giữa chip và ảnh.
    pub fn compare(&mut self, img: &Image, cb: Progress) -> Result<Option<u32>> {
        let total = img.len().max(1);
        let mut done = 0;
        for (a, d) in &img.segs {
            for (i, c) in d.chunks(1024).enumerate() {
                let at = a + 1024 * i as u32;
                let got = self.read_vec(at, c.len())?;
                if let Some(k) = got.iter().zip(c).position(|(x, y)| x != y) {
                    return Ok(Some(at + k as u32));
                }
                done += c.len();
                cb(Stage::Verify, done as f32 / total as f32);
            }
        }
        Ok(None)
    }

    pub fn erase_all(&mut self) -> Result<()> {
        self.link.halt()?;
        self.link.erase_all(&self.info)
    }
    pub fn erase_page(&mut self, addr: u32, size: u32) -> Result<()> {
        self.link.halt()?;
        self.link.erase_page(addr, size, &self.info)
    }
    /// Sửa vài byte tại chỗ. Trong flash thì đọc trang, xóa rồi ghi lại cả trang.
    pub fn patch(&mut self, addr: u32, data: &[u8]) -> Result<()> {
        if !self.is_flash(addr) {
            return self.link.write(addr, data);
        }
        let end = addr as u64 + data.len() as u64;
        for (a, s) in self.info.dev.pages(self.info.flash_kb) {
            if end <= a as u64 || addr >= a + s {
                continue;
            }
            let mut p = self.read_vec(a, s as usize)?;
            let from = addr.max(a);
            let to = end.min(a as u64 + s as u64) as u32;
            p[(from - a) as usize..(to - a) as usize].copy_from_slice(&data[(from - addr) as usize..(to - addr) as usize]);
            self.program(&Image { segs: vec![(a, p)] }, ProgOpts { verify: true, ..Default::default() }, &mut |_, _| {})?;
        }
        Ok(())
    }
    /// Có trang flash nào trong các vùng (địa chỉ, độ dài) này đang bị khóa ghi không.
    pub fn write_protected(&mut self, zones: &[(u32, u32)]) -> Result<bool> {
        if self.info.dev.fpec != device::Fpec::V1 {
            return Ok(false);
        }
        let o = flash::read_options(&mut *self.link, &self.info)?;
        let hit = |a: u32, n: u32| zones.iter().any(|z| z.0 < a + n && z.0 as u64 + z.1 as u64 > a as u64);
        Ok(self.info.dev.pages(self.info.flash_kb).iter().enumerate().any(|(i, p)| o.locked(flash::wrp_group(self.info.dev_id, i)) && hit(p.0, p.1)))
    }
    /// Gỡ khóa ghi, làm f rồi khóa lại như cũ, kể cả khi f hỏng.
    pub fn without_wrp(&mut self, f: impl FnOnce(&mut Target)) -> Result<()> {
        let old = flash::read_options(&mut *self.link, &self.info)?;
        let open = flash::OptionBytes { wrp: [0xff; 4], ..old.clone() };
        if let Err(e) = flash::write_options(&mut *self.link, &self.info, &open) {
            // có thể đã xóa option bytes mà chưa ghi xong: để vậy thì lần reset sau chip tự khóa đọc
            let _ = flash::write_options(&mut *self.link, &self.info, &old);
            return Err(e.context("Could not disable the write protection!"));
        }
        f(self);
        let run = matches!(self.link.halted(), Ok(false));
        flash::write_options(&mut *self.link, &self.info, &old).context("Could not restore the write protection!")?;
        // ghi option bytes làm chip dừng ở Reset_Handler
        if run {
            self.link.reset(ResetKind::System, false)?;
        }
        Ok(())
    }
    /// None nếu flash trống, ngược lại là địa chỉ đầu tiên khác 0xFF.
    pub fn blank_check(&mut self) -> Result<Option<u32>> {
        let v = self.read_vec(0x0800_0000, self.info.flash_kb as usize * 1024)?;
        Ok(v.iter().position(|&b| b != 0xff).map(|i| 0x0800_0000 + i as u32))
    }
}
