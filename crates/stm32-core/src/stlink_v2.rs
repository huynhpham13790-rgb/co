//! Chip thật qua ST-LINK/V2 firmware cũ (J15 tới J25), nói thẳng giao thức USB của ST-LINK.
//! probe-rs chỉ nhận firmware từ J26. Xem ADR-007.
use crate::{device, flash, real, target::*, Link};
use anyhow::{anyhow, bail, Context, Result};
use nusb::{
    transfer::{Buffer, Bulk, In, Out},
    Endpoint, MaybeFuture,
};
use std::time::{Duration, Instant};

const DBG: u8 = 0xf2;

const CPUID: u32 = 0xe000_ed00;
const AIRCR: u32 = 0xe000_ed0c;
const DHCSR: u32 = 0xe000_edf0;
const DEMCR: u32 = 0xe000_edfc;
const FP_CTRL: u32 = 0xe000_2000;
const FP_COMP: u32 = 0xe000_2008;

const KEY: u32 = 0xa05f_0000;
const DEBUGEN: u32 = 1;
const HALT: u32 = 2;
const STEP: u32 = 4;
const MASKINTS: u32 = 8;
const S_HALT: u32 = 1 << 17;
const S_RESET_ST: u32 = 1 << 25;
const VC_RESET: u32 = 1;

const RAM: u32 = 0x2000_0000;
/// Ghi flash từng nửa từ, chạy trong RAM. r0 nguồn, r1 đích, r2 số nửa từ, r3 khối FLASH, r6 = 0xFFFF.
/// Dừng ở BKPT; r2 khác 0 nghĩa là có lỗi. Nguồn: docs/decisions/ADR-007-stlink-firmware-cu.md.
const LOADER: [u16; 15] = [0x8804, 0x42b4, 0xd006, 0x800c, 0x68dd, 0x07ef, 0xd1fc, 0x2714, 0x423d, 0xd103, 0x3002, 0x3102, 0x3a01, 0xd1f1, 0xbe00];
/// strh r1,[r0]; bkpt
const STRH: [u16; 2] = [0x8001, 0xbe00];
const LOADER_BUF: u32 = RAM + 0x40;
const LOADER_MAX: usize = 1024;
/// Thanh ghi khóa của IWDG, cùng chỗ trên F0/F1/F3. Ghi 0xAAAA để đếm lại từ đầu, vô hại nếu nó chưa chạy.
const IWDG_KR: u32 = 0x4000_3000;

const SWD_KHZ: [(u32, u16); 12] = [(4000, 0), (1800, 1), (1200, 2), (950, 3), (480, 7), (240, 15), (125, 31), (100, 40), (50, 79), (25, 158), (15, 265), (5, 798)];
const JTAG_KHZ: [(u32, u16); 7] = [(9000, 4), (4500, 8), (2250, 16), (1125, 32), (562, 64), (281, 128), (140, 256)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    pub v: u8,
    pub j: u8,
    pub s: u8,
    /// ST-LINK/V2-1 trên board Nucleo, Discovery đời mới: số cuối là của ổ đĩa ảo.
    pub m: bool,
}
impl Version {
    fn parse(b: &[u8], pid: u16) -> Self {
        let w = (b[0] as u16) << 8 | b[1] as u16;
        Version { v: (w >> 12) as u8, j: (w >> 6 & 63) as u8, s: (w & 63) as u8, m: !matches!(pid, 0x3744 | 0x3748) }
    }
    /// probe-rs không nhận bản này nhưng giao thức vẫn đủ để dùng.
    pub fn old(&self) -> bool {
        self.v == 2 && self.j < 26
    }
    /// Ngưỡng mà ST-LINK Utility 4.1.0 báo "Need Update".
    pub fn need_update(&self) -> bool {
        self.v == 2 && self.j < 22
    }
}
impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "V{}J{}{}{}", self.v, self.j, if self.m { 'M' } else { 'S' }, self.s)
    }
}

struct Usb {
    tx: Endpoint<Bulk, Out>,
    rx: Endpoint<Bulk, In>,
    khz: u32,
    /// Lệnh trước hỏng giữa chừng, câu trả lời của nó có thể tới muộn.
    dirty: bool,
}

/// Lỗi trạng thái ST-LINK trả về sau một lệnh.
fn status(s: u8) -> Result<()> {
    bail!(match s {
        0x80 => return Ok(()),
        0x81 | 0x04 => "No target connected",
        0x10 | 0x14 => "Target is busy (WAIT)",
        0x11..=0x13 | 0x0c | 0x0d => "Memory access error",
        0x15..=0x1b | 0x09 => "No target connected",
        s => bail!("ST-LINK error 0x{s:02X}"),
    })
}

impl Usb {
    /// None: đời V3, để probe-rs lo.
    fn open(serial: &str) -> Result<Option<(Self, Version)>> {
        let d = nusb::list_devices().wait()?.find(|d| d.vendor_id() == 0x0483 && real::is_stlink(d.product_id()) && d.serial_number().map(real::serial_text).unwrap_or_default() == serial).ok_or_else(|| anyhow!("No ST-LINK device detected on the USB"))?;
        if !matches!(d.product_id(), 0x3748 | 0x374a | 0x374b | 0x3742 | 0x3752) {
            return Ok(None);
        }
        let i = d.open().wait().and_then(|h| h.claim_interface(0).wait()).map_err(|e| match e.kind() {
            nusb::ErrorKind::Busy => anyhow!("ST-LINK already used"),
            _ => anyhow!(e),
        })?;
        let out = if d.product_id() == 0x3748 { 2 } else { 1 };
        // phiên trước bị ngắt giữa chừng cũng có thể để lại dữ liệu chưa đọc
        let mut u = Usb { tx: i.endpoint(out)?, rx: i.endpoint(0x81)?, khz: 4000, dirty: true };
        let v = Version::parse(&u.ask(&[0xf1], 6)?, d.product_id());
        Ok(Some((u, v)))
    }
    /// Khối 1 KB ở 5 kHz mất gần 3 giây nên thời gian chờ phải theo tần số.
    fn patience(&self) -> Duration {
        Duration::from_millis(1000 + 256 * 60 / self.khz as u64)
    }
    fn drain(&mut self, quiet: Duration) {
        while self.rx.transfer_blocking(Buffer::new(64), quiet).status.is_ok() {}
        self.dirty = false;
    }
    fn send(&mut self, d: &[u8]) -> Result<()> {
        let r = self.tx.transfer_blocking(d.to_vec().into(), self.patience()).status;
        self.dirty |= r.is_err();
        r.context("ST-LINK USB communication error")
    }
    fn recv(&mut self, n: usize) -> Result<Vec<u8>> {
        let c = self.rx.transfer_blocking(Buffer::new(n.next_multiple_of(64)), self.patience());
        self.dirty |= c.status.is_err() || c.actual_len < n;
        c.status.context("ST-LINK USB communication error")?;
        if c.actual_len < n {
            bail!("ST-LINK USB communication error");
        }
        let mut v = c.buffer.into_vec();
        v.truncate(n);
        Ok(v)
    }
    fn cmd(&mut self, c: &[u8]) -> Result<()> {
        if self.dirty {
            self.drain(Duration::from_millis(5));
        }
        let mut b = [0u8; 16];
        b[..c.len()].copy_from_slice(c);
        self.send(&b)
    }
    fn ask(&mut self, c: &[u8], n: usize) -> Result<Vec<u8>> {
        self.cmd(c)?;
        self.recv(n)
    }
    /// Lệnh debug có byte trạng thái đứng đầu. Chip bận thì thử lại.
    fn dbg(&mut self, c: &[u8], n: usize) -> Result<Vec<u8>> {
        let mut k = 0;
        loop {
            let r = self.ask(&[&[DBG], c].concat(), n)?;
            if matches!(r[0], 0x10 | 0x14) && k < 8 {
                std::thread::sleep(Duration::from_millis(1 << k));
                k += 1;
                continue;
            }
            return status(r[0]).map(|_| r);
        }
    }
    fn mem_cmd(op: u8, a: u32, n: usize) -> [u8; 8] {
        let a = a.to_le_bytes();
        [DBG, op, a[0], a[1], a[2], a[3], n as u8, (n >> 8) as u8]
    }
    fn read_mem(&mut self, word: bool, a: u32, n: usize) -> Result<Vec<u8>> {
        // đọc 1 byte thì ST-LINK trả về 2
        let mut v = self.retry(|u| u.ask(&Self::mem_cmd(if word { 0x07 } else { 0x0c }, a, n), n.max(2)))?;
        v.truncate(n);
        Ok(v)
    }
    fn write_mem(&mut self, word: bool, a: u32, d: &[u8]) -> Result<()> {
        self.retry(|u| {
            u.cmd(&Self::mem_cmd(if word { 0x08 } else { 0x0d }, a, d.len()))?;
            u.send(d)
        })
    }
    fn retry<T>(&mut self, mut f: impl FnMut(&mut Self) -> Result<T>) -> Result<T> {
        let mut k = 0;
        loop {
            let v = f(self)?;
            match self.ask(&[DBG, 0x3e], 12)?[0] {
                0x10 | 0x14 if k < 8 => {
                    std::thread::sleep(Duration::from_millis(1 << k));
                    k += 1;
                }
                s => return status(s).map(|_| v),
            }
        }
    }
    /// Thanh ghi hệ thống và debug của nhân.
    fn get(&mut self, a: u32) -> Result<u32> {
        let r = self.dbg(&[&[0x36], &a.to_le_bytes()[..]].concat(), 8)?;
        Ok(u32::from_le_bytes(r[4..8].try_into().unwrap()))
    }
    fn set(&mut self, a: u32, v: u32) -> Result<()> {
        self.dbg(&[&[0x35], &a.to_le_bytes()[..], &v.to_le_bytes()].concat(), 2).map(drop)
    }
    fn nrst(&mut self, how: u8) -> Result<()> {
        self.dbg(&[0x3c, how], 2).map(drop)
    }
    /// Đưa đầu nạp về trạng thái nghỉ, bất kể phiên trước để nó ở đâu.
    fn leave_modes(&mut self) -> Result<()> {
        match self.ask(&[0xf5], 2)?[0] {
            0 => self.cmd(&[0xf3, 0x07]),
            2 => self.cmd(&[DBG, 0x21]),
            3 => self.cmd(&[0xf4, 0x01]),
            _ => Ok(()),
        }
    }
}

/// Phiên bản firmware của một ST-LINK, None nếu là đời V3. Không đụng tới chip.
pub fn version(serial: &str) -> Result<Option<Version>> {
    Ok(Usb::open(serial)?.map(|u| u.1))
}

pub fn connect(cfg: &ConnectCfg, p: &ProbeInfo) -> Result<Target> {
    connect_with(cfg, p, ResetKind::System)
}
pub fn connect_with(cfg: &ConnectCfg, p: &ProbeInfo, reset: ResetKind) -> Result<Target> {
    let (mut u, ver) = Usb::open(&p.serial).transpose().context("No ST-LINK device detected on the USB")?.context("ST-Link device USB connection failure")?;
    if ver.j < 15 {
        bail!("Old ST-LINK firmware detected!\nPlease upgrade it from ST-LINK->'Firmware update' menu.");
    }
    u.leave_modes()?;
    let table: &[_] = if cfg.jtag { &JTAG_KHZ } else { &SWD_KHZ };
    let &(khz, div) = table.iter().find(|k| k.0 <= cfg.khz).unwrap_or(table.last().unwrap());
    // chỉnh tần số có từ J22 (SWD) và J24 (JTAG), bản cũ hơn giữ mặc định
    let _ = u.dbg(&[if cfg.jtag { 0x44 } else { 0x43 }, div as u8, (div >> 8) as u8], 2);
    u.khz = khz;
    let volt = u.ask(&[0xf7], 8).ok().and_then(|r| {
        let w = |i: usize| u32::from_le_bytes(r[i..i + 4].try_into().unwrap()) as f32;
        (w(0) > 0.0).then(|| 2.4 * w(4) / w(0))
    });
    let enter = [0x30, if cfg.jtag { 0xa4 } else { 0xa3 }];
    let under = cfg.mode == Mode::UnderReset;
    if under {
        // có bản firmware chỉ nhận lệnh này khi đã ở chế độ debug, nên gọi lại lần nữa bên dưới
        let _ = u.nrst(0);
    }
    let mut l = Old { u, enter, v7: false, bps: vec![] };
    let r = (|| -> Result<_> {
        l.u.dbg(&enter, 2)?;
        if under {
            l.u.nrst(0)?;
            l.u.set(DHCSR, KEY | DEBUGEN | HALT)?;
            l.catch_reset(true)?;
            l.u.nrst(1)?;
            l.wait_halt(Duration::from_millis(500))?;
            l.catch_reset(false)?;
        }
        let cpuid = l.u.get(CPUID)?;
        if cpuid == 0 || cpuid == u32::MAX {
            bail!("No target connected");
        }
        l.v7 = !matches!(cpuid >> 4 & 0xfff, 0xc20 | 0xc60);
        // HotPlug chỉ bật debug, không dừng chip
        if l.u.get(DHCSR)? & DEBUGEN == 0 {
            l.u.set(DHCSR, KEY | DEBUGEN)?;
        }
        let id = l.read32(device::idcode_addr(cpuid))?;
        let dev_id = (id & 0xfff) as u16;
        let dev = device::by_id(dev_id).ok_or_else(|| anyhow!("Unknown device ID! (0x{dev_id:03X})"))?;
        let mut b = [0; 2];
        l.read(dev.size_reg, &mut b)?;
        let kb = u16::from_le_bytes(b) as u32;
        let n = l.bp_slots()? as usize;
        l.bps = vec![None; n];
        l.arm()?;
        if cfg.mode == Mode::Normal {
            l.reset(reset, true)?;
        }
        let flash_kb = if kb == 0 || kb == 0xffff { dev.default_kb } else { kb };
        Ok(Info { probe: ver.to_string(), serial: p.serial.clone(), voltage: volt, khz, dev_id, rev_id: (id >> 16) as u16, flash_kb, dev, sim: false })
    })();
    if r.is_err() && under {
        let _ = l.u.nrst(1);
    }
    let info = r.context("Can not connect to target!")?;
    Ok(Target { link: Box::new(l), info })
}

struct Old {
    u: Usb,
    /// lệnh vào chế độ SWD hoặc JTAG
    enter: [u8; 2],
    /// nhân M3/M4, có lệnh reset riêng nhân
    v7: bool,
    bps: Vec<Option<u32>>,
}

/// Giá trị thanh ghi so sánh của FPB cho một địa chỉ trong vùng code.
fn comparator(a: Option<u32>) -> u32 {
    a.map_or(0, |a| a & 0x1fff_fffc | if a & 2 == 0 { 1 << 30 } else { 2 << 30 } | 1)
}

/// Cắt một vùng thành các đoạn (địa chỉ, độ dài, đọc/ghi theo từ).
/// Đoạn theo từ không vượt ranh giới 1 KB vì nhân M0 chỉ tự tăng địa chỉ tới đó.
fn split(mut a: u32, mut n: usize) -> Vec<(u32, usize, bool)> {
    let mut v = vec![];
    while n > 0 {
        let (k, word) = if a % 4 != 0 || n < 4 { (n.min(4 - a as usize % 4), false) } else { ((n & !3).min(1024 - a as usize % 1024), true) };
        v.push((a, k, word));
        a = a.wrapping_add(k as u32);
        n -= k;
    }
    v
}

impl Old {
    /// Đọc DHCSR, nối lại nếu chip vừa mất đường debug.
    /// Sau khi nạp lại option bytes hoặc mất điện, ST-LINK vẫn báo OK nhưng mọi thứ đọc ra đều là 0.
    fn dhcsr(&mut self) -> Result<u32> {
        let v = self.u.get(DHCSR)?;
        if v & DEBUGEN != 0 {
            return Ok(v);
        }
        self.u.dbg(&self.enter, 2)?;
        self.u.set(DHCSR, KEY | DEBUGEN)?;
        self.arm()?;
        let v = self.u.get(DHCSR)?;
        if v & DEBUGEN == 0 {
            bail!("No target connected");
        }
        Ok(v)
    }
    fn wait_halt(&mut self, t: Duration) -> Result<()> {
        let s = Instant::now();
        while self.dhcsr()? & S_HALT == 0 {
            if s.elapsed() > t {
                bail!("Can't halt the core");
            }
        }
        Ok(())
    }
    /// Dừng ngay sau reset. Chỉ đổi đúng bit này: TRCENA trong cùng thanh ghi là của chương trình.
    fn catch_reset(&mut self, on: bool) -> Result<()> {
        let v = self.u.get(DEMCR)?;
        let n = if on { v | VC_RESET } else { v & !VC_RESET };
        if n != v {
            self.u.set(DEMCR, n)?;
        }
        Ok(())
    }
    /// Ghi lại các breakpoint vào phần cứng, vì reset có thể xóa chúng.
    fn arm(&mut self) -> Result<()> {
        for i in 0..self.bps.len() {
            self.u.set(FP_COMP + 4 * i as u32, comparator(self.bps[i]))?;
        }
        self.u.set(FP_CTRL, 3)
    }
    /// Chạy một đoạn mã đặt sẵn trong RAM tới lệnh BKPT, ngắt bị che.
    fn run_stub(&mut self, regs: &[(u8, u32)], timeout: Duration) -> Result<()> {
        for &(n, v) in regs {
            self.set_reg(n, v)?;
        }
        self.set_reg(15, RAM)?;
        self.set_reg(16, 1 << 24)?;
        self.u.set(DHCSR, KEY | DEBUGEN | HALT | MASKINTS)?;
        self.u.set(DHCSR, KEY | DEBUGEN | MASKINTS)?;
        let r = self.wait_halt(timeout);
        self.u.set(DHCSR, KEY | DEBUGEN | HALT)?;
        r
    }
    /// Giữ thanh ghi của chương trình đang dừng trong lúc mượn nhân.
    fn borrow_core<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        self.halt()?;
        let keep = (0..8).chain([15, 16]).map(|n| Ok((n, self.reg(n)?))).collect::<Result<Vec<_>>>()?;
        let r = f(self);
        for (n, v) in keep {
            self.set_reg(n, v)?;
        }
        r
    }
}

fn halves(c: &[u16]) -> Vec<u8> {
    c.iter().flat_map(|h| h.to_le_bytes()).collect()
}

impl Link for Old {
    fn read(&mut self, addr: u32, buf: &mut [u8]) -> Result<()> {
        let mut at = 0;
        for (a, n, w) in split(addr, buf.len()) {
            let get = |l: &mut Self| -> Result<Vec<u8>> {
                let v = l.u.read_mem(w, a, n)?;
                // toàn 0 có thể là dữ liệu thật, cũng có thể là chip đã mất kết nối
                if v.iter().any(|&b| b != 0) || l.u.get(DHCSR)? & DEBUGEN != 0 {
                    return Ok(v);
                }
                l.dhcsr()?;
                l.u.read_mem(w, a, n)
            };
            let v = get(self).with_context(|| format!("Failed to read memory @{addr:08X}!"))?;
            buf[at..at + n].copy_from_slice(&v);
            at += n;
        }
        Ok(())
    }
    fn write(&mut self, addr: u32, data: &[u8]) -> Result<()> {
        let mut at = 0;
        for (a, n, w) in split(addr, data.len()) {
            self.u.write_mem(w, a, &data[at..at + n]).with_context(|| format!("Failed to write memory @{addr:08X}!"))?;
            at += n;
        }
        Ok(())
    }
    fn read32(&mut self, addr: u32) -> Result<u32> {
        let mut b = [0; 4];
        self.read(addr, &mut b)?;
        Ok(u32::from_le_bytes(b))
    }
    fn write32(&mut self, addr: u32, v: u32) -> Result<()> {
        self.write(addr, &v.to_le_bytes())
    }
    /// Firmware trước J26 không có lệnh ghi 16 bit, nên để chính chip ghi.
    fn write16(&mut self, addr: u32, v: u16) -> Result<()> {
        self.borrow_core(|l| {
            let mut ram = [0; 4];
            l.read(RAM, &mut ram)?;
            l.write(RAM, &halves(&STRH))?;
            let r = l.run_stub(&[(0, addr), (1, v as u32)], Duration::from_millis(100));
            l.write(RAM, &ram)?;
            r
        })
        .with_context(|| format!("Failed to write memory @{addr:08X}!"))
    }
    fn write_flash(&mut self, addr: u32, data: &[u8]) -> Result<()> {
        // chương trình đang chạy dở còn dùng vùng RAM này nên phải trả lại
        let mut ram = vec![0; (LOADER_BUF - RAM) as usize + data.len().min(LOADER_MAX).next_multiple_of(4)];
        let r = self.borrow_core(|l| {
            l.read(RAM, &mut ram)?;
            l.write(RAM, &halves(&LOADER))?;
            for (i, c) in data.chunks(LOADER_MAX).enumerate() {
                l.write(LOADER_BUF, c)?;
                // nhân chạy đoạn mã này nên watchdog cũng đếm, dù đã đóng băng lúc dừng
                l.write32(IWDG_KR, 0xaaaa)?;
                let at = addr + (i * LOADER_MAX) as u32;
                l.run_stub(&[(0, LOADER_BUF), (1, at), (2, c.len() as u32 / 2), (3, flash::REGS), (6, 0xffff)], Duration::from_secs(2))?;
                if l.reg(2)? != 0 {
                    let bad = l.reg(1)?;
                    return Err(flash::wait(l).err().unwrap_or_else(|| anyhow!("Flash programming error")).context(format!("Programming error @: 0x{bad:08X}")));
                }
            }
            Ok(())
        });
        self.write(RAM, &ram).and(r)
    }
    fn halt(&mut self) -> Result<()> {
        self.dhcsr()?;
        self.u.set(DHCSR, KEY | DEBUGEN | HALT)?;
        self.wait_halt(Duration::from_millis(500))
    }
    fn run(&mut self) -> Result<()> {
        if !self.halted()? {
            return Ok(());
        }
        // đang đứng trên breakpoint hoặc lệnh BKPT thì phải bước qua trước
        let pc = self.reg(15)?;
        let mut op = [0; 2];
        if self.bps.contains(&Some(pc)) || self.read(pc, &mut op).is_ok() && op[1] == 0xbe {
            self.step()?;
        }
        self.u.set(DHCSR, KEY | DEBUGEN)
    }
    fn step(&mut self) -> Result<()> {
        let pc = self.reg(15)?;
        let on_bp = self.bps.contains(&Some(pc));
        if on_bp {
            self.u.set(FP_CTRL, 2)?;
        }
        self.u.set(DHCSR, KEY | DEBUGEN | HALT | MASKINTS)?;
        self.u.set(DHCSR, KEY | DEBUGEN | STEP | MASKINTS)?;
        // WFI/WFE không tự dừng lại: hết giờ thì ép dừng
        let _ = self.wait_halt(Duration::from_millis(100));
        self.halt()?;
        if on_bp {
            self.u.set(FP_CTRL, 3)?;
        }
        if self.reg(15)? == pc {
            let mut op = [0; 2];
            self.read(pc, &mut op)?;
            if op[1] == 0xbe {
                self.set_reg(15, pc + 2)?;
            }
        }
        Ok(())
    }
    fn halted(&mut self) -> Result<bool> {
        Ok(self.dhcsr()? & S_HALT != 0)
    }
    fn reset(&mut self, kind: ResetKind, halt: bool) -> Result<()> {
        // Luôn dừng ở Reset_Handler rồi mới thả: không để nhân chạy tiếp từ chỗ cũ trong mã vừa nạp.
        self.dhcsr()?;
        self.u.set(DHCSR, KEY | DEBUGEN | HALT)?;
        self.catch_reset(true)?;
        match kind {
            ResetKind::Hardware => {
                self.u.nrst(0)?;
                std::thread::sleep(Duration::from_millis(20));
                self.u.nrst(1)?;
                // Dây NRST có thể không nối: chip chưa hề reset thì reset bằng phần mềm.
                // Bit này tự xóa khi đọc, lần đọc ở đầu hàm đã xóa phần cũ.
                if !self.u.get(DHCSR).is_ok_and(|v| v & S_RESET_ST != 0) {
                    let _ = self.u.set(AIRCR, 0x05fa_0004);
                }
            }
            // yêu cầu reset có thể cắt ngang chính lệnh ghi này
            ResetKind::Core if self.v7 => drop(self.u.set(AIRCR, 0x05fa_0001)),
            _ => drop(self.u.set(AIRCR, 0x05fa_0004)),
        }
        std::thread::sleep(Duration::from_millis(10));
        let s = Instant::now();
        while let Err(e) = self.dhcsr() {
            if s.elapsed().as_millis() > 500 {
                return Err(e.context("Can't reset the core"));
            }
        }
        self.wait_halt(Duration::from_millis(500)).context("Can't reset the core")?;
        self.catch_reset(false)?;
        self.arm()?;
        if !halt {
            self.u.set(DHCSR, KEY | DEBUGEN)?;
        }
        Ok(())
    }
    fn reg(&mut self, n: u8) -> Result<u32> {
        let r = self.u.dbg(&[0x33, n], 8)?;
        Ok(u32::from_le_bytes(r[4..8].try_into().unwrap()))
    }
    fn set_reg(&mut self, n: u8, v: u32) -> Result<()> {
        self.u.dbg(&[&[0x34, n], &v.to_le_bytes()[..]].concat(), 2).map(drop)
    }
    fn bp_slots(&mut self) -> Result<u32> {
        Ok(self.u.get(FP_CTRL)? >> 4 & 0xf)
    }
    fn set_bp(&mut self, slot: usize, addr: Option<u32>) -> Result<()> {
        if addr.is_some_and(|a| a >= RAM) {
            bail!("Breakpoint phần cứng chỉ đặt được trong flash");
        }
        *self.bps.get_mut(slot).ok_or_else(|| anyhow!("hết breakpoint phần cứng"))? = addr;
        self.u.set(FP_COMP + 4 * slot as u32, comparator(addr))
    }
}

/// Nhả chip: gỡ breakpoint, tắt debug để nhân chạy tiếp, đưa ST-LINK về chế độ nghỉ.
impl Drop for Old {
    fn drop(&mut self) {
        // từng bước độc lập: một bước hỏng vẫn phải thả nhân
        self.bps.iter_mut().for_each(|b| *b = None);
        let _ = self.arm();
        let _ = self.u.set(FP_CTRL, 2);
        let _ = self.catch_reset(false);
        let _ = self.u.set(DHCSR, KEY);
        let _ = self.u.cmd(&[DBG, 0x21]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_text_and_thresholds() {
        let v = Version::parse(&[0x26, 0x40, 0x83, 0x04, 0x48, 0x37], 0x3748);
        assert_eq!(v.to_string(), "V2J25S0");
        assert!(v.old() && !v.need_update());
        assert!(Version::parse(&[0x25, 0x40], 0x3748).need_update());
        let n = Version::parse(&[0x2a, 0x5b], 0x374b);
        assert_eq!((n.to_string().as_str(), n.old()), ("V2J41M27", false));
    }
    #[test]
    fn blocks_stay_aligned() {
        assert_eq!(split(0x2000_0001, 8), [(0x2000_0001, 3, false), (0x2000_0004, 4, true), (0x2000_0008, 1, false)]);
        assert_eq!(split(0x0800_03f8, 0x410), [(0x0800_03f8, 8, true), (0x0800_0400, 1024, true), (0x0800_0800, 8, true)]);
        assert_eq!(split(0x4800_0014, 2), [(0x4800_0014, 2, false)]);
        assert!(split(0, 0).is_empty());
    }
    #[test]
    fn breakpoint_comparators() {
        assert_eq!(comparator(Some(0x0800_0134)), 0x4800_0135);
        assert_eq!(comparator(Some(0x0800_0136)), 0x8800_0135);
        assert_eq!(comparator(None), 0);
    }
}
