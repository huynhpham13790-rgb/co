//! Luồng làm việc với chip: giao diện gửi việc vào hàng đợi, kết quả trả về qua kênh.
use std::sync::mpsc::{channel, Receiver, Sender};
use stm32_core::{flash, flash::OptionBytes, Info, Stage, Target};

/// Loại dòng nhật ký, đúng thứ tự màu của bản gốc.
pub const INFO: u8 = 1;
pub const OK: u8 = 2;
pub const NOTE: u8 = 3;
pub const WARN: u8 = 4;
pub const ERR: u8 = 5;
pub const GONE: u8 = 6;

pub enum Msg {
    /// chữ, loại, có hiện hộp thông báo không
    Log(String, u8, bool),
    Step(Stage, f32),
    Connected(Box<Info>, String),
    Lost,
    Mem(u32, Vec<u8>),
    State(bool),
    Core(Box<[u32; 19]>, bool),
    Options(OptionBytes),
    /// nạp xong: thành công hay không
    Programmed(bool),
    Compared(Vec<(u32, Vec<u8>)>),
    NeedUnlock,
    AutoStopped,
    End,
}

#[derive(Clone)]
pub struct Out {
    tx: Sender<Msg>,
    ctx: egui::Context,
}
impl Out {
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
    pub fn log(&self, kind: u8, t: impl Into<String>) {
        self.send(Msg::Log(t.into(), kind, false));
    }
    pub fn pop(&self, kind: u8, t: impl Into<String>) {
        self.send(Msg::Log(t.into(), kind, true));
    }
}

pub type Job = Box<dyn FnOnce(&mut Option<Target>, &Out) + Send>;

pub struct Worker {
    tx: Sender<Job>,
    pub rx: Receiver<Msg>,
    pub busy: usize,
}

impl Worker {
    pub fn new(ctx: &egui::Context) -> Self {
        let (jtx, jrx) = channel::<Job>();
        let (tx, rx) = channel();
        let out = Out { tx, ctx: ctx.clone() };
        std::thread::spawn(move || {
            let mut t: Option<Target> = None;
            for j in jrx {
                j(&mut t, &out);
                out.send(Msg::End);
            }
        });
        Worker { tx: jtx, rx, busy: 0 }
    }
    /// Nhả chip trước khi đóng chương trình.
    pub fn finish(&mut self) {
        let (tx, rx) = channel();
        self.run(move |t, _| {
            *t = None;
            let _ = tx.send(());
        });
        let _ = rx.recv_timeout(std::time::Duration::from_secs(3));
    }
    pub fn run(&mut self, j: impl FnOnce(&mut Option<Target>, &Out) + Send + 'static) {
        self.busy += 1;
        let _ = self.tx.send(Box::new(j));
    }
}

/// Tần số SWD theo cách bản gốc ghi.
pub fn khz_text(k: u32) -> String {
    match k {
        950 => "0,9 MHz.".into(),
        k if k >= 1000 => format!("{},{} MHz.", k / 1000, k % 1000 / 100),
        k => format!("{k:03} KHz."),
    }
}

pub fn ram_dump(t: &mut Target, out: &Out, addr: u32, size: usize) {
    let mut v = vec![];
    while v.len() < size {
        let n = (size - v.len()).min(1024);
        match t.read_vec(addr.wrapping_add(v.len() as u32), n) {
            Ok(b) => v.extend(b),
            Err(e) => {
                // đọc nốt từng từ tới chỗ hỏng
                while let Ok(b) = t.read_vec(addr.wrapping_add(v.len() as u32), 4) {
                    v.extend(b);
                }
                if v.is_empty() {
                    out.pop(ERR, e.to_string());
                }
                break;
            }
        }
    }
    v.truncate(size);
    out.send(Msg::Mem(addr, v));
}

pub fn state(t: &mut Target, out: &Out) {
    if let Ok(h) = t.link.halted() {
        out.send(Msg::State(h));
    }
}

pub fn core(t: &mut Target, out: &Out) -> anyhow::Result<()> {
    let was = t.link.halted()?;
    if !was {
        t.link.halt()?;
    }
    let mut r = [0u32; 19];
    for (i, x) in r.iter_mut().enumerate() {
        *x = t.link.reg(i as u8)?;
    }
    if !was {
        t.link.run()?;
    }
    out.send(Msg::Core(Box::new(r), was));
    Ok(())
}

/// Kiểm tra trước khi ghi: RDP và WRP. false = dừng lại.
pub fn guard(t: &mut Target, out: &Out) -> bool {
    match flash::read_protection(&mut *t.link, &t.info) {
        Ok(0) => true,
        Ok(_) => {
            out.send(Msg::NeedUnlock);
            false
        }
        Err(e) => {
            out.pop(ERR, e.to_string());
            false
        }
    }
}

pub fn unlock(t: &mut Target, out: &Out) -> bool {
    out.log(WARN, "Disabling read out protection...");
    let r = flash::read_options(&mut *t.link, &t.info).and_then(|mut o| {
        o.set_level(t.info.dev_id, 0);
        flash::write_options(&mut *t.link, &t.info, &o)
    });
    if r.is_err() {
        out.pop(ERR, "Could not disable Read Out Protection!");
    }
    r.is_ok()
}

pub fn took(d: std::time::Duration) -> String {
    let (s, ms) = (d.as_secs(), d.subsec_millis());
    if s >= 60 {
        format!("Memory programmed in {}mn and {}s and {ms}ms.", s / 60, s % 60)
    } else {
        format!("Memory programmed in {s}s and {ms}ms.")
    }
}

/// Khối chương trình: ghi, kiểm tra, checksum, reset. Dùng cho hộp Download và Automatic Mode.
#[derive(Clone, Copy, Default)]
pub struct Plan {
    pub skip_erase: bool,
    pub skip_protect: bool,
    pub verify: bool,
    pub reset: bool,
    pub full_sum: bool,
}

pub fn program(t: &mut Target, img: &stm32_core::Image, p: Plan, out: &Out) -> bool {
    let start = std::time::Instant::now();
    let o = stm32_core::ProgOpts { skip_erase: p.skip_erase, ..Default::default() };
    if let Err(e) = t.program(img, o, &mut |s, f| out.send(Msg::Step(s, f))) {
        // lỗi gốc nằm trong cùng, câu bao ngoài cho biết địa chỉ
        let (why, t) = (e.root_cause().to_string(), e.to_string());
        if why != t {
            out.log(ERR, why);
        }
        out.pop(ERR, t);
        return false;
    }
    out.log(OK, took(start.elapsed()));
    if p.verify {
        match t.compare(img, &mut |s, f| out.send(Msg::Step(s, f))) {
            Ok(None) => out.log(OK, "Verification...OK"),
            Ok(Some(a)) => {
                out.pop(ERR, format!("Programming error @ 0x{a:08X}!"));
                return false;
            }
            Err(e) => {
                out.pop(ERR, e.to_string());
                return false;
            }
        }
    }
    out.log(INFO, format!("Programmed memory Checksum: 0x{:08X}", img.checksum()));
    if p.full_sum {
        checksum(t, out, false);
    }
    if p.reset {
        run_app(t, out);
    }
    true
}

pub fn run_app(t: &mut Target, out: &Out) {
    match t.link.reset(stm32_core::ResetKind::System, false) {
        Ok(()) => out.log(OK, "Application is now running."),
        Err(_) => out.pop(ERR, "Unable to run application."),
    }
}

pub fn checksum(t: &mut Target, out: &Out, pop: bool) {
    let n = t.info.flash_kb as usize * 1024;
    match t.read_vec(0x0800_0000, n) {
        Ok(v) => {
            let s = v.iter().fold(0u32, |a, &b| a.wrapping_add(b as u32));
            out.send(Msg::Log(format!("Flash memory [0x08000000:0x{:08X}] Checksum: 0x{s:08X}", 0x0800_0000 + n), NOTE, pop));
        }
        Err(e) => out.pop(ERR, e.to_string()),
    }
}

/// Nối với chip và ghi đủ các dòng nhật ký như bản gốc.
pub fn connect(t: &mut Option<Target>, out: &Out, cfg: &stm32_core::ConnectCfg, low_power: bool) -> bool {
    *t = None;
    // đầu nạp đã lưu không còn cắm thì dùng cái đang có
    let mut cfg = cfg.clone();
    if !stm32_core::list_probes().iter().any(|p| Some(&p.serial) == cfg.serial.as_ref()) {
        cfg.serial = None;
    }
    let cfg = &cfg;
    match stm32_core::connect(cfg) {
        Ok(mut n) => {
            let i = n.info.clone();
            out.log(INFO, format!("ST-LINK SN : {}", i.serial));
            if i.sim {
                out.log(NOTE, "Đang dùng chip ảo STM32F051R8, không phải board thật.");
            } else {
                out.log(INFO, format!("ST-LINK Firmware version : {}", i.probe));
            }
            out.log(INFO, if cfg.jtag { "Connected via JTAG." } else { "Connected via SWD." });
            out.log(INFO, format!("{} Frequency = {}", if cfg.jtag { "JTAG" } else { "SWD" }, khz_text(cfg.khz)));
            out.log(
                INFO,
                match cfg.mode {
                    stm32_core::Mode::Normal => "Connection mode : Normal.",
                    stm32_core::Mode::HotPlug => "Connection mode : HotPlug.",
                    stm32_core::Mode::UnderReset => "Connection mode : Connect Under Reset.",
                },
            );
            if low_power {
                let _ = stm32_core::target::set_dbgmcu(&mut *n.link, &i, i.dev.dbg_cr(), 0x6);
                out.log(INFO, "Debug in Low Power mode enabled.");
            }
            out.log(INFO, format!("Device ID:0x{:03X} ", i.dev_id));
            out.log(INFO, format!("Device flash Size : {}KBytes", i.flash_kb));
            out.log(INFO, format!("Device family :{}", i.dev.family));
            if !matches!(flash::read_protection(&mut *n.link, &n.info), Ok(0)) {
                out.log(WARN, "Read out protection is activated.");
            }
            out.send(Msg::Connected(Box::new(i), n.rev_name()));
            *t = Some(n);
            true
        }
        Err(e) => {
            let s = e.to_string();
            if s.starts_with("No ST-LINK") {
                out.pop(ERR, "No ST-LINK detected");
            } else {
                let why = e.root_cause().to_string();
                if !s.contains(&why) {
                    out.log(ERR, why);
                }
                let hint = if cfg.mode == stm32_core::Mode::UnderReset || s.contains("USB") {
                    ""
                } else {
                    "\nPlease select \"Connect Under Reset\" mode from Target->Settings menu and try again."
                };
                out.pop(ERR, format!("{s}{hint}"));
            }
            out.send(Msg::Lost);
            false
        }
    }
}
