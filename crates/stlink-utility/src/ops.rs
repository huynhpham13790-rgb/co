//! Luồng làm việc với chip: giao diện gửi việc vào hàng đợi, kết quả trả về qua kênh.
use std::sync::mpsc::{channel, Receiver, Sender};
use stm32_core::{flash, flash::OptionBytes, Info, ResetKind, Stage, Target};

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
    /// lần đọc lại của LiveUpdate
    Live(u32, Vec<u8>),
    LiveOff,
    /// số sê-ri ST-LINK và phiên bản firmware của nó
    Firmware(String, String),
    State(bool),
    Core(Box<[u32; 19]>, bool),
    Options(OptionBytes),
    /// nạp xong: thành công hay không
    Programmed(bool),
    Compared(Vec<(u32, Vec<u8>)>),
    /// chip đang chống đọc (true) hoặc khóa ghi, và việc sẽ làm nếu người dùng cho mở khóa
    NeedUnlock(bool, Act),
    AutoStopped,
    /// xong một việc; true là việc đọc nền
    End(bool),
}

/// Một việc ghi flash.
pub type Act = Box<dyn FnOnce(&mut Target, &Out) + Send>;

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
    tx: Sender<(bool, Job)>,
    pub rx: Receiver<Msg>,
    pub busy: usize,
    /// Đang có một lượt đọc nền, không tính là bận để giao diện vẫn thao tác được.
    pub quiet: bool,
}

impl Worker {
    pub fn new(ctx: &egui::Context) -> Self {
        let (jtx, jrx) = channel::<(bool, Job)>();
        let (tx, rx) = channel();
        let out = Out { tx, ctx: ctx.clone() };
        std::thread::spawn(move || {
            let mut t: Option<Target> = None;
            for (quiet, j) in jrx {
                j(&mut t, &out);
                out.send(Msg::End(quiet));
            }
        });
        Worker { tx: jtx, rx, busy: 0, quiet: false }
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
        let _ = self.tx.send((false, Box::new(j)));
    }
    pub fn run_quiet(&mut self, j: impl FnOnce(&mut Option<Target>, &Out) + Send + 'static) {
        self.quiet = true;
        let _ = self.tx.send((true, Box::new(j)));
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
                while v.len() < size {
                    let Ok(b) = t.read_vec(addr.wrapping_add(v.len() as u32), 4) else { break };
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

/// Báo trạng thái nhân. Chip hoặc ST-LINK không còn trả lời thì bỏ kết nối.
pub fn state(slot: &mut Option<Target>, out: &Out) {
    let Some(t) = slot else { return };
    match t.link.halted() {
        Ok(h) => out.send(Msg::State(h)),
        Err(_) if t.link.read32(0xe000_ed00).is_ok() => {}
        Err(_) => {
            *slot = None;
            out.send(Msg::Lost);
            out.pop(ERR, "Connection to device is lost!");
        }
    }
}

/// Một lượt đọc của LiveUpdate. Hỏng thì tắt LiveUpdate, không báo lỗi lặp lại mãi.
pub fn live(slot: &mut Option<Target>, out: &Out, a: u32, n: usize) {
    let Some(t) = slot else { return };
    match t.read_vec(a, n) {
        Ok(v) => out.send(Msg::Live(a, v)),
        Err(e) => {
            out.send(Msg::LiveOff);
            out.pop(ERR, e.to_string());
        }
    }
    state(slot, out);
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

/// Khóa đang cản việc ghi vào các vùng này: mức chống đọc, và có trang nào bị khóa ghi không.
pub fn locks(t: &mut Target, zones: &[(u32, u32)]) -> anyhow::Result<(u8, bool)> {
    // ghi RAM thì khóa flash không liên quan
    if !zones.iter().any(|z| t.is_flash(z.0)) {
        return Ok((0, false));
    }
    let l = flash::read_protection(&mut *t.link, &t.info)?;
    Ok((l, l == 0 && t.write_protected(zones)?))
}
pub fn whole(t: &Target) -> (u32, u32) {
    (0x0800_0000, t.info.flash_kb * 1024)
}

/// Làm một việc ghi flash. Chip đang khóa thì hỏi trước, người dùng đồng ý mới mở khóa rồi làm tiếp.
pub fn guarded(t: &mut Target, out: &Out, zones: &[(u32, u32)], act: Act) {
    match locks(t, zones) {
        Ok((0, false)) => return act(t, out),
        Ok((2, _)) => out.pop(ERR, "Read out protection Level 2 is activated.\nThe chip can not be programmed!"),
        Ok((l, _)) => return out.send(Msg::NeedUnlock(l != 0, act)),
        Err(e) => out.pop(ERR, e.to_string()),
    }
    out.send(Msg::Programmed(false));
}

/// Người dùng đã đồng ý: mở khóa rồi làm nốt việc đang chờ.
pub fn unlocked(t: &mut Target, out: &Out, act: Act) {
    if !matches!(flash::read_protection(&mut *t.link, &t.info), Ok(0)) {
        if !unlock(t, out) {
            return out.send(Msg::Programmed(false));
        }
        out.log(OK, "Read out protection disabled.");
    }
    if !matches!(t.write_protected(&[whole(t)]), Ok(true)) {
        return act(t, out);
    }
    out.log(WARN, "Disabling write protection...");
    match t.without_wrp(|t| act(t, out)) {
        Ok(()) => out.log(OK, "Write protection restored."),
        Err(e) => {
            out.log(ERR, e.root_cause().to_string());
            out.pop(ERR, e.to_string());
            out.send(Msg::Programmed(false));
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
#[derive(Clone, Copy)]
pub struct Plan {
    pub skip_erase: bool,
    pub skip_protect: bool,
    pub verify: bool,
    /// Chạy chương trình sau khi nạp, bằng cách reset này.
    pub reset: Option<ResetKind>,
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
        checksum(t, out, None);
    }
    if let Some(k) = p.reset {
        run_app(t, out, k);
    }
    true
}

pub fn run_app(t: &mut Target, out: &Out, k: ResetKind) {
    match t.link.reset(k, false) {
        Ok(()) => out.log(OK, "Application is now running."),
        Err(_) => out.pop(ERR, "Unable to run application."),
    }
}

/// Tổng các byte của một vùng, None là cả flash.
pub fn checksum(t: &mut Target, out: &Out, zone: Option<(u32, usize)>) {
    let w = whole(t);
    let (a, n) = zone.unwrap_or((w.0, w.1 as usize));
    match t.read_vec(a, n) {
        Ok(v) => {
            let s = v.iter().fold(0u32, |s, &b| s.wrapping_add(b as u32));
            let what = if zone.is_none() { "Flash memory" } else { "Memory" };
            out.log(NOTE, format!("{what} [0x{a:08X}:0x{:08X}] Checksum: 0x{s:08X}", a as usize + n));
        }
        Err(e) => out.pop(ERR, e.to_string()),
    }
}

/// Vùng cần điền phải nằm trọn trong flash, hoặc từ RAM trở lên.
pub fn can_fill(flash_kb: u32, a: u32, n: usize) -> bool {
    let end = a as u64 + n as u64;
    if a >= 0x2000_0000 { end <= 1 << 32 } else { a >= 0x0800_0000 && end <= 0x0800_0000 + flash_kb as u64 * 1024 }
}

/// Nối với chip và ghi đủ các dòng nhật ký như bản gốc.
pub fn connect(t: &mut Option<Target>, out: &Out, cfg: &stm32_core::ConnectCfg, reset: ResetKind, low_power: bool) -> bool {
    *t = None;
    // đầu nạp đã lưu không còn cắm thì dùng cái đang có
    let mut cfg = cfg.clone();
    if !stm32_core::list_probes().iter().any(|p| Some(&p.serial) == cfg.serial.as_ref()) {
        cfg.serial = None;
    }
    let cfg = &cfg;
    match stm32_core::target::connect_with(cfg, reset) {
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

#[cfg(test)]
pub mod tests {
    use super::*;
    use stm32_core::{sim::Sim, target::sim_target, Image};

    pub const FLASH: u32 = 0x0800_0000;
    pub fn chip() -> Target {
        sim_target(Sim::f051r8())
    }
    /// Đặt mức chống đọc và byte WRP đầu tiên.
    pub fn lock(t: &mut Target, level: u8, wrp: u8) {
        let mut o = flash::read_options(&mut *t.link, &t.info).unwrap();
        o.set_level(t.info.dev_id, level);
        o.wrp[0] = wrp;
        flash::write_options(&mut *t.link, &t.info, &o).unwrap();
    }
    fn out() -> (Out, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Out { tx, ctx: Default::default() }, rx)
    }
    fn plan() -> Plan {
        Plan { skip_erase: false, skip_protect: false, verify: true, reset: Some(ResetKind::System), full_sum: false }
    }
    /// Chạy như hộp Download: hỏi mở khóa thì đồng ý. Trả về (có hỏi không, kết quả nạp).
    fn download(t: &mut Target, img: &Image) -> (Option<bool>, bool) {
        let (o, rx) = out();
        let i = img.clone();
        guarded(t, &o, &[(img.start(), img.len() as u32)], Box::new(move |t, o| {
            let ok = program(t, &i, plan(), o);
            o.send(Msg::Programmed(ok));
        }));
        let mut asked = None;
        let mut done = false;
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::NeedUnlock(read, act) => {
                    asked = Some(read);
                    unlocked(t, &o, act);
                }
                Msg::Programmed(ok) => done = ok,
                _ => {}
            }
        }
        (asked, done)
    }

    #[test]
    fn programming_goes_on_after_unlocking() {
        let img = Image::from_segs(vec![(FLASH, (0..=255).collect())]).unwrap();
        let mut t = chip();
        assert_eq!(download(&mut t, &img), (None, true));
        lock(&mut t, 0, 0xfe);
        assert_eq!(download(&mut t, &img), (Some(false), true));
        assert!(t.write_protected(&[(FLASH, 1)]).unwrap(), "khóa ghi phải được trả lại");
        lock(&mut t, 1, 0xfe);
        assert_eq!(download(&mut t, &img), (Some(true), true));
        assert_eq!(flash::read_protection(&mut *t.link, &t.info).unwrap(), 0);
        assert_eq!(t.compare(&img, &mut |_, _| {}).unwrap(), None);
        // RAM vẫn ghi được khi flash bị khóa
        lock(&mut t, 1, 0xff);
        assert_eq!(locks(&mut t, &[(0x2000_0000, 4)]).unwrap(), (0, false));
    }

    #[test]
    fn checksum_covers_only_the_zone() {
        let mut t = chip();
        t.program(&Image::from_segs(vec![(FLASH, vec![1, 2, 3, 4])]).unwrap(), Default::default(), &mut |_, _| {}).unwrap();
        let sum = |t: &mut Target, z| {
            let (o, rx) = out();
            checksum(t, &o, z);
            match rx.try_recv() {
                Ok(Msg::Log(s, ..)) => s,
                _ => panic!(),
            }
        };
        assert_eq!(sum(&mut t, Some((FLASH + 1, 2))), "Memory [0x08000001:0x08000003] Checksum: 0x00000005");
        assert!(sum(&mut t, None).ends_with(&format!("0x{:08X}", 10 + 0xff * (0x1_0000 - 4))));
    }

    #[test]
    fn fill_range() {
        assert!(can_fill(64, FLASH, 0x1_0000) && can_fill(64, 0x2000_0000, 16));
        assert!(!can_fill(64, FLASH + 1, 0x1_0000) && !can_fill(64, 0, 16) && !can_fill(64, 0x07ff_fff0, 32));
        assert!(!can_fill(64, 0xffff_fff0, 32));
    }
}
