//! Flash và option bytes của STM32F0/F1/F3 qua thanh ghi FPEC (RM0091 chương 3 và 4).
//! Dùng chung cho chip thật và chip ảo.
use crate::{device::Fpec, image::Image, target::*, Link};
use anyhow::{bail, Context, Result};

/// Khối thanh ghi FLASH.
pub const REGS: u32 = 0x4002_2000;
const KEYR: u32 = 0x4002_2004;
const OPTKEYR: u32 = 0x4002_2008;
const SR: u32 = 0x4002_200c;
const CR: u32 = 0x4002_2010;
const AR: u32 = 0x4002_2014;
const OBR: u32 = 0x4002_201c;
const KEY1: u32 = 0x4567_0123;
const KEY2: u32 = 0xcdef_89ab;
pub const OB_BASE: u32 = 0x1fff_f800;

const PG: u32 = 1;
const PER: u32 = 2;
const MER: u32 = 4;
const OPTPG: u32 = 0x10;
const OPTER: u32 = 0x20;
const STRT: u32 = 0x40;
const LOCK: u32 = 0x80;
const OPTWRE: u32 = 0x200;
const OBL_LAUNCH: u32 = 0x2000;

fn check(info: &Info) -> Result<()> {
    if info.dev.fpec != Fpec::V1 {
        bail!("Dòng chip {} chưa hỗ trợ thao tác này", info.dev.family);
    }
    Ok(())
}
pub fn wait<L: Link + ?Sized>(l: &mut L) -> Result<()> {
    let t = std::time::Instant::now();
    loop {
        let sr = l.read32(SR)?;
        if sr & 1 == 0 {
            l.write32(SR, 0x34)?;
            if sr & 0x10 != 0 {
                bail!("Some flash pages are write protected!");
            }
            if sr & 0x04 != 0 {
                bail!("Flash programming error");
            }
            return Ok(());
        }
        if t.elapsed().as_secs() > 10 {
            bail!("Timeout during flash programming");
        }
    }
}
fn unlock<L: Link + ?Sized>(l: &mut L) -> Result<()> {
    if l.read32(CR)? & LOCK != 0 {
        l.write32(KEYR, KEY1)?;
        l.write32(KEYR, KEY2)?;
        if l.read32(CR)? & LOCK != 0 {
            bail!("Không mở khóa được flash");
        }
    }
    Ok(())
}
/// Watchdog không được đếm khi nhân đang dừng, nếu không nó reset chip giữa lúc nạp.
fn freeze_watchdogs<L: Link + ?Sized>(l: &mut L, info: &Info) -> Result<()> {
    let (reg, bits) = match info.dev.dbg_cr() {
        cr @ 0x4001_5804 => (cr + 4, 3 << 11),
        cr if is_f1(info.dev_id) => (cr, 3 << 8),
        cr => (cr + 4, 3 << 11),
    };
    set_dbgmcu(l, info, reg, bits)
}
fn lock<L: Link + ?Sized>(l: &mut L) -> Result<()> {
    l.write32(CR, LOCK)
}

pub fn mass_erase<L: Link + ?Sized>(l: &mut L, info: &Info) -> Result<()> {
    check(info)?;
    freeze_watchdogs(l, info)?;
    unlock(l)?;
    l.write32(CR, MER)?;
    l.write32(CR, MER | STRT)?;
    let r = wait(l);
    lock(l)?;
    r
}

pub fn page_erase<L: Link + ?Sized>(l: &mut L, addr: u32, info: &Info) -> Result<()> {
    check(info)?;
    freeze_watchdogs(l, info)?;
    unlock(l)?;
    l.write32(CR, PER)?;
    l.write32(AR, addr)?;
    l.write32(CR, PER | STRT)?;
    let r = wait(l);
    lock(l)?;
    r
}

pub fn program<L: Link + ?Sized>(l: &mut L, img: &Image, o: ProgOpts, info: &Info, cb: Progress) -> Result<()> {
    check(info)?;
    freeze_watchdogs(l, info)?;
    if o.chip_erase {
        mass_erase(l, info)?;
    } else if !o.skip_erase {
        let hit: Vec<_> = info.dev.pages(info.flash_kb).into_iter().filter(|(a, s)| img.segs.iter().any(|g| g.0 < a + s && g.0 + g.1.len() as u32 > *a)).collect();
        for (i, (a, _)) in hit.iter().enumerate() {
            page_erase(l, *a, info)?;
            cb(Stage::Erase, (i + 1) as f32 / hit.len() as f32);
        }
    }
    unlock(l)?;
    l.write32(CR, PG)?;
    let total = img.len().max(1);
    let mut done = 0;
    for (a, d) in &img.segs {
        // ghi theo nửa từ: byte lẻ ở đầu/cuối được ghép với 0xFF
        let (mut at, mut buf) = (*a, d.clone());
        if at % 2 == 1 {
            at -= 1;
            buf.insert(0, 0xff);
        }
        if buf.len() % 2 == 1 {
            buf.push(0xff);
        }
        for (i, b) in buf.chunks(2048).enumerate() {
            if let Err(e) = l.write_flash(at + 2048 * i as u32, b) {
                lock(l)?;
                return Err(e);
            }
            cb(Stage::Program, (done + 2048 * i + b.len()).min(total) as f32 / total as f32);
        }
        done += d.len();
    }
    cb(Stage::Program, 1.0);
    lock(l)
}

/// Ghi một khối dài chẵn vào flash đã mở khóa và bật PG, từng nửa từ một.
pub fn write_halves<L: Link + ?Sized>(l: &mut L, addr: u32, data: &[u8]) -> Result<()> {
    for (i, h) in data.chunks_exact(2).enumerate() {
        let v = u16::from_le_bytes([h[0], h[1]]);
        let p = addr + 2 * i as u32;
        if v != 0xffff {
            l.write16(p, v)?;
            wait(l).with_context(|| format!("Programming error @: 0x{p:08X}"))?;
        }
    }
    Ok(())
}

/// Option bytes của F0/F1/F3.
#[derive(Clone, Debug, PartialEq)]
pub struct OptionBytes {
    pub rdp: u8,
    pub user: u8,
    pub data: [u8; 2],
    /// bit = 0 nghĩa là nhóm trang đó bị khóa ghi
    pub wrp: [u8; 4],
}

impl OptionBytes {
    pub fn level(&self, dev_id: u16) -> u8 {
        match self.rdp {
            0xaa if !is_f1(dev_id) => 0,
            0xa5 if is_f1(dev_id) => 0,
            0xcc if !is_f1(dev_id) => 2,
            _ => 1,
        }
    }
    /// Nhóm trang này có bị khóa ghi không.
    pub fn locked(&self, group: usize) -> bool {
        self.wrp[group / 8] >> (group % 8) & 1 == 0
    }
    pub fn set_level(&mut self, dev_id: u16, lvl: u8) {
        self.rdp = match (lvl, is_f1(dev_id)) {
            (0, true) => 0xa5,
            (0, false) => 0xaa,
            _ => 0x00,
        };
    }
}
pub fn is_f1(id: u16) -> bool {
    matches!(id, 0x410 | 0x412 | 0x414 | 0x418 | 0x420 | 0x428 | 0x430)
}
/// Số trang được một bit WRP bảo vệ, theo Device ID.
pub fn pages_per_wrp(id: u16) -> u32 {
    if matches!(id, 0x440 | 0x444 | 0x445 | 0x410 | 0x412 | 0x420) { 4 } else { 2 }
}
/// Bit WRP bảo vệ một trang. Dòng trên 128K: bit cuối bảo vệ mọi trang còn lại.
pub fn wrp_group(id: u16, page: usize) -> usize {
    (page / pages_per_wrp(id) as usize).min(31)
}

/// Mức chống đọc hiện hành của chip (0, 1 hoặc 2), đọc từ FLASH_OBR nên không cần đọc flash.
pub fn read_protection<L: Link + ?Sized>(l: &mut L, info: &Info) -> Result<u8> {
    if info.dev.fpec != Fpec::V1 {
        return Ok(0);
    }
    let v = l.read32(OBR)?;
    Ok(if is_f1(info.dev_id) { (v >> 1 & 1) as u8 } else { (v >> 1 & 3).min(2) as u8 })
}

pub fn read_options<L: Link + ?Sized>(l: &mut L, info: &Info) -> Result<OptionBytes> {
    check(info)?;
    let mut b = [0u8; 16];
    l.read(OB_BASE, &mut b)?;
    Ok(OptionBytes { rdp: b[0], user: b[2], data: [b[4], b[6]], wrp: [b[8], b[10], b[12], b[14]] })
}

/// Xóa rồi ghi lại toàn bộ option bytes, sau đó bắt chip nạp lại chúng.
pub fn write_options<L: Link + ?Sized>(l: &mut L, info: &Info, o: &OptionBytes) -> Result<()> {
    check(info)?;
    if o.rdp == 0xcc && !is_f1(info.dev_id) {
        bail!("Level 2 khóa chip vĩnh viễn nên bản Linux không cho phép ghi");
    }
    l.halt()?;
    freeze_watchdogs(l, info)?;
    // mức 1 về 0: phần cứng tự xóa sạch flash khi RDP đổi giá trị
    unlock(l)?;
    l.write32(OPTKEYR, KEY1)?;
    l.write32(OPTKEYR, KEY2)?;
    if l.read32(CR)? & OPTWRE == 0 {
        bail!("Could not set Option bytes!\nPlease reset the target and retry.");
    }
    l.write32(CR, OPTWRE | OPTER)?;
    l.write32(CR, OPTWRE | OPTER | STRT)?;
    wait(l)?;
    l.write32(CR, OPTWRE | OPTPG)?;
    let all = [o.rdp, o.user, o.data[0], o.data[1], o.wrp[0], o.wrp[1], o.wrp[2], o.wrp[3]];
    let n = match info.dev_id {
        0x444 | 0x445 => 5,
        0x440 => 6,
        _ => 8,
    };
    for (i, v) in all.iter().enumerate().take(n) {
        // phần cứng tự tính byte bù khi ghi nửa từ thấp
        l.write16(OB_BASE + 2 * i as u32, *v as u16 | (!*v as u16) << 8)?;
        wait(l)?;
    }
    if is_f1(info.dev_id) {
        lock(l)?;
        l.reset(ResetKind::System, true)
    } else {
        // OBL_LAUNCH reset chip nên lệnh ghi có thể báo lỗi mất kết nối
        let _ = l.write32(CR, OPTWRE | OBL_LAUNCH);
        std::thread::sleep(std::time::Duration::from_millis(20));
        l.reset(ResetKind::System, true)
    }
}
