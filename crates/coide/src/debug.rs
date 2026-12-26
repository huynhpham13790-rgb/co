//! Phiên debug: chạy/dừng/bước trên luồng riêng, đọc bộ nhớ qua bộ nhớ đệm.
use crate::xml::Node;
use anyhow::Result;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc::{channel, Sender},
        Arc, Mutex,
    },
    time::Duration,
};
use stm32_core::{
    dwarf::{Dbg, Frame},
    Link, ResetKind, Target,
};

pub type Shared = Arc<Mutex<Target>>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Resume,
    /// Bước một dòng: true = Step Over, false = Step Into.
    Line(bool),
    /// Bước một lệnh máy.
    Inst(bool),
    Return,
    RunTo(u32),
    Reset,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    Breakpoint,
    Step,
    Signal,
}
pub struct Stop {
    pub regs: [u32; 19],
    pub frames: Vec<Frame>,
    pub why: Why,
    pub error: Option<String>,
}

/// Phần điều khiển CPU, dùng được cả trong test.
pub struct Engine {
    pub t: Shared,
    pub dbg: Arc<Dbg>,
    pub bps: Arc<Mutex<(Vec<u32>, bool)>>,
    pub cancel: Arc<AtomicBool>,
    pub to_main: bool,
    /// Nhận chữ semihosting; None = tắt.
    pub semi: Option<Box<dyn FnMut(String) + Send>>,
}

fn half(l: &mut dyn Link, a: u32) -> Result<u32> {
    let mut b = [0; 2];
    l.read(a, &mut b)?;
    Ok(u16::from_le_bytes(b) as u32)
}

impl Engine {
    /// Nạp breakpoint xuống chip; temp là breakpoint tạm của lệnh bước.
    fn arm(&self, l: &mut dyn Link, temp: Option<u32>) -> Result<()> {
        let n = l.bp_slots()? as usize;
        let mut g = self.bps.lock().unwrap();
        g.1 = false;
        let mut v = g.0.clone();
        drop(g);
        if let Some(t) = temp {
            v.retain(|&a| a != t);
            v.truncate(n - 1);
            v.insert(0, t);
        }
        (0..n).try_for_each(|i| l.set_bp(i, v.get(i).copied()))
    }
    fn disarm(&self, l: &mut dyn Link) -> Result<()> {
        (0..l.bp_slots()? as usize).try_for_each(|i| l.set_bp(i, None))
    }
    fn is_bp(&self, pc: u32) -> bool {
        self.bps.lock().unwrap().0.contains(&pc)
    }
    fn stopped(&self) -> bool {
        self.cancel.load(SeqCst)
    }

    /// Chạy tới khi gặp breakpoint hoặc người dùng bấm Suspend. Trả về địa chỉ dừng.
    fn go(&mut self, temp: Option<u32>) -> Result<u32> {
        {
            let mut g = self.t.lock().unwrap();
            self.arm(&mut *g.link, temp)?;
            g.link.run()?;
        }
        loop {
            std::thread::sleep(Duration::from_millis(if temp.is_some() { 2 } else { 15 }));
            let t = self.t.clone();
            let mut g = t.lock().unwrap();
            let l = &mut *g.link;
            if l.halted()? {
                let pc = l.reg(15)?;
                if half(l, pc)? == 0xbeab && self.semi.is_some() {
                    self.semihost(l, pc)?;
                    l.run()?;
                    continue;
                }
                return Ok(pc);
            }
            if self.stopped() {
                l.halt()?;
                return l.reg(15);
            }
            if self.bps.lock().unwrap().1 {
                self.arm(l, temp)?;
            }
        }
    }
    fn semihost(&mut self, l: &mut dyn Link, pc: u32) -> Result<()> {
        let (op, p) = (l.reg(0)?, l.reg(1)?);
        let mut out = vec![];
        let mut ret = 0;
        match op {
            3 => {
                let mut b = [0];
                l.read(p, &mut b)?;
                out.push(b[0]);
            }
            4 => {
                for i in 0..4096 {
                    let mut b = [0];
                    l.read(p + i, &mut b)?;
                    if b[0] == 0 {
                        break;
                    }
                    out.push(b[0]);
                }
            }
            5 => {
                let (a, n) = (l.read32(p + 4)?, l.read32(p + 8)?);
                out.resize(n.min(65536) as usize, 0);
                l.read(a, &mut out)?;
            }
            1 => ret = 1,
            _ => ret = u32::MAX,
        }
        if !out.is_empty() {
            (self.semi.as_mut().unwrap())(out.iter().map(|&b| b as char).collect());
        }
        l.set_reg(0, ret)?;
        // lệnh BKPT: run() bước qua nó
        l.set_reg(15, pc)
    }

    fn row(&self, pc: u32) -> Option<(usize, u32, bool)> {
        let i = self.dbg.rows.partition_point(|r| r.addr <= pc);
        self.dbg.rows[..i].iter().rev().take(4).find(|r| pc < r.end).map(|r| (r.file, r.line, r.addr == pc && r.stmt))
    }
    fn frames(&self, l: &mut dyn Link) -> Result<Vec<Frame>> {
        let mut r = [0; 16];
        for (i, x) in r.iter_mut().enumerate() {
            *x = l.reg(i as u8)?;
        }
        Ok(self.dbg.unwind(r, &mut |a, n| {
            let mut b = vec![0; n];
            l.read(a, &mut b).ok().map(|_| b)
        }))
    }

    /// Cho ngắt đang chờ chạy xong trước khi bước, vì step() che ngắt.
    /// Trả về true nếu dừng giữa chừng trong trình phục vụ ngắt.
    fn serve_irq(&mut self) -> Result<bool> {
        let pc = {
            let t = self.t.clone();
            let mut g = t.lock().unwrap();
            let l = &mut *g.link;
            // có ngắt đã bật đang chờ (ICSR.VECTPENDING), nhân ở chương trình chính và PRIMASK không che
            if l.read32(0xe000_ed04)? >> 12 & 0x1ff == 0 || l.reg(16)? & 0x1ff != 0 || l.reg(20)? & 1 != 0 {
                return Ok(false);
            }
            let pc = l.reg(15)?;
            // bước không che ngắt: nhân vào trình phục vụ ngắt thay vì chạy lệnh ở pc
            l.write32(0xe000_edf0, 0xa05f_0005)?;
            l.halt()?;
            pc
        };
        Ok(self.go(Some(pc))? != pc || self.stopped())
    }

    /// Một lệnh máy; over = chạy hết hàm được gọi. Trả về (pc mới, đã dừng giữa chừng vì breakpoint).
    fn inst(&mut self, over: bool, line_info: bool) -> Result<(u32, bool, bool)> {
        if self.serve_irq()? {
            let pc = self.t.lock().unwrap().link.reg(15)?;
            return Ok((pc, true, false));
        }
        let t = self.t.clone();
        let mut irq = false;
        let (pc, call, target) = {
            let mut g = t.lock().unwrap();
            let l = &mut *g.link;
            let p = l.reg(15)?;
            let op = half(l, p)?;
            let len = if op >> 11 >= 0x1d { 4 } else { 2 };
            let bl = op >> 11 == 0x1e && half(l, p + 2)? & 0xd000 == 0xd000;
            let isr = l.reg(16)? & 0x1ff;
            l.step()?;
            let pc = l.reg(15)?;
            if l.reg(16)? & 0x1ff > isr {
                // ngắt chen vào: chạy hết trình phục vụ ngắt
                let lr = l.reg(14)?;
                irq = true;
                let sp = l.reg(if lr & 4 != 0 { 18 } else { 17 })?;
                (pc, true, l.read32(sp + 24)? & !1)
            } else {
                (pc, bl || op & 0xff87 == 0x4780, p + len)
            }
        };
        if !call || pc == target {
            return Ok((pc, false, false));
        }
        if over || irq || (line_info && self.row(pc).is_none()) {
            let end = self.go(Some(target))?;
            return Ok((end, end != target || self.stopped(), false));
        }
        Ok((pc, false, true))
    }

    /// Bước một dòng nguồn theo cách của gdb: dừng ở đầu câu lệnh khác dòng.
    fn line(&mut self, over: bool) -> Result<()> {
        let t = self.t.clone();
        let start = {
            let mut g = t.lock().unwrap();
            self.disarm(&mut *g.link)?;
            let pc = g.link.reg(15)?;
            self.row(pc).map(|r| (r.0, r.1))
        };
        if start.is_none() {
            return self.ret();
        }
        loop {
            let (pc, hit, entered) = self.inst(over, true)?;
            if hit || self.stopped() {
                return Ok(());
            }
            if entered {
                // bỏ qua đoạn mở đầu của hàm
                let to = self.dbg.func_at(pc).and_then(|f| self.dbg.func_break(&f.name)).filter(|&a| a != pc);
                if let Some(a) = to {
                    self.go(Some(a))?;
                }
                return Ok(());
            }
            if self.is_bp(pc) {
                return Ok(());
            }
            match self.row(pc) {
                Some((f, l, true)) if Some((f, l)) != start => return Ok(()),
                Some(_) => {}
                None => return self.ret(),
            }
        }
    }
    /// Chạy tới khi hàm hiện tại trả về.
    fn ret(&mut self) -> Result<()> {
        let t = self.t.clone();
        let (to, sp) = {
            let mut g = t.lock().unwrap();
            let f = self.frames(&mut *g.link)?;
            let Some(up) = f.get(1) else {
                drop(g);
                self.go(None)?;
                return Ok(());
            };
            (up.regs[15], f[0].regs[13])
        };
        loop {
            let pc = self.go(Some(to))?;
            if pc != to || self.stopped() || self.is_bp(pc) || t.lock().unwrap().link.reg(13)? > sp {
                return Ok(());
            }
        }
    }

    pub fn run(&mut self, op: Op) -> Stop {
        let r = self.exec(op);
        let t = self.t.clone();
        let mut g = t.lock().unwrap();
        let l = &mut *g.link;
        let mut regs = [0; 19];
        let mut e = r.err().map(|e| format!("{e:#}"));
        for (i, x) in regs.iter_mut().enumerate() {
            match l.reg(i as u8) {
                Ok(v) => *x = v,
                Err(k) => e = e.or(Some(format!("{k:#}"))),
            }
        }
        let frames = self.frames(l).unwrap_or_default();
        let _ = self.arm(l, None);
        let why = match op {
            _ if self.is_bp(regs[15]) => Why::Breakpoint,
            _ if self.stopped() => Why::Signal,
            Op::Resume | Op::Reset if !self.to_main => Why::Signal,
            Op::Resume | Op::Reset => Why::Breakpoint,
            _ => Why::Step,
        };
        self.cancel.store(false, SeqCst);
        Stop { regs, frames, why, error: e }
    }
    fn exec(&mut self, op: Op) -> Result<()> {
        let t = self.t.clone();
        match op {
            Op::Resume => self.go(None).map(drop),
            Op::RunTo(a) => self.go(Some(a)).map(drop),
            Op::Line(o) => self.line(o),
            Op::Return => self.ret(),
            Op::Inst(o) => {
                self.disarm(&mut *t.lock().unwrap().link)?;
                self.inst(o, false).map(drop)
            }
            Op::Reset => {
                t.lock().unwrap().link.reset(ResetKind::System, true)?;
                match self.dbg.func_break("main") {
                    Some(m) if self.to_main => self.go(Some(m)).map(drop),
                    _ => Ok(()),
                }
            }
        }
    }
}

/// Phiên debug phía giao diện.
pub struct Session {
    pub t: Shared,
    pub dbg: Arc<Dbg>,
    pub elf: PathBuf,
    tx: Sender<Op>,
    thread: std::thread::JoinHandle<()>,
    cancel: Arc<AtomicBool>,
    bps: Arc<Mutex<(Vec<u32>, bool)>>,
    pub running: bool,
    pub why: Why,
    pub frames: Vec<Frame>,
    pub frame: usize,
    pub regs: [u32; 19],
    pub slots: usize,
    cache: RefCell<HashMap<u32, Option<Vec<u8>>>>,
    /// Giá trị lần dừng trước, để tô vàng chỗ thay đổi.
    pub old: HashMap<String, String>,
    pub now: HashMap<String, String>,
    pub open: HashSet<String>,
    pub disasm: Vec<Asm>,
}

pub enum Asm {
    Func(String),
    Src(u32, String),
    Ins(u32, String),
}

impl Session {
    pub fn start(t: Target, dbg: Dbg, elf: PathBuf, to_main: bool, semi: Option<Box<dyn FnMut(String) + Send>>, done: impl Fn(Stop) + Send + 'static) -> Self {
        let t = Arc::new(Mutex::new(t));
        let slots = t.lock().unwrap().link.bp_slots().unwrap_or(4) as usize;
        let dbg = Arc::new(dbg);
        let cancel = Arc::new(AtomicBool::new(false));
        let bps = Arc::new(Mutex::new((vec![], false)));
        let (tx, rx) = channel();
        let mut e = Engine { t: t.clone(), dbg: dbg.clone(), bps: bps.clone(), cancel: cancel.clone(), to_main, semi };
        let thread = std::thread::spawn(move || {
            for op in rx {
                done(e.run(op));
            }
            // hết phiên: gỡ breakpoint rồi cho chip chạy tiếp
            let mut g = e.t.lock().unwrap();
            let l = &mut *g.link;
            let _ = l.halt().and_then(|_| e.disarm(l)).and_then(|_| l.run());
        });
        Session { thread, t, dbg, elf, tx, cancel, bps, running: false, why: Why::Signal, frames: vec![], frame: 0, regs: [0; 19], slots, cache: Default::default(), old: Default::default(), now: Default::default(), open: Default::default(), disasm: vec![] }
    }
    pub fn op(&mut self, op: Op) {
        if !self.running {
            self.cancel.store(false, SeqCst);
            self.running = self.tx.send(op).is_ok();
        }
    }
    pub fn suspend(&self) {
        self.cancel.store(true, SeqCst);
    }
    /// Kết thúc phiên và chờ nhả ST-LINK.
    pub fn finish(self) {
        self.cancel.store(true, SeqCst);
        drop(self.tx);
        let _ = self.thread.join();
    }
    pub fn set_bps(&self, v: Vec<u32>) {
        *self.bps.lock().unwrap() = (v, true);
    }
    pub fn stopped(&mut self, s: &Stop) {
        self.running = false;
        self.why = s.why;
        self.regs = s.regs;
        self.frames = s.frames.clone();
        self.frame = 0;
        self.cache.borrow_mut().clear();
        self.old = std::mem::take(&mut self.now);
    }
    pub fn cur(&self) -> Option<&Frame> {
        self.frames.get(self.frame)
    }
    /// Đọc bộ nhớ khi chip đang dừng. Vùng thường đi qua bộ đệm 64 byte.
    pub fn mem(&self, a: u32, n: usize) -> Option<Vec<u8>> {
        if self.running {
            return None;
        }
        let raw = |a: u32, n: usize| {
            let mut b = vec![0; n];
            self.t.lock().unwrap().link.read(a, &mut b).ok().map(|_| b)
        };
        if a >= 0x4000_0000 {
            // thanh ghi ngoại vi: đọc đúng phần cần, vẫn nhớ tới lần dừng sau
            return self.cache.borrow_mut().entry(a ^ (n as u32) << 24).or_insert_with(|| raw(a, n)).clone();
        }
        let mut out = Vec::with_capacity(n);
        let mut c = self.cache.borrow_mut();
        while out.len() < n {
            let p = a.wrapping_add(out.len() as u32);
            let base = p & !63;
            let line = c.entry(base).or_insert_with(|| raw(base, 64)).clone()?;
            let o = (p - base) as usize;
            out.extend(&line[o..64.min(o + n - out.len())]);
        }
        Some(out)
    }
    pub fn write(&mut self, a: u32, d: &[u8]) -> Result<()> {
        self.t.lock().unwrap().link.write(a, d)?;
        self.cache.borrow_mut().clear();
        Ok(())
    }
    pub fn write_reg(&mut self, n: u8, v: u32) -> Result<()> {
        self.t.lock().unwrap().link.set_reg(n, v)?;
        self.regs[n as usize] = v;
        if let Some(f) = self.frames.first_mut().filter(|_| n < 16) {
            f.regs[n as usize] = v;
        }
        Ok(())
    }
    pub fn refresh(&self) {
        self.cache.borrow_mut().clear();
    }
    /// Giá trị một biểu thức C dạng chữ.
    pub fn eval(&self, s: &str) -> Result<String, String> {
        let mut m = |a: u32, n: usize| self.mem(a, n);
        let f = self.cur();
        let it = self.dbg.expr(s, f, &mut m)?;
        Ok(self.dbg.show(&it, &f.map_or([0; 16], |f| f.regs), &mut m))
    }
}

/// Dịch ngược bằng objdump, chèn dòng nguồn trước mỗi đoạn mã.
pub fn disassemble(gcc: &Path, elf: &Path, dbg: &Dbg) -> Vec<Asm> {
    let Ok(o) = std::process::Command::new(gcc.join("arm-none-eabi-objdump")).args(["-d", "--no-show-raw-insn"]).arg(elf).output() else { return vec![] };
    let mut src: HashMap<&str, Vec<String>> = HashMap::new();
    let mut out = vec![];
    let mut last = None;
    for l in String::from_utf8_lossy(&o.stdout).lines() {
        if let Some(n) = l.strip_suffix(">:").and_then(|l| l.split_once('<')) {
            out.push(Asm::Func(n.1.into()));
            last = None;
        } else if let Some((a, t)) = l.split_once(':') {
            let Ok(a) = u32::from_str_radix(a.trim(), 16) else { continue };
            let at = dbg.line_at(a);
            if at != last {
                if let Some((f, n)) = at {
                    let v = src.entry(f).or_insert_with(|| std::fs::read(f).map(|b| String::from_utf8_lossy(&b).lines().map(|l| l.replace('\t', "    ")).collect()).unwrap_or_default());
                    if let Some(s) = v.get(n as usize - 1) {
                        out.push(Asm::Src(n, s.clone()));
                    }
                }
                last = at;
            }
            let t: Vec<&str> = t.trim().split('\t').collect();
            out.push(Asm::Ins(a, format!("{:<8}{}", t[0], t[1..].join(" "))));
        }
    }
    out
}

// ------------------------------------------------------------------ ngoại vi
pub struct Bits {
    pub name: String,
    pub desc: String,
    pub lsb: u32,
    pub width: u32,
}
pub struct Reg {
    pub name: String,
    pub desc: String,
    pub addr: u32,
    pub size: u32,
    pub access: String,
    pub reset: u32,
    pub fields: Vec<Bits>,
}
pub struct Periph {
    pub name: String,
    pub desc: String,
    pub base: u32,
    pub regs: Vec<Reg>,
}

/// File SVD hợp với tên chip: tên file dài nhất mà chữ 'x' khớp mọi ký tự.
pub fn svd_file(dir: &Path, chip: &str) -> Option<PathBuf> {
    let chip = chip.to_uppercase();
    let score = |s: &str| {
        let mut n = 1;
        for (a, b) in s.chars().zip(chip.chars()) {
            match a {
                'x' => {}
                _ if a.to_ascii_uppercase() == b => n += 2,
                _ => return 0,
            }
        }
        n
    };
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "svd")).map(|p| (score(&p.file_stem().unwrap_or_default().to_string_lossy()), p)).filter(|x| x.0 > 8).max().map(|x| x.1)
}
pub fn svd(file: &Path) -> Result<Vec<Periph>> {
    let s = String::from_utf8_lossy(&std::fs::read(file)?).into_owned();
    let root = Node::parse(s.trim_start_matches('\u{feff}'))?;
    Ok(periphs(&root))
}
fn txt(n: &Node, k: &str) -> String {
    n.kid(k).map_or(String::new(), |k| k.text.split_whitespace().collect::<Vec<_>>().join(" "))
}
fn number(s: &str) -> u32 {
    let s = s.trim();
    s.strip_prefix("0x").or(s.strip_prefix("0X")).map_or_else(|| s.parse().ok(), |h| u32::from_str_radix(h, 16).ok()).unwrap_or(0)
}
fn periphs(root: &Node) -> Vec<Periph> {
    let Some(ps) = root.kid("peripherals") else { return vec![] };
    let mut v: Vec<Periph> = ps
        .all("peripheral")
        .map(|p| {
            let from = p.get("derivedFrom");
            let src = ps.all("peripheral").find(|q| !from.is_empty() && txt(q, "name") == from).unwrap_or(p);
            let base = number(&txt(p, "baseAddress"));
            let regs = p.kid("registers").or(src.kid("registers")).map_or(vec![], |r| {
                r.all("register")
                    .map(|r| Reg {
                        name: txt(r, "name"),
                        desc: txt(r, "description"),
                        addr: base + number(&txt(r, "addressOffset")),
                        size: number(&txt(r, "size")).clamp(8, 32),
                        access: txt(r, "access"),
                        reset: number(&txt(r, "resetValue")),
                        fields: r.kid("fields").map_or(vec![], |f| {
                            let mut f: Vec<Bits> = f
                                .all("field")
                                .map(|f| {
                                    let (lsb, width) = match txt(f, "bitRange").trim_matches(['[', ']']).split_once(':') {
                                        Some((m, l)) => (number(l), number(m) + 1 - number(l)),
                                        None if f.kid("lsb").is_some() => (number(&txt(f, "lsb")), number(&txt(f, "msb")) + 1 - number(&txt(f, "lsb"))),
                                        None => (number(&txt(f, "bitOffset")), number(&txt(f, "bitWidth")).max(1)),
                                    };
                                    Bits { name: txt(f, "name"), desc: txt(f, "description"), lsb, width }
                                })
                                .collect();
                            f.sort_by_key(|b| b.lsb);
                            f
                        }),
                    })
                    .collect()
            });
            let d = txt(p, "description");
            Periph { name: txt(p, "name"), desc: if d.is_empty() { txt(src, "description") } else { d }, base, regs }
        })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v.iter_mut().for_each(|p| p.regs.sort_by_key(|r| r.addr));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use stm32_core::{sim::Sim, target::sim_target, Image, ProgOpts};

    fn engine() -> Engine {
        let elf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../stm32-core/tests/data/mau.elf");
        let mut t = sim_target(Sim::f051r8());
        t.program(&Image::load(&elf, 0).unwrap(), ProgOpts::default(), &mut |_, _| {}).unwrap();
        Engine { t: Arc::new(Mutex::new(t)), dbg: Arc::new(Dbg::load(&elf).unwrap()), bps: Default::default(), cancel: Default::default(), to_main: true, semi: None }
    }

    #[test]
    fn steps_follow_source_lines() {
        let mut e = engine();
        let s = e.run(Op::Reset);
        assert_eq!((s.error, s.frames[0].func.as_str(), s.why), (None, "main", Why::Breakpoint));
        let l0 = s.frames[0].line;
        let s = e.run(Op::Line(true));
        assert_eq!(s.frames[0].func, "main");
        assert_ne!(s.frames[0].line, l0);
        // vào một hàm rồi thoát ra
        let mut depth = 0;
        for _ in 0..12 {
            let s = e.run(Op::Line(false));
            assert_eq!(s.error, None);
            if s.frames[0].func != "main" {
                depth = s.frames.len();
                break;
            }
        }
        assert!(depth >= 2, "không vào được hàm nào");
        let s = e.run(Op::Return);
        assert_eq!(s.frames.len(), depth - 1);
    }

    #[test]
    fn breakpoint_stops_and_suspend_works() {
        let mut e = engine();
        e.run(Op::Reset);
        let f = e.dbg.funcs.iter().find(|f| f.name != "main" && e.dbg.func_break(&f.name).is_some_and(|a| a >= 0x0800_0000)).map(|f| f.name.clone()).unwrap();
        let a = e.dbg.func_break(&f).unwrap();
        e.bps.lock().unwrap().0 = vec![a];
        let c = e.cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            c.store(true, SeqCst);
        });
        let s = e.run(Op::Resume);
        assert!(s.why == Why::Signal || s.regs[15] == a, "{f} {:?} {:#x}", s.why, s.regs[15]);
    }

    #[test]
    fn svd_reads_derived_and_fields() {
        let s = r#"<device><peripherals><peripheral><name>GPIOA</name><description>io</description><baseAddress>0x48000000</baseAddress><registers><register><name>MODER</name><addressOffset>0x0</addressOffset><size>0x20</size><fields><field><name>M1</name><bitOffset>2</bitOffset><bitWidth>2</bitWidth></field><field><name>M0</name><bitRange>[1:0]</bitRange></field></fields></register></registers></peripheral><peripheral derivedFrom="GPIOA"><name>GPIOB</name><baseAddress>0x48000400</baseAddress></peripheral></peripherals></device>"#;
        let p = periphs(&Node::parse(s).unwrap());
        assert_eq!((p[1].name.as_str(), p[1].regs[0].addr, p[1].desc.as_str()), ("GPIOB", 0x4800_0400, "io"));
        assert_eq!((p[0].regs[0].fields[0].name.as_str(), p[0].regs[0].fields[1].lsb), ("M0", 2));
    }
}
