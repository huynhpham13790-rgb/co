//! Chip ảo STM32F051R8: nhân Cortex-M0 (Thumb ARMv6-M), flash với FPEC, option bytes, RCC, GPIO,
//! SysTick, TIM cơ bản và USART chỉ phát. Đủ để nạp, chạy và debug bài tập khi không có board.
use crate::{target::ResetKind, Link};
use anyhow::{bail, Result};
use std::{collections::HashMap, time::Instant};

const FLASH: u32 = 0x0800_0000;
const RAM: u32 = 0x2000_0000;
const HZ: u64 = 8_000_000;
/// (địa chỉ gốc, số ngắt)
const TIMERS: [(u32, u32); 8] =
    [(0x4000_0000, 15), (0x4000_0400, 16), (0x4000_1000, 17), (0x4000_2000, 19), (0x4001_2c00, 13), (0x4001_4000, 20), (0x4001_4400, 21), (0x4001_4800, 22)];

#[derive(Clone, Copy, Default)]
struct Timer {
    pre: u32,
    cnt: u32,
}

pub struct Sim {
    pub flash: Vec<u8>,
    ram: Vec<u8>,
    ob: [u8; 16],
    io: HashMap<u32, u32>,
    pub r: [u32; 16],
    apsr: u32,
    ipsr: u32,
    primask: bool,
    msp: u32,
    psp: u32,
    use_psp: bool,
    halted: bool,
    pub fault: Option<String>,
    bps: [Option<u32>; 4],
    locked: bool,
    key: u8,
    ob_unlocked: bool,
    ob_key: u8,
    pend: u32,
    systick_pend: bool,
    pendsv: bool,
    svc: bool,
    sleeping: bool,
    timers: [Timer; 8],
    last: Instant,
    /// File giữ nội dung flash giữa các lần chạy, None = chỉ nằm trong RAM.
    store: Option<std::path::PathBuf>,
    /// Byte chương trình gửi ra USART.
    pub uart: Vec<u8>,
}

fn w(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

impl Sim {
    pub fn f051r8() -> Self {
        let mut s = Sim {
            flash: vec![0xff; 0x1_0000],
            ram: vec![0; 0x2000],
            ob: [0xaa, 0x55, 0xff, 0, 0xff, 0, 0xff, 0, 0xff, 0, 0xff, 0, 0xff, 0xff, 0xff, 0xff],
            io: HashMap::new(),
            r: [0; 16],
            apsr: 0,
            ipsr: 0,
            primask: false,
            msp: 0,
            psp: 0,
            use_psp: false,
            halted: true,
            fault: None,
            bps: [None; 4],
            locked: true,
            key: 0,
            ob_unlocked: false,
            ob_key: 0,
            pend: 0,
            systick_pend: false,
            pendsv: false,
            svc: false,
            sleeping: false,
            timers: Default::default(),
            last: Instant::now(),
            store: None,
            uart: vec![],
        };
        s.do_reset();
        s
    }

    /// Chip ảo nhớ flash và option bytes trong file, để CoIDE nạp xong thì ST-LINK Utility đọc được.
    pub fn stored(path: std::path::PathBuf) -> Self {
        let mut s = Self::f051r8();
        if let Ok(d) = std::fs::read(&path) {
            if d.len() == 0x1_0010 {
                s.flash.copy_from_slice(&d[..0x1_0000]);
                s.ob.copy_from_slice(&d[0x1_0000..]);
            }
        }
        s.store = Some(path);
        s.do_reset();
        s
    }
    fn save(&self) {
        if let Some(p) = &self.store {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(p, [&self.flash[..], &self.ob[..]].concat());
        }
    }

    fn do_reset(&mut self) {
        self.io.clear();
        self.io.insert(0x4002_1000, 0x83);
        self.io.insert(0x4800_0000, 0x2800_0000);
        self.io.insert(0x4002_1014, 0x14);
        for (t, _) in TIMERS {
            self.io.insert(t + 0x2c, 0xffff);
        }
        self.r = [0; 16];
        self.msp = w(&self.flash, 0) & !3;
        self.r[13] = self.msp;
        self.r[14] = 0xffff_ffff;
        self.r[15] = w(&self.flash, 4) & !1;
        (self.apsr, self.ipsr, self.primask, self.use_psp, self.psp) = (0, 0, false, false, 0);
        (self.pend, self.systick_pend, self.pendsv, self.svc, self.sleeping) = (0, false, false, false, false);
        (self.locked, self.key, self.ob_unlocked, self.ob_key) = (true, 0, false, 0);
        self.timers = Default::default();
        self.fault = None;
        self.last = Instant::now();
    }

    fn wrp(&self, addr: u32) -> bool {
        let g = (addr - FLASH) / 4096;
        self.ob[8 + 2 * (g / 8) as usize] >> (g % 8) & 1 == 0
    }

    // ---- bus
    fn rd8(&mut self, a: u32) -> Option<u8> {
        Some(match a {
            0..=0xffff => self.flash[a as usize],
            0x0800_0000..=0x0800_ffff => self.flash[(a - FLASH) as usize],
            0x2000_0000..=0x2000_1fff => self.ram[(a - RAM) as usize],
            0x1fff_f800..=0x1fff_f80f => self.ob[(a - 0x1fff_f800) as usize],
            0x1fff_f7ac..=0x1fff_f7b7 => b"CHIPAO-F0518"[(a - 0x1fff_f7ac) as usize],
            0x1fff_f7cc => 64,
            0x1fff_f7cd => 0,
            0x1fff_ec00..=0x1fff_f7ff => 0xff,
            0x4000_0000..=0x4fff_ffff | 0xe000_0000..=0xe00f_ffff => (self.io_read(a & !3) >> (8 * (a & 3))) as u8,
            _ => return None,
        })
    }
    fn rd(&mut self, a: u32, n: u32) -> Option<u32> {
        if a >= 0x4000_0000 {
            self.rd8(a)?;
            let v = self.io_read(a & !3) >> (8 * (a & 3));
            return Some(if n == 4 { v } else { v & ((1 << (8 * n)) - 1) });
        }
        (0..n).try_fold(0, |v, i| Some(v | (self.rd8(a.wrapping_add(i))? as u32) << (8 * i)))
    }
    fn wr(&mut self, a: u32, v: u32, n: u32) -> Option<()> {
        match a {
            0x2000_0000..=0x2000_1fff if a + n <= 0x2000_2000 => {
                self.ram[(a - RAM) as usize..][..n as usize].copy_from_slice(&v.to_le_bytes()[..n as usize]);
            }
            0x0800_0000..=0x0800_ffff => self.flash_write(a, v, n),
            0x1fff_f800..=0x1fff_f80f => self.ob_write(a, v),
            0x4000_0000..=0x4fff_ffff | 0xe000_0000..=0xe00f_ffff => {
                let sh = 8 * (a & 3);
                let v = if n == 4 {
                    v
                } else {
                    // ghi byte/nửa từ vào thanh ghi: các thanh ghi chỉ-ghi không được đọc-sửa-ghi
                    let m = ((1u32 << (8 * n)) - 1) << sh;
                    let old = if matches!(a & 0xffff_03fc, 0x4800_0018 | 0x4800_0028) { 0 } else { self.io.get(&(a & !3)).copied().unwrap_or(0) };
                    old & !m | (v << sh) & m
                };
                self.io_write(a & !3, v);
            }
            _ => return None,
        }
        Some(())
    }

    fn cr(&self) -> u32 {
        self.io.get(&0x4002_2010).copied().unwrap_or(0) & 0x3fff_ff7f | (self.locked as u32) << 7 | (self.ob_unlocked as u32) << 9
    }
    fn sr_set(&mut self, bits: u32) {
        *self.io.entry(0x4002_200c).or_default() |= bits;
    }
    fn flash_write(&mut self, a: u32, v: u32, n: u32) {
        if self.locked || self.cr() & 1 == 0 || n != 2 {
            return self.sr_set(4);
        }
        if self.wrp(a) {
            return self.sr_set(0x10);
        }
        let o = (a - FLASH) as usize & !1;
        if (self.flash[o] != 0xff || self.flash[o + 1] != 0xff) && v & 0xffff != 0 {
            return self.sr_set(4);
        }
        self.flash[o..o + 2].copy_from_slice(&(v as u16).to_le_bytes());
        self.sr_set(0x20);
    }
    fn ob_write(&mut self, a: u32, v: u32) {
        if self.cr() & 0x210 != 0x210 {
            return self.sr_set(4);
        }
        let o = (a - 0x1fff_f800) as usize & !1;
        if o == 0 && v as u8 == 0xaa && self.io.get(&0x4002_201c).copied().unwrap_or(0) >> 1 & 3 == 1 {
            self.flash.fill(0xff); // mức 1 về mức 0: chip tự xóa sạch
        }
        self.ob[o] = v as u8;
        self.ob[o + 1] = !(v as u8);
        self.sr_set(0x20);
    }
    fn obr(&self) -> u32 {
        let l = match self.ob[0] {
            0xaa => 0,
            0xcc => 3,
            _ => 1,
        };
        l << 1 | (self.ob[2] as u32) << 8 | (self.ob[4] as u32) << 16 | (self.ob[6] as u32) << 24
    }

    fn io_read(&mut self, a: u32) -> u32 {
        let v = self.io.get(&a).copied().unwrap_or(0);
        match a {
            0x4001_5800 => 0x2000_6440,
            0xe000_ed00 => 0x410c_c200,
            0x4002_2010 => self.cr(),
            0x4002_201c => *self.io.entry(a).or_insert(0) | self.obr(),
            0x4002_2020 => self.ob[8] as u32 | (self.ob[10] as u32) << 8 | 0xffff_0000,
            0x4002_1000 => v | (v & 0x0101_0001) << 1,
            0x4002_1004 => v & !0xc | (v & 3) << 2,
            0x4002_1024 | 0x4002_1020 => v | (v & 1) << 1,
            0x4002_1034 => v | (v & 1) << 1 | (v & 0x1_0000) << 1,
            // USART ISR: luôn sẵn sàng phát
            0x4001_381c | 0x4000_441c => 0xc0,
            // ADC: tự hiệu chỉnh xong, sẵn sàng, chuyển đổi xong
            0x4001_2400 => v | 0x0f,
            0x4001_2408 => v & !0x8000_0004,
            0xe000_e010 => {
                self.io.insert(a, v & !0x1_0000);
                v
            }
            0xe000_e100 | 0xe000_e180 => self.io.get(&0xe000_e100).copied().unwrap_or(0),
            0xe000_e200 | 0xe000_e280 => self.pend,
            0xe000_ed04 => self.ipsr,
            _ => {
                if a & 0xffff_0000 == 0x4800_0000 && a & 0x3ff == 0x10 {
                    let odr = self.io.get(&(a + 4)).copied().unwrap_or(0);
                    let moder = self.io.get(&(a & !0x3ff)).copied().unwrap_or(0);
                    let pupd = self.io.get(&(a & !0x3ff | 0xc)).copied().unwrap_or(0);
                    return (0..16).fold(0, |x, i| {
                        let hi = match moder >> (2 * i) & 3 {
                            1 => odr >> i & 1,
                            0 => (pupd >> (2 * i) & 3 == 1) as u32,
                            _ => 0,
                        };
                        x | hi << i
                    });
                }
                if let Some(k) = TIMERS.iter().position(|t| t.0 + 0x24 == a) {
                    return self.timers[k].cnt;
                }
                v
            }
        }
    }
    fn io_write(&mut self, a: u32, v: u32) {
        match a {
            0x4002_2004 => {
                self.key = match (self.key, v) {
                    (0, 0x4567_0123) => 1,
                    (1, 0xcdef_89ab) => {
                        self.locked = false;
                        0
                    }
                    _ => 0,
                }
            }
            0x4002_2008 => {
                self.ob_key = match (self.ob_key, v) {
                    (0, 0x4567_0123) => 1,
                    (1, 0xcdef_89ab) if !self.locked => {
                        self.ob_unlocked = true;
                        0
                    }
                    _ => 0,
                }
            }
            0x4002_200c => {
                let e = self.io.entry(a).or_default();
                *e &= !(v & 0x34);
            }
            0x4002_2010 => {
                if v & 0x80 != 0 {
                    if !self.locked {
                        self.save();
                    }
                    self.locked = true;
                    self.ob_unlocked = false;
                    self.io.insert(a, 0);
                    return;
                }
                if self.locked {
                    return;
                }
                self.io.insert(a, v & !0x40);
                if v & 0x2000 != 0 {
                    self.save();
                    return self.do_reset();
                }
                if v & 0x40 != 0 {
                    if v & 4 != 0 {
                        if (0..16).any(|g| self.wrp(FLASH + g * 4096)) {
                            return self.sr_set(0x10);
                        }
                        self.flash.fill(0xff);
                    } else if v & 2 != 0 {
                        let ar = self.io.get(&0x4002_2014).copied().unwrap_or(0);
                        if !(FLASH..FLASH + 0x1_0000).contains(&ar) {
                            return self.sr_set(4);
                        }
                        if self.wrp(ar) {
                            return self.sr_set(0x10);
                        }
                        let o = (ar - FLASH) as usize & !0x3ff;
                        self.flash[o..o + 0x400].fill(0xff);
                    } else if v & 0x20 != 0 && self.ob_unlocked {
                        // nhớ mức chống đọc trước khi xóa, để biết có phải xóa flash hay không
                        let o = self.obr();
                        self.io.insert(0x4002_201c, o & 6);
                        self.ob.fill(0xff);
                    }
                    self.sr_set(0x20);
                }
            }
            0xe000_ed0c if v >> 16 == 0x05fa && v & 4 != 0 => self.do_reset(),
            0xe000_ed04 => {
                self.pendsv |= v & 1 << 28 != 0;
                self.systick_pend |= v & 1 << 26 != 0;
            }
            0xe000_e100 => *self.io.entry(a).or_default() |= v,
            0xe000_e180 => *self.io.entry(0xe000_e100).or_default() &= !v,
            0xe000_e200 => self.pend |= v,
            0xe000_e280 => self.pend &= !v,
            0xe000_e018 => {
                self.io.insert(a, 0);
            }
            0x4001_3828 | 0x4000_4428 => {
                self.uart.push(v as u8);
                if self.uart.len() > 1 << 20 {
                    self.uart.clear();
                }
            }
            _ => {
                if a & 0xffff_0000 == 0x4800_0000 {
                    let odr = self.io.entry(a & !0x3ff | 0x14).or_default();
                    match a & 0x3ff {
                        0x18 => {
                            *odr = *odr & !(v >> 16) | v & 0xffff;
                            return;
                        }
                        0x28 => {
                            *odr &= !v;
                            return;
                        }
                        _ => {}
                    }
                }
                if let Some(k) = TIMERS.iter().position(|t| a >= t.0 && a < t.0 + 0x400) {
                    match a - TIMERS[k].0 {
                        // cờ trạng thái: ghi 0 để xóa
                        0x10 => {
                            *self.io.entry(a).or_default() &= v;
                            return;
                        }
                        0x14 => {
                            if v & 1 != 0 {
                                self.timers[k] = Timer::default();
                                *self.io.entry(TIMERS[k].0 + 0x10).or_default() |= 1;
                            }
                            return;
                        }
                        0x24 => {
                            self.timers[k].cnt = v;
                            return;
                        }
                        _ => {}
                    }
                }
                self.io.insert(a, v);
            }
        }
    }

    // ---- ngoại vi theo thời gian
    fn tick(&mut self, n: u32) {
        let ctrl = self.io.get(&0xe000_e010).copied().unwrap_or(0);
        if ctrl & 1 != 0 {
            let load = self.io.get(&0xe000_e014).copied().unwrap_or(0) & 0xff_ffff;
            let val = self.io.get(&0xe000_e018).copied().unwrap_or(0);
            if load > 0 {
                let nv = if val >= n {
                    val - n
                } else {
                    if val > 0 {
                        self.io.insert(0xe000_e010, ctrl | 0x1_0000);
                        self.systick_pend |= ctrl & 2 != 0;
                    }
                    load
                };
                self.io.insert(0xe000_e018, nv);
            }
        }
        for (k, (base, irq)) in TIMERS.iter().enumerate() {
            let Some(cr1) = self.io.get(base) else { continue };
            if cr1 & 1 == 0 {
                continue;
            }
            let psc = self.io.get(&(base + 0x28)).copied().unwrap_or(0);
            let arr = self.io.get(&(base + 0x2c)).copied().unwrap_or(0xffff);
            let t = &mut self.timers[k];
            t.pre += n;
            while t.pre > psc {
                t.pre -= psc + 1;
                t.cnt += 1;
                if t.cnt > arr {
                    t.cnt = 0;
                    *self.io.entry(base + 0x10).or_default() |= 1;
                    if self.io.get(&(base + 0xc)).copied().unwrap_or(0) & 1 != 0 {
                        self.pend |= 1 << irq;
                    }
                    if arr == 0 {
                        t.pre = 0;
                    }
                }
            }
        }
    }

    // ---- nhân
    fn sp_sync(&mut self) {
        if self.use_psp { self.psp = self.r[13] } else { self.msp = self.r[13] }
    }
    fn xpsr(&self) -> u32 {
        self.apsr | self.ipsr | 1 << 24
    }
    fn enter(&mut self, exc: u32) -> Option<()> {
        self.sp_sync();
        let mut sp = self.r[13];
        let pad = sp & 4;
        sp = sp.wrapping_sub(0x20 + pad);
        let f = [self.r[0], self.r[1], self.r[2], self.r[3], self.r[12], self.r[14], self.r[15], self.xpsr() | pad << 7];
        for (i, v) in f.iter().enumerate() {
            self.wr(sp + 4 * i as u32, *v, 4)?;
        }
        self.r[14] = if self.ipsr != 0 { 0xffff_fff1 } else if self.use_psp { 0xffff_fffd } else { 0xffff_fff9 };
        if self.use_psp { self.psp = sp } else { self.msp = sp }
        self.use_psp = false;
        self.r[13] = self.msp;
        self.ipsr = exc;
        self.r[15] = self.rd(4 * exc, 4)? & !1;
        Some(())
    }
    fn leave(&mut self, lr: u32) -> Option<()> {
        self.sp_sync();
        self.use_psp = lr & 0xf == 0xd;
        let sp = if self.use_psp { self.psp } else { self.msp };
        let mut f = [0; 8];
        for (i, v) in f.iter_mut().enumerate() {
            *v = self.rd(sp + 4 * i as u32, 4)?;
        }
        (self.r[0], self.r[1], self.r[2], self.r[3], self.r[12], self.r[14]) = (f[0], f[1], f[2], f[3], f[4], f[5]);
        self.r[15] = f[6] & !1;
        self.apsr = f[7] & 0xf000_0000;
        self.ipsr = f[7] & 0x3f;
        let sp = sp + 0x20 + (f[7] >> 7 & 4);
        self.r[13] = sp;
        self.sp_sync();
        Some(())
    }
    fn irq(&mut self) -> Option<()> {
        if self.svc {
            self.svc = false;
            self.sleeping = false;
            return self.enter(11);
        }
        if self.ipsr != 0 {
            return Some(());
        }
        let act = self.pend & self.io.get(&0xe000_e100).copied().unwrap_or(0);
        if act == 0 && !self.systick_pend && !self.pendsv {
            return Some(());
        }
        self.sleeping = false;
        if self.primask {
            return Some(());
        }
        if act != 0 {
            let n = act.trailing_zeros();
            self.pend &= !(1 << n);
            // cờ của timer còn đó thì ngắt sẽ treo lại, đúng như chip thật
            return self.enter(16 + n);
        }
        if self.systick_pend {
            self.systick_pend = false;
            return self.enter(15);
        }
        self.pendsv = false;
        self.enter(14)
    }

    /// Chạy một lệnh. false = dừng (lỗi hoặc BKPT).
    fn exec(&mut self) -> bool {
        if self.irq().is_none() {
            return self.die("lỗi khi vào ngắt");
        }
        self.tick(1);
        if self.sleeping {
            return true;
        }
        let pc = self.r[15];
        let Some(op) = self.rd(pc, 2) else { return self.die("nhảy ra ngoài bộ nhớ") };
        if op & 0xff00 == 0xbe00 {
            return false;
        }
        self.r[15] = pc.wrapping_add(2);
        match self.op(op, pc) {
            Some(()) => {
                for (base, irq) in TIMERS {
                    if self.io.get(&(base + 0x10)).copied().unwrap_or(0) & self.io.get(&(base + 0xc)).copied().unwrap_or(0) & 1 != 0 && self.ipsr == 0 {
                        self.pend |= 1 << irq;
                    }
                }
                true
            }
            None => {
                self.r[15] = pc;
                self.die("truy cập sai địa chỉ hoặc lệnh lạ")
            }
        }
    }
    fn die(&mut self, m: &str) -> bool {
        self.fault = Some(format!("HardFault ở 0x{:08X}: {m}", self.r[15]));
        // vào HardFault_Handler như chip thật nếu còn vào được
        if self.ipsr != 3 && self.enter(3).is_some() {
            return true;
        }
        false
    }

    fn nz(&mut self, v: u32) {
        self.apsr = self.apsr & 0x3000_0000 | v & 0x8000_0000 | ((v == 0) as u32) << 30;
    }
    fn carry(&mut self, c: bool) {
        self.apsr = self.apsr & !(1 << 29) | (c as u32) << 29;
    }
    fn c(&self) -> u32 {
        self.apsr >> 29 & 1
    }
    fn add(&mut self, a: u32, b: u32, c: u32) -> u32 {
        let s = a as u64 + b as u64 + c as u64;
        let v = s as u32;
        self.nz(v);
        self.carry(s >> 32 != 0);
        self.apsr = self.apsr & !(1 << 28) | (((a ^ v) & (b ^ v)) >> 31) << 28;
        v
    }
    fn shift(&mut self, kind: u32, v: u32, n: u32) -> u32 {
        if n == 0 {
            return v;
        }
        let x = v as u64;
        let (r, c) = match kind {
            0 => (if n < 32 { v << n } else { 0 }, n <= 32 && (x << n) >> 32 & 1 != 0),
            1 => (if n < 32 { v >> n } else { 0 }, n <= 32 && x >> (n - 1) & 1 != 0),
            2 => {
                let k = n.min(32);
                (((v as i32 as i64) >> k) as u32, (v as i32 as i64) >> (k - 1) & 1 != 0)
            }
            _ => (v.rotate_right(n & 31), v >> ((n.wrapping_sub(1)) & 31) & 1 != 0),
        };
        self.carry(c);
        r
    }
    fn cond(&self, c: u32) -> bool {
        let (n, z, cf, v) = (self.apsr >> 31 & 1 == 1, self.apsr >> 30 & 1 == 1, self.c() == 1, self.apsr >> 28 & 1 == 1);
        let r = match c >> 1 {
            0 => z,
            1 => cf,
            2 => n,
            3 => v,
            4 => cf && !z,
            5 => n == v,
            6 => n == v && !z,
            _ => true,
        };
        r ^ (c & 1 == 1)
    }
    fn bx(&mut self, a: u32) -> Option<()> {
        if a >= 0xffff_fff0 && self.ipsr != 0 {
            return self.leave(a);
        }
        (a & 1 == 1).then(|| self.r[15] = a & !1)
    }

    fn op(&mut self, op: u32, pc: u32) -> Option<()> {
        let (d, n, m) = ((op & 7) as usize, (op >> 3 & 7) as usize, (op >> 6 & 7) as usize);
        let pc4 = pc.wrapping_add(4);
        let al = |a: u32, k: u32| (a % k == 0).then_some(a);
        match op >> 11 {
            0..=2 => {
                let k = op >> 11;
                let i = op >> 6 & 31;
                let s = if i == 0 && k > 0 { 32 } else { i };
                let v = self.shift(k, self.r[n], s);
                self.nz(v);
                self.r[d] = v;
            }
            3 => {
                let b = if op & 0x400 != 0 { m as u32 } else { self.r[m] };
                self.r[d] = if op & 0x200 != 0 { self.add(self.r[n], !b, 1) } else { self.add(self.r[n], b, 0) };
            }
            4..=7 => {
                let (r, i) = ((op >> 8 & 7) as usize, op & 0xff);
                match op >> 11 & 3 {
                    0 => {
                        self.nz(i);
                        self.r[r] = i;
                    }
                    1 => {
                        self.add(self.r[r], !i, 1);
                    }
                    2 => self.r[r] = self.add(self.r[r], i, 0),
                    _ => self.r[r] = self.add(self.r[r], !i, 1),
                }
            }
            8 if op & 0x400 == 0 => {
                let (a, b) = (self.r[d], self.r[n]);
                let v = match op >> 6 & 15 {
                    0 => a & b,
                    1 => a ^ b,
                    k @ 2..=4 => self.shift(k - 2, a, b & 0xff),
                    5 => {
                        self.r[d] = self.add(a, b, self.c());
                        return Some(());
                    }
                    6 => {
                        self.r[d] = self.add(a, !b, self.c());
                        return Some(());
                    }
                    7 => self.shift(3, a, b & 0xff),
                    8 => {
                        self.nz(a & b);
                        return Some(());
                    }
                    9 => {
                        self.r[d] = self.add(0, !b, 1);
                        return Some(());
                    }
                    10 => {
                        self.add(a, !b, 1);
                        return Some(());
                    }
                    11 => {
                        self.add(a, b, 0);
                        return Some(());
                    }
                    12 => a | b,
                    13 => a.wrapping_mul(b),
                    14 => a & !b,
                    _ => !b,
                };
                self.nz(v);
                self.r[d] = v;
            }
            8 => {
                let (dn, m) = ((op & 7 | op >> 4 & 8) as usize, (op >> 3 & 15) as usize);
                let g = |s: &Self, i: usize| if i == 15 { pc4 } else { s.r[i] };
                let b = g(self, m);
                match op >> 8 & 3 {
                    1 => {
                        self.add(g(self, dn), !b, 1);
                    }
                    3 => {
                        if op & 0x80 != 0 {
                            self.r[14] = self.r[15] | 1;
                        }
                        return self.bx(b);
                    }
                    k => {
                        let v = if k == 0 { g(self, dn).wrapping_add(b) } else { b };
                        self.r[dn] = match dn {
                            15 => v & !1,
                            13 => v & !3,
                            _ => v,
                        };
                    }
                }
            }
            9 => self.r[(op >> 8 & 7) as usize] = self.rd((pc4 & !3) + 4 * (op & 0xff), 4)?,
            10 | 11 => {
                let a = self.r[n].wrapping_add(self.r[m]);
                match op >> 9 & 7 {
                    0 => self.wr(al(a, 4)?, self.r[d], 4)?,
                    1 => self.wr(al(a, 2)?, self.r[d] & 0xffff, 2)?,
                    2 => self.wr(a, self.r[d] & 0xff, 1)?,
                    3 => self.r[d] = self.rd(a, 1)? as i8 as u32,
                    4 => self.r[d] = self.rd(al(a, 4)?, 4)?,
                    5 => self.r[d] = self.rd(al(a, 2)?, 2)?,
                    6 => self.r[d] = self.rd(a, 1)?,
                    _ => self.r[d] = self.rd(al(a, 2)?, 2)? as i16 as u32,
                }
            }
            12..=17 => {
                let i = op >> 6 & 31;
                let sz = [4, 1, 2][(op >> 12) as usize - 6];
                let a = al(self.r[n].wrapping_add(i * sz), sz)?;
                if op & 0x800 != 0 {
                    self.r[d] = self.rd(a, sz)?;
                } else {
                    self.wr(a, self.r[d] & (u32::MAX >> (32 - 8 * sz)), sz)?;
                }
            }
            18 => self.wr(self.r[13].wrapping_add(4 * (op & 0xff)), self.r[(op >> 8 & 7) as usize], 4)?,
            19 => self.r[(op >> 8 & 7) as usize] = self.rd(self.r[13].wrapping_add(4 * (op & 0xff)), 4)?,
            20 => self.r[(op >> 8 & 7) as usize] = (pc4 & !3) + 4 * (op & 0xff),
            21 => self.r[(op >> 8 & 7) as usize] = self.r[13].wrapping_add(4 * (op & 0xff)),
            22 | 23 => return self.misc(op, d, n),
            24 | 25 => {
                let b = (op >> 8 & 7) as usize;
                let mut a = al(self.r[b], 4)?;
                let load = op & 0x800 != 0;
                for i in (0..8).filter(|i| op >> i & 1 == 1) {
                    if load { self.r[i] = self.rd(a, 4)? } else { self.wr(a, self.r[i], 4)? }
                    a = a.wrapping_add(4);
                }
                if !load || op >> b & 1 == 0 {
                    self.r[b] = a;
                }
            }
            26 | 27 => match op >> 8 & 15 {
                14 => return None,
                15 => self.svc = true,
                c if self.cond(c) => self.r[15] = pc4.wrapping_add(((op & 0xff) as i8 as i32 * 2) as u32),
                _ => {}
            },
            28 => self.r[15] = pc4.wrapping_add((((op << 21) as i32) >> 20) as u32),
            30 => {
                let lo = self.rd(pc + 2, 2)?;
                self.r[15] = pc4;
                if lo >> 14 == 3 && lo >> 12 & 1 == 1 {
                    let s = op >> 10 & 1;
                    let (i1, i2) = (!((lo >> 13 & 1) ^ s) & 1, !((lo >> 11 & 1) ^ s) & 1);
                    let imm = (s << 24 | i1 << 23 | i2 << 22 | (op & 0x3ff) << 12 | (lo & 0x7ff) << 1) << 7;
                    self.r[14] = pc4 | 1;
                    self.r[15] = pc4.wrapping_add((imm as i32 >> 7) as u32);
                } else if op & 0xffe0 == 0xf380 && lo & 0xff00 == 0x8800 {
                    let v = self.r[(op & 15) as usize];
                    match lo & 0xff {
                        0..=3 => self.apsr = v & 0xf000_0000,
                        8 => {
                            self.msp = v & !3;
                            if !self.use_psp {
                                self.r[13] = self.msp;
                            }
                        }
                        9 => {
                            self.psp = v & !3;
                            if self.use_psp {
                                self.r[13] = self.psp;
                            }
                        }
                        16 => self.primask = v & 1 == 1,
                        20 if self.ipsr == 0 => {
                            self.sp_sync();
                            self.use_psp = v & 2 != 0;
                            self.r[13] = if self.use_psp { self.psp } else { self.msp };
                        }
                        _ => {}
                    }
                } else if op == 0xf3ef && lo & 0xf000 == 0x8000 {
                    self.sp_sync();
                    self.r[(lo >> 8 & 15) as usize] = match lo & 0xff {
                        k @ 0..=7 => (if k & 4 == 0 { self.apsr } else { 0 }) | (if k & 1 == 1 { self.ipsr } else { 0 }),
                        8 => self.msp,
                        9 => self.psp,
                        16 => self.primask as u32,
                        20 => (self.use_psp as u32) << 1,
                        _ => 0,
                    };
                } else if op & 0xfff0 != 0xf3b0 {
                    return None;
                }
            }
            _ => return None,
        }
        Some(())
    }

    fn misc(&mut self, op: u32, d: usize, n: usize) -> Option<()> {
        match op >> 8 & 15 {
            0 => {
                let i = 4 * (op & 0x7f);
                self.r[13] = if op & 0x80 != 0 { self.r[13].wrapping_sub(i) } else { self.r[13].wrapping_add(i) };
            }
            2 => {
                let v = self.r[n];
                self.r[d] = match op >> 6 & 3 {
                    0 => v as i16 as u32,
                    1 => v as i8 as u32,
                    2 => v & 0xffff,
                    _ => v & 0xff,
                }
            }
            4 | 5 => {
                let cnt = (op & 0x1ff).count_ones();
                let mut a = self.r[13].wrapping_sub(4 * cnt);
                self.r[13] = a;
                for i in (0..9).filter(|i| op >> i & 1 == 1) {
                    self.wr(a, self.r[if i == 8 { 14 } else { i }], 4)?;
                    a += 4;
                }
            }
            12 | 13 => {
                let mut a = self.r[13];
                for i in (0..8).filter(|i| op >> i & 1 == 1) {
                    self.r[i] = self.rd(a, 4)?;
                    a += 4;
                }
                if op & 0x100 != 0 {
                    let t = self.rd(a, 4)?;
                    self.r[13] = a + 4;
                    return self.bx(t);
                }
                self.r[13] = a;
            }
            6 if op & 0xffe8 == 0xb660 => self.primask = op & 0x10 != 0,
            10 => {
                let v = self.r[n];
                self.r[d] = match op >> 6 & 3 {
                    0 => v.swap_bytes(),
                    1 => v.swap_bytes().rotate_left(16),
                    3 => (v as u16).swap_bytes() as i16 as u32,
                    _ => return None,
                }
            }
            15 if op & 15 == 0 => self.sleeping = matches!(op >> 4 & 15, 2 | 3),
            _ => return None,
        }
        Some(())
    }

    /// Chạy tối đa n lệnh, dừng khi gặp breakpoint. run() đã bước qua breakpoint ngay tại PC.
    pub fn run_for(&mut self, n: u64) {
        for _ in 0..n {
            if self.bps.contains(&Some(self.r[15])) {
                self.halted = true;
                return;
            }
            if !self.exec() {
                self.halted = true;
                return;
            }
        }
    }
    fn catch_up(&mut self) {
        if self.halted {
            return;
        }
        let dt = self.last.elapsed().as_micros() as u64;
        self.last = Instant::now();
        // tối đa 60 ms mô phỏng mỗi lần hỏi để giao diện không bị khựng
        self.run_for((dt * HZ / 1_000_000).min(HZ / 16));
    }
}

impl Link for Sim {
    fn read(&mut self, addr: u32, buf: &mut [u8]) -> Result<()> {
        self.catch_up();
        if self.obr() & 6 != 0 && (FLASH..FLASH + 0x1_0000).contains(&addr) {
            bail!("Can not read memory!\nDisable Read Out Protection and retry.");
        }
        for (i, b) in buf.iter_mut().enumerate() {
            let a = addr.wrapping_add(i as u32);
            *b = match self.rd8(a) {
                Some(v) => v,
                None => bail!("Failed to read memory @{a:08X}!"),
            };
        }
        Ok(())
    }
    fn write(&mut self, addr: u32, data: &[u8]) -> Result<()> {
        self.catch_up();
        let bad = |a: u32| anyhow::anyhow!("Failed to write memory @{a:08X}!");
        let mut i = 0;
        while i < data.len() {
            let a = addr.wrapping_add(i as u32);
            if a % 4 == 0 && data.len() - i >= 4 {
                self.wr(a, w(data, i), 4).ok_or_else(|| bad(a))?;
                i += 4;
            } else {
                self.wr(a, data[i] as u32, 1).ok_or_else(|| bad(a))?;
                i += 1;
            }
        }
        Ok(())
    }
    fn read32(&mut self, addr: u32) -> Result<u32> {
        self.catch_up();
        self.rd(addr, 4).ok_or_else(|| anyhow::anyhow!("Failed to read memory @{addr:08X}!"))
    }
    fn write32(&mut self, addr: u32, v: u32) -> Result<()> {
        self.wr(addr, v, 4).ok_or_else(|| anyhow::anyhow!("Failed to write memory @{addr:08X}!"))
    }
    fn write16(&mut self, addr: u32, v: u16) -> Result<()> {
        self.wr(addr, v as u32, 2).ok_or_else(|| anyhow::anyhow!("Failed to write memory @{addr:08X}!"))
    }
    fn halt(&mut self) -> Result<()> {
        self.catch_up();
        self.halted = true;
        Ok(())
    }
    fn run(&mut self) -> Result<()> {
        if self.halted {
            self.step()?;
            self.halted = false;
            self.last = Instant::now();
        }
        Ok(())
    }
    fn step(&mut self) -> Result<()> {
        // bước qua cả lệnh BKPT
        if self.rd(self.r[15], 2).is_some_and(|o| o & 0xff00 == 0xbe00) {
            self.r[15] += 2;
            return Ok(());
        }
        self.exec();
        Ok(())
    }
    fn halted(&mut self) -> Result<bool> {
        self.catch_up();
        Ok(self.halted)
    }
    fn reset(&mut self, _kind: ResetKind, halt: bool) -> Result<()> {
        self.do_reset();
        self.halted = halt;
        Ok(())
    }
    fn reg(&mut self, n: u8) -> Result<u32> {
        self.sp_sync();
        Ok(match n {
            0..=15 => self.r[n as usize],
            16 => self.xpsr(),
            17 => self.msp,
            18 => self.psp,
            _ => bail!("không có thanh ghi {n}"),
        })
    }
    fn set_reg(&mut self, n: u8, v: u32) -> Result<()> {
        match n {
            13 => {
                self.r[13] = v & !3;
                self.sp_sync();
            }
            15 => self.r[15] = v & !1,
            0..=14 => self.r[n as usize] = v,
            16 => self.apsr = v & 0xf000_0000,
            _ => bail!("không ghi được thanh ghi {n}"),
        }
        Ok(())
    }
    fn bp_slots(&mut self) -> Result<u32> {
        Ok(4)
    }
    fn set_bp(&mut self, slot: usize, addr: Option<u32>) -> Result<()> {
        *self.bps.get_mut(slot).ok_or_else(|| anyhow::anyhow!("hết breakpoint phần cứng"))? = addr.map(|a| a & !1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{flash, image::Image, target::sim_target, ProgOpts, Target};

    fn target() -> Target {
        sim_target(Sim::f051r8())
    }
    fn prog(code: &[u16]) -> Image {
        let mut b = vec![];
        b.extend(0x2000_2000u32.to_le_bytes());
        b.extend(0x0800_0101u32.to_le_bytes());
        b.resize(0x100, 0);
        code.iter().for_each(|h| b.extend(h.to_le_bytes()));
        Image::from_segs(vec![(FLASH, b)]).unwrap()
    }
    fn load(code: &[u16]) -> Target {
        let mut t = target();
        t.program(&prog(code), ProgOpts { verify: true, ..Default::default() }, &mut |_, _| {}).unwrap();
        t.link.reset(ResetKind::System, true).unwrap();
        t
    }

    #[test]
    fn program_erase_verify() {
        let mut t = target();
        assert_eq!(t.blank_check().unwrap(), None);
        let img = Image::from_segs(vec![(FLASH + 0x401, vec![1, 2, 3, 4, 5])]).unwrap();
        t.program(&img, ProgOpts { verify: true, ..Default::default() }, &mut |_, _| {}).unwrap();
        assert_eq!(t.blank_check().unwrap(), Some(FLASH + 0x401));
        // ghi đè không xóa phải báo lỗi như chip thật
        let other = Image::from_segs(vec![(FLASH + 0x400, vec![9; 8])]).unwrap();
        assert!(t.program(&other, ProgOpts { skip_erase: true, ..Default::default() }, &mut |_, _| {}).is_err());
        t.erase_page(FLASH + 0x400, 1024).unwrap();
        assert_eq!(t.blank_check().unwrap(), None);
    }

    #[test]
    fn option_bytes_and_write_protection() {
        let mut t = target();
        let info = t.info.clone();
        let mut o = flash::read_options(&mut *t.link, &info).unwrap();
        assert_eq!((o.level(0x440), o.wrp[0]), (0, 0xff));
        o.wrp[0] = 0xfe;
        o.data = [0x12, 0x34];
        flash::write_options(&mut *t.link, &info, &o).unwrap();
        assert_eq!(flash::read_options(&mut *t.link, &info).unwrap().data, [0x12, 0x34]);
        let e = t.program(&prog(&[0xe7fe]), ProgOpts::default(), &mut |_, _| {}).unwrap_err();
        assert!(e.to_string().contains("write protected"), "{e}");
    }

    #[test]
    fn programs_under_write_protection_then_restores_it() {
        let mut t = target();
        let info = t.info.clone();
        let mut o = flash::read_options(&mut *t.link, &info).unwrap();
        (o.wrp[0], o.data) = (0xfe, [7, 8]);
        flash::write_options(&mut *t.link, &info, &o).unwrap();
        // bit 0 khóa 4 trang đầu
        assert!(t.write_protected(&[(FLASH + 0xfff, 1)]).unwrap());
        assert!(!t.write_protected(&[(FLASH + 0x1000, 0x400), (RAM, 16)]).unwrap());
        let img = prog(&[0xe7fe]);
        let mut done = None;
        t.without_wrp(|t| {
            done = Some(t.program(&img, ProgOpts { verify: true, ..Default::default() }, &mut |_, _| {}));
            t.link.reset(ResetKind::System, false).unwrap();
        })
        .unwrap();
        done.unwrap().unwrap();
        assert_eq!(t.compare(&img, &mut |_, _| {}).unwrap(), None);
        assert_eq!(flash::read_options(&mut *t.link, &info).unwrap(), o);
        assert!(!t.link.halted().unwrap(), "chương trình vừa nạp phải chạy tiếp");
        // việc bên trong hỏng thì khóa vẫn được trả lại
        t.without_wrp(|t| assert!(t.program(&img, ProgOpts { skip_erase: true, ..Default::default() }, &mut |_, _| {}).is_err())).unwrap();
        assert_eq!(flash::read_options(&mut *t.link, &info).unwrap(), o);
    }

    #[test]
    fn address_below_flash_is_not_a_size_error() {
        let mut t = target();
        let mut go = |a: u32| t.program(&Image { segs: vec![(a, vec![1; 4])] }, ProgOpts::default(), &mut |_, _| {}).unwrap_err().to_string();
        assert!(go(0).contains("0x00000000"));
        assert!(go(FLASH + 0xfffe).contains("bigger"));
    }

    #[test]
    fn read_protection_erases_flash() {
        let mut t = load(&[0xe7fe]);
        let info = t.info.clone();
        let mut o = flash::read_options(&mut *t.link, &info).unwrap();
        o.set_level(0x440, 1);
        flash::write_options(&mut *t.link, &info, &o).unwrap();
        assert_eq!(flash::read_protection(&mut *t.link, &info).unwrap(), 1);
        assert!(t.read_vec(FLASH, 4).is_err());
        o.set_level(0x440, 0);
        flash::write_options(&mut *t.link, &info, &o).unwrap();
        assert_eq!(t.blank_check().unwrap(), None);
        o.rdp = 0xcc;
        assert!(flash::write_options(&mut *t.link, &info, &o).is_err());
    }

    #[test]
    fn runs_thumb_code() {
        // movs r0,#5; movs r1,#0; loop: adds r1,r1,r0; subs r0,#1; bne loop; bkpt
        let mut t = load(&[0x2005, 0x2100, 0x1809, 0x3801, 0xd1fc, 0xbe00]);
        t.link.run().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(t.link.halted().unwrap());
        assert_eq!(t.link.reg(1).unwrap(), 15);
        assert_eq!(t.link.reg(15).unwrap(), 0x0800_010a);
    }

    #[test]
    fn breakpoints_and_step() {
        let mut t = load(&[0x2005, 0x3001, 0xe7fd]);
        t.link.set_bp(0, Some(0x0800_0104)).unwrap();
        for want in [6, 7] {
            t.link.run().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
            assert!(t.link.halted().unwrap());
            assert_eq!((t.link.reg(15).unwrap(), t.link.reg(0).unwrap()), (0x0800_0104, want));
        }
        t.link.step().unwrap();
        assert_eq!(t.link.reg(15).unwrap(), 0x0800_0102);
    }

    #[test]
    fn keeps_flash_between_runs() {
        let f = std::env::temp_dir().join(format!("chip-ao-{}.bin", std::process::id()));
        let mut t = sim_target(Sim::stored(f.clone()));
        t.program(&prog(&[0xe7fe]), ProgOpts::default(), &mut |_, _| {}).unwrap();
        drop(t);
        let mut t = sim_target(Sim::stored(f.clone()));
        assert_eq!(t.link.read32(FLASH).unwrap(), 0x2000_2000);
        std::fs::remove_file(f).unwrap();
    }

    #[test]
    fn flags_and_shifts() {
        let mut s = Sim::f051r8();
        assert_eq!(s.add(0x7fff_ffff, 1, 0), 0x8000_0000);
        assert_eq!(s.apsr >> 28, 0b1001);
        assert_eq!(s.add(5, !5, 1), 0);
        assert_eq!(s.apsr >> 28, 0b0110);
        assert_eq!(s.shift(2, 0x8000_0000, 40), 0xffff_ffff);
        assert_eq!((s.shift(1, 1, 1), s.c()), (0, 1));
        assert_eq!((s.shift(0, 1, 32), s.c()), (0, 1));
    }

    #[test]
    fn gpio_bsrr() {
        let mut s = Sim::f051r8();
        s.wr(0x4800_0800, 1 << 16, 4).unwrap();
        s.wr(0x4800_0818, 1 << 8, 4).unwrap();
        assert_eq!(s.rd(0x4800_0810, 4), Some(1 << 8));
        s.wr(0x4800_0828, 1 << 8, 2).unwrap();
        assert_eq!(s.rd(0x4800_0814, 4), Some(0));
    }
}
