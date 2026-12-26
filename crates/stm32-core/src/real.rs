//! Chip thật qua ST-LINK, dùng probe-rs.
use crate::{device, image::Image, stlink_v2, target::*, Dev, Link};
use anyhow::{anyhow, bail, Context, Result};
use probe_rs::{
    config::{Registry, TargetSelector},
    flashing::{self, DownloadOptions, FlashProgress, ProgressEvent, ProgressOperation},
    probe::{list::Lister, DebugProbeInfo, WireProtocol},
    MemoryInterface, Permissions, RegisterId, Session,
};
use std::time::Duration;

const T: Duration = Duration::from_millis(500);

fn probes() -> Vec<DebugProbeInfo> {
    Lister::new().list_all().into_iter().filter(|p| p.vendor_id == 0x0483).collect()
}

pub fn is_stlink(pid: u16) -> bool {
    matches!(pid, 0x3748 | 0x374a | 0x374b | 0x3742 | 0x3752 | 0x374e | 0x374f | 0x3753 | 0x3754 | 0x3757)
}

/// Số sê-ri như ST-LINK Utility hiện. ST-LINK/V2 cất 12 byte thô, đời sau cất sẵn 24 chữ số.
pub fn serial_text(raw: &str) -> String {
    if raw.chars().count() >= 24 {
        return raw.into();
    }
    raw.chars().map(|c| format!("{:02X}", c as u32)).collect()
}

/// probe-rs đổi số sê-ri thô ra hex theo UTF-8, đưa về đúng dạng của ST.
fn serial_of(p: &DebugProbeInfo) -> String {
    let s = p.serial_number.clone().unwrap_or_default();
    let raw = (0..s.len() / 2).map(|i| s.get(2 * i..2 * i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect::<Option<Vec<_>>>().and_then(|b| String::from_utf8(b).ok());
    match raw {
        Some(r) if r.chars().count() <= 12 => serial_text(&r),
        _ => s,
    }
}

pub fn list() -> Vec<ProbeInfo> {
    probes().iter().map(|p| ProbeInfo { serial: serial_of(p), name: p.identifier.clone(), sim: false }).collect()
}

struct Opened {
    s: Session,
    khz: u32,
    volt: Option<f32>,
    name: String,
}

fn open(cfg: &ConnectCfg, serial: &str, chip: &str) -> Result<Opened> {
    let info = probes().into_iter().find(|p| serial_of(p) == serial).ok_or_else(|| anyhow!("No ST-LINK device detected on the USB"))?;
    let mut p = info.open().context("ST-Link device USB connection failure")?;
    p.select_protocol(if cfg.jtag { WireProtocol::Jtag } else { WireProtocol::Swd })?;
    let khz = p.set_speed(cfg.khz).unwrap_or_else(|_| p.speed_khz());
    let volt = p.get_target_voltage().ok().flatten();
    let perm = Permissions::default().allow_erase_all();
    let sel = TargetSelector::Unspecified(chip.into());
    let s = if cfg.mode == Mode::UnderReset { p.attach_under_reset(sel, perm)? } else { p.attach(sel, perm)? };
    Ok(Opened { s, khz, volt, name: info.identifier.clone() })
}

/// Tên chip trong kho của probe-rs khớp tiền tố và dung lượng flash.
fn chip_name(dev: &Dev, kb: u32) -> Result<String> {
    let reg = Registry::from_builtin_families();
    let mut names = reg.search_chips(dev.chips);
    names.sort();
    let size = |n: &str| -> u32 {
        reg.get_target_by_name(n)
            .map(|t| t.memory_map.iter().filter_map(|m| m.as_nvm_region()).filter(|r| r.range.start == 0x0800_0000).map(|r| ((r.range.end - r.range.start) / 1024) as u32).max().unwrap_or(0))
            .unwrap_or(0)
    };
    names.iter().find(|n| size(n) == kb).or_else(|| names.iter().find(|n| size(n) >= kb)).or(names.first()).cloned().context("Unknown device")
}

pub fn connect(cfg: &ConnectCfg, p: &ProbeInfo) -> Result<Target> {
    connect_with(cfg, p, ResetKind::System)
}
pub fn connect_with(cfg: &ConnectCfg, p: &ProbeInfo, reset: ResetKind) -> Result<Target> {
    let ver = stlink_v2::version(&p.serial).context("ST-Link device USB connection failure")?;
    if ver.is_some_and(|v| v.old()) {
        return stlink_v2::connect_with(cfg, p, reset);
    }
    // Lần một: gắn như chip Cortex-M chung để đọc mã chip.
    let mut first = None;
    let mut err = None;
    for core in ["Cortex-M0", "Cortex-M3", "Cortex-M4"] {
        match open(cfg, &p.serial, core) {
            Ok(o) => {
                first = Some(o);
                break;
            }
            Err(e) => err = Some(e),
        }
    }
    let Some(mut o) = first else {
        return Err(err.unwrap().context("Can not connect to target!"));
    };
    let (dev_id, rev_id, kb) = {
        let mut c = o.s.core(0)?;
        let cpuid = c.read_word_32(0xe000_ed00)?;
        let id = c.read_word_32(device::idcode_addr(cpuid) as u64)?;
        let dev_id = (id & 0xfff) as u16;
        let dev = device::by_id(dev_id).ok_or_else(|| anyhow!("Unknown device ID! (0x{dev_id:03X})"))?;
        let mut b = [0u8; 2];
        c.read_8(dev.size_reg as u64, &mut b)?;
        let kb = u16::from_le_bytes(b) as u32;
        (dev_id, (id >> 16) as u16, if kb == 0 || kb == 0xffff { dev.default_kb } else { kb })
    };
    drop(o);
    let dev = device::by_id(dev_id).unwrap();
    let mut o = open(cfg, &p.serial, &chip_name(dev, kb)?).context("Can not connect to target!")?;
    if cfg.mode == Mode::UnderReset {
        o.s.core(0)?.halt(T)?;
    }
    let info = Info { probe: ver.map_or(o.name.clone(), |v| v.to_string()), serial: p.serial.clone(), voltage: o.volt, khz: o.khz, dev_id, rev_id, flash_kb: kb, dev, sim: false };
    let mut l = Real { s: o.s, bps: [None; 8] };
    if cfg.mode == Mode::Normal {
        l.reset(reset, true)?;
    }
    Ok(Target { link: Box::new(l), info })
}

struct Real {
    s: Session,
    bps: [Option<u32>; 8],
}

impl Real {
    /// Kéo chân NRST xuống rồi thả, nhân dừng ngay sau reset.
    fn pulse_nrst(&mut self) -> Result<()> {
        const DEMCR: u32 = 0xe000_edfc;
        const NRST: u32 = 1 << 7;
        let old = self.read32(DEMCR)?;
        self.write32(DEMCR, old | 1)?;
        self.s.get_arm_interface()?.swj_pins(0, NRST, 0)?;
        std::thread::sleep(Duration::from_millis(20));
        self.s.get_arm_interface()?.swj_pins(NRST, NRST, 0)?;
        std::thread::sleep(Duration::from_millis(10));
        self.write32(DEMCR, old)
    }
}

fn reg_id(n: u8) -> RegisterId {
    RegisterId(n as u16)
}

impl Link for Real {
    fn read(&mut self, addr: u32, buf: &mut [u8]) -> Result<()> {
        self.s.core(0)?.read(addr as u64, buf).with_context(|| format!("Failed to read memory @{addr:08X}!"))
    }
    fn write(&mut self, addr: u32, data: &[u8]) -> Result<()> {
        self.s.core(0)?.write(addr as u64, data).with_context(|| format!("Failed to write memory @{addr:08X}!"))
    }
    fn read32(&mut self, addr: u32) -> Result<u32> {
        self.s.core(0)?.read_word_32(addr as u64).with_context(|| format!("Failed to read memory @{addr:08X}!"))
    }
    fn write32(&mut self, addr: u32, v: u32) -> Result<()> {
        self.s.core(0)?.write_word_32(addr as u64, v).with_context(|| format!("Failed to write memory @{addr:08X}!"))
    }
    fn write16(&mut self, addr: u32, v: u16) -> Result<()> {
        self.s.core(0)?.write_word_16(addr as u64, v).with_context(|| format!("Failed to write memory @{addr:08X}!"))
    }
    fn halt(&mut self) -> Result<()> {
        self.s.core(0)?.halt(T).context("Can't halt the core")?;
        Ok(())
    }
    fn run(&mut self) -> Result<()> {
        Ok(self.s.core(0)?.run()?)
    }
    fn step(&mut self) -> Result<()> {
        self.s.core(0)?.step()?;
        Ok(())
    }
    fn halted(&mut self) -> Result<bool> {
        Ok(self.s.core(0)?.core_halted()?)
    }
    fn reset(&mut self, kind: ResetKind, halt: bool) -> Result<()> {
        // sau xung NRST vẫn reset bằng phần mềm, để probe-rs biết trạng thái mới của nhân
        if kind == ResetKind::Hardware {
            self.pulse_nrst().context("Can't reset the core")?;
        }
        let mut c = self.s.core(0)?;
        if halt {
            c.reset_and_halt(T).context("Can't reset the core")?;
        } else {
            c.reset().context("Can't reset the core")?;
        }
        Ok(())
    }
    fn reg(&mut self, n: u8) -> Result<u32> {
        Ok(self.s.core(0)?.read_core_reg::<u32>(reg_id(n))?)
    }
    fn set_reg(&mut self, n: u8, v: u32) -> Result<()> {
        Ok(self.s.core(0)?.write_core_reg(reg_id(n), v)?)
    }
    fn bp_slots(&mut self) -> Result<u32> {
        Ok(self.s.core(0)?.available_breakpoint_units()?)
    }
    fn set_bp(&mut self, slot: usize, addr: Option<u32>) -> Result<()> {
        let old = *self.bps.get(slot).ok_or_else(|| anyhow!("hết breakpoint phần cứng"))?;
        let mut c = self.s.core(0)?;
        match (addr, old) {
            (Some(a), _) => c.set_hw_breakpoint_unit(slot, a as u64)?,
            (None, Some(a)) => c.clear_hw_breakpoint(a as u64)?,
            _ => {}
        }
        self.bps[slot] = addr;
        Ok(())
    }

    fn program(&mut self, img: &Image, o: ProgOpts, _info: &Info, cb: Progress) -> Result<()> {
        let mut loader = self.s.target().flash_loader();
        for (a, d) in &img.segs {
            loader.add_data(*a as u64, d)?;
        }
        let mut total = [1u64; 2];
        let mut done = [0u64; 2];
        let slot = |op: &ProgressOperation| match op {
            ProgressOperation::Erase => Some((0, Stage::Erase)),
            ProgressOperation::Program => Some((1, Stage::Program)),
            _ => None,
        };
        let mut opt = DownloadOptions::new();
        opt.skip_erase = o.skip_erase;
        opt.do_chip_erase = o.chip_erase;
        opt.keep_unwritten_bytes = false;
        opt.progress = FlashProgress::new(|e| match e {
            ProgressEvent::AddProgressBar { operation, total: Some(t) } => {
                if let Some((i, _)) = slot(&operation) {
                    total[i] = t.max(1);
                }
            }
            ProgressEvent::Progress { operation, size, .. } => {
                if let Some((i, st)) = slot(&operation) {
                    done[i] += size;
                    cb(st, (done[i] as f32 / total[i] as f32).min(1.0));
                }
            }
            _ => {}
        });
        loader.commit(&mut self.s, opt).context("Flash programming error")?;
        Ok(())
    }
    fn erase_all(&mut self, _info: &Info) -> Result<()> {
        flashing::erase_all(&mut self.s, &mut FlashProgress::empty(), false).context("Error occured during flash mass erase!")
    }
    fn erase_page(&mut self, addr: u32, size: u32, _info: &Info) -> Result<()> {
        flashing::erase(&mut self.s, &mut FlashProgress::empty(), addr as u64, addr as u64 + size as u64, false).context("Error occured during erase operation!")
    }
}

/// Kiểm tra mọi chip trong bảng đều tra được trong probe-rs.
pub fn check_names() -> Result<()> {
    for d in device::DEVICES {
        if chip_name(d, d.default_kb).is_err() {
            bail!("probe-rs không có chip {}", d.chips);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn serial_numbers_like_st() {
        // 12 byte thô, có byte ngoài ASCII
        assert_eq!(super::serial_text("A\u{ff}b\u{6}CD\u{82}EF%\u{7}h"), "41FF62064344824546250768");
        assert_eq!(super::serial_text("066DFF535550755187121723"), "066DFF535550755187121723");
    }
    #[test]
    fn every_device_has_flash_algorithm() {
        super::check_names().unwrap();
        let f0 = crate::device::by_id(0x440).unwrap();
        assert!(super::chip_name(f0, 64).unwrap().starts_with("STM32F051"));
    }
}
