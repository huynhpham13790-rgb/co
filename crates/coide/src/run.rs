//! Build, nạp chip, xóa chip và mở/đóng phiên debug. Việc nặng chạy ở luồng nền.
use crate::{
    build::{self, Job, Kind},
    config,
    debug::{self, Op, Session, Stop},
    model, Act, App, View,
};
use anyhow::{Context, Result};
use std::{collections::HashMap, path::PathBuf, sync::mpsc};
use stm32_core::{dwarf::Dbg, target::Mode, ConnectCfg, Image, ProgOpts, ResetKind, Target};
use winkit::{MsgBox, MsgIcon};

/// Thông số kết nối và nạp, đọc từ tab Debugger/Download.
#[derive(Clone)]
struct Flash {
    chip: String,
    elf: PathBuf,
    dir: PathBuf,
    adapter: String,
    port: String,
    khz: u32,
    erase: &'static str,
    reset: String,
    verify: bool,
    algo: String,
}
impl Flash {
    fn connect(&self) -> Result<Target> {
        let mode = if self.reset == "HWRESET" { Mode::UnderReset } else { Mode::Normal };
        stm32_core::connect(&ConnectCfg { serial: None, mode, khz: self.khz, jtag: self.port == "JTAG", chip: Some(self.chip.clone()) })
    }
    fn line(&self, what: &str) -> String {
        let hz = self.khz * 1000;
        let base = format!("--adapter-name={} --port={} --adapter-clk={hz}", self.adapter, self.port);
        let drv = format!("--driver=\"{}\"", model::repo_root().join("flash").join(&self.algo).display());
        let s = if what == "erase" { format!("coflash erase {} {base} {drv}", self.chip) } else { format!("coflash program {} \"{}\" {base} --erase={} --reset={} {drv}", self.chip, self.elf.display(), self.erase, self.reset) };
        format!("{}>{s}", self.dir.display())
    }
}
fn khz(s: &str) -> u32 {
    let n: f32 = s.trim_end_matches(['M', 'K', 'm', 'k']).parse().unwrap_or(1.0);
    (n * if s.to_uppercase().ends_with('K') { 1.0 } else { 1000.0 }) as u32
}

const NO_LINK: &str = "Connect failed, check config and cable connection";
/// Dòng đầu là câu của bản gốc, dòng sau là nguyên nhân thật.
fn told(e: &anyhow::Error) -> String {
    let why: Vec<String> = e.chain().skip(1).map(|c| c.to_string()).collect();
    format!("Error: {e}{}", if why.is_empty() { String::new() } else { format!("\n       {}", why.join(": ")) })
}

impl App {
    pub fn gcc(&self) -> Option<PathBuf> {
        self.cfg.gcc.clone().filter(|d| build::is_gcc_home(d)).or_else(build::find_gcc)
    }
    fn job(&self, rebuild: bool) -> Option<Job> {
        let p = self.proj.as_ref()?;
        let link = model::repo_root().parent()?.join("ProgramData").join(p.name());
        Some(Job::new(p, &config::family(self), &self.gcc().unwrap_or_default(), &link, rebuild))
    }
    fn ready(&mut self) -> bool {
        let info = |t: &str, s: &str| Some(MsgBox::new(MsgIcon::Info, t, s));
        if self.busy || self.debugging {
            return false;
        }
        let Some(p) = &self.proj else {
            self.msg = info("No Project", "You have not created a project, please create a project first.");
            return false;
        };
        if p.device().1.is_empty() {
            self.msg = info("No Chip Selected", "You have not selected a chip, please select a chip first.");
            return false;
        }
        true
    }
    pub fn build(&mut self, rebuild: bool, then: Option<Act>) {
        if !self.ready() {
            return;
        }
        if self.gcc().is_none() {
            self.warn("Warning", "You have not configured the gcc tool chain path, please configure it.");
            self.dlg = Some(crate::dialogs::Dlg::toolchain(self));
            return;
        }
        if let Some(t) = self.pages.iter().find_map(|p| if let crate::Page::Config(c) = p { c.bad_mem() } else { None }) {
            return self.error("Configuration", format!("{t}\n\nSửa lại trong tab Link rồi build."));
        }
        let v = self.dirty();
        self.save_then(v, Box::new(move |a| a.build_now(rebuild, then)));
    }
    pub fn clean(&mut self) {
        let Some(job) = self.job(false) else { return };
        self.con.reset("Build");
        self.show_view(View::Console);
        build::clean(&job, &mut |l| self.con.add(&l.text, l.kind));
    }
    fn build_now(&mut self, rebuild: bool, then: Option<Act>) {
        // hỏi lưu file có thể kéo dài, trong lúc đó mọi thứ có thể đã đổi
        if !self.ready() {
            return;
        }
        self.save_project();
        let Some(job) = self.job(rebuild) else { return };
        self.con.reset("Build");
        self.show_view(View::Console);
        self.busy = true;
        let (tx, rx) = mpsc::channel::<build::Line>();
        let post = self.post.clone();
        // gom nhiều dòng một lần để giao diện không phải vẽ lại từng dòng
        std::thread::spawn(move || {
            let mut marks: HashMap<PathBuf, Vec<(usize, bool, String)>> = HashMap::new();
            while let Ok(l) = rx.recv() {
                let mut v = vec![l];
                std::thread::sleep(std::time::Duration::from_millis(15));
                v.extend(rx.try_iter());
                for l in &v {
                    if let Some((_, _, f, n)) = build::link_at(&l.text).filter(|_| l.kind != Kind::Norm) {
                        let msg = l.text.split_once("error:").or(l.text.split_once("warning:")).map_or("", |x| x.1).trim();
                        marks.entry(model::normal(std::path::Path::new(f))).or_default().push((n as usize - 1, l.kind == Kind::Warn, msg.into()));
                    }
                }
                post.send(move |a| v.into_iter().for_each(|l| a.con.add(&l.text, l.kind)));
            }
            post.send(move |a| {
                a.files().for_each(|f| f.marks = marks.get(&f.path).cloned().unwrap_or_default());
                a.marks = marks;
            });
        });
        let post = self.post.clone();
        std::thread::spawn(move || {
            let ok = build::build(&job, &mut |l| drop(tx.send(l)));
            drop(tx);
            // chờ luồng gom dòng gửi nốt
            std::thread::sleep(std::time::Duration::from_millis(60));
            post.send(move |a| {
                a.busy = false;
                if let Some(f) = then.filter(|_| ok) {
                    f(a);
                }
            });
        });
    }

    fn flash(&self) -> Option<Flash> {
        let p = self.proj.as_ref()?;
        let d = |k: &str, or: &str| match p.opt("Debug", k) {
            "" => or.to_string(),
            s => s.to_string(),
        };
        Some(Flash {
            chip: p.device().1,
            elf: self.job(false)?.elf(),
            dir: p.dir.clone(),
            adapter: d("adapter", "ST-Link"),
            port: d("debugMode", "SWD"),
            khz: khz(&d("clockDiv", "1M")),
            erase: match p.opt("Debug", "downloadFuction") {
                "Erase Full Chip" => "full",
                "Do not Erase" => "none",
                _ => "affected",
            },
            reset: d("resetMode", "SYSRESETREQ"),
            verify: p.on("Debug", "verify"),
            algo: d("defaultAlgorithm", ""),
        })
    }
    fn in_ram(&self) -> bool {
        self.proj.as_ref().and_then(|p| p.target().kid("BuildOption")?.kid("Link")?.kid("MemoryAreas")).is_some_and(|m| m.get("debugInFlashNotRAM") == "0")
    }
    fn flash_console(&mut self, f: &Flash, what: &str) {
        self.con.reset("Flash download infomation");
        self.con.add("", Kind::Norm);
        self.con.add(&f.line(what), Kind::Norm);
        self.show_view(View::Console);
        self.busy = true;
    }
    pub fn download(&mut self, then: Option<Act>) {
        if !self.ready() {
            return;
        }
        if self.in_ram() {
            self.msg = Some(MsgBox::new(MsgIcon::Info, "Tip", "Download function is not enable when debugging in ram.\nclick \"debug\" directly to start debugging in ram"));
            return;
        }
        let Some(f) = self.flash() else { return };
        self.flash_console(&f, "program");
        let post = self.post.clone();
        std::thread::spawn(move || {
            let say = |s: String, k| post.send(move |a| a.con.add(&s, k));
            let r = (|| -> Result<()> {
                let img = Image::load(&f.elf, 0x0800_0000).with_context(|| format!("can not open {}, please build the project first", f.elf.display()))?;
                let mut t = f.connect().context(NO_LINK)?;
                t.link.reset(ResetKind::System, true)?;
                let mut last = None;
                t.program(&img, ProgOpts { skip_erase: f.erase == "none", chip_erase: f.erase == "full", verify: f.verify }, &mut |s, p| {
                    if p >= 1.0 && last != Some(s) {
                        last = Some(s);
                        say(format!("{s:?}: done"), Kind::Norm);
                    }
                })?;
                t.link.reset(ResetKind::System, false)
            })();
            let ok = r.is_ok();
            if let Err(e) = r {
                say(told(&e), Kind::Err);
            }
            post.send(move |a| {
                a.busy = false;
                match then {
                    Some(t) if ok => t(a),
                    Some(_) => a.con.add("Program Download Failed !", Kind::Err),
                    None => {}
                }
            });
        });
    }
    pub fn erase(&mut self) {
        if !self.ready() {
            return;
        }
        if self.in_ram() {
            self.msg = Some(MsgBox::new(MsgIcon::Info, "tip", "when debugging in ram ,erasing is not enable"));
            return;
        }
        let Some(f) = self.flash() else { return };
        self.flash_console(&f, "erase");
        let post = self.post.clone();
        std::thread::spawn(move || {
            let r = f.connect().context(NO_LINK).and_then(|mut t| {
                t.link.halt()?;
                t.erase_all()
            });
            post.send(move |a| {
                a.busy = false;
                match r {
                    Ok(()) => a.con.add("Erase: done", Kind::Norm),
                    Err(e) => a.con.add(&told(&e), Kind::Err),
                }
            });
        });
    }

    // ---------------------------------------------------------------- debug
    pub fn start_debug(&mut self) {
        if !self.ready() {
            return;
        }
        if self.in_ram() {
            self.msg = Some(MsgBox::new(MsgIcon::Info, "Debug", "Bản Linux chưa hỗ trợ Debug in RAM. Chọn Debug in Flash trong tab Link."));
            return;
        }
        let p = self.proj.as_ref().unwrap();
        let (auto, load) = (p.opt("Debug", "CompileBeforeDebug") != "0", p.opt("Debug", "autoDownload") != "0");
        let go: Act = if load { Box::new(|a| a.download(Some(Box::new(|a| a.attach())))) } else { Box::new(|a| a.attach()) };
        if auto { self.build(false, Some(go)) } else { go(self) }
    }
    fn attach(&mut self) {
        let Some(f) = self.flash() else { return };
        let p = self.proj.as_ref().unwrap();
        let (to_main, semi) = (p.on("Debug", "runToMain"), p.on("Debug", "ifSemihost"));
        let gcc = self.gcc().unwrap_or_default();
        self.dv.gen += 1;
        let gen = self.dv.gen;
        self.busy = true;
        let post = self.post.clone();
        std::thread::spawn(move || {
            let r = (|| -> Result<(Session, Vec<debug::Periph>)> {
                let dbg = Dbg::load(&f.elf)?;
                let t = f.connect()?;
                let asm = debug::disassemble(&gcc, &f.elf, &dbg);
                let per = debug::svd_file(&model::repo_root().join("svd"), &f.chip).and_then(|s| debug::svd(&s).ok()).unwrap_or_default();
                let p = post.clone();
                let semi: Option<Box<dyn FnMut(String) + Send>> = semi.then(|| {
                    let b: Box<dyn FnMut(String) + Send> = Box::new(move |s: String| p.send(move |a| a.semi.push(&s)));
                    b
                });
                let p = post.clone();
                let mut s = Session::start(t, dbg, f.elf.clone(), to_main, semi, move |st| p.send(move |a| a.halted(gen, st)));
                s.disasm = asm;
                Ok((s, per))
            })();
            post.send(move |a| {
                a.busy = false;
                match r {
                    Ok((s, per)) => {
                        a.ses = Some(s);
                        a.dv.per = per;
                        a.enter_debug();
                    }
                    Err(e) => {
                        a.error("Remote communication error :", format!("Device not found!\nCheck the adapter connection or the debug configration and restart debugging.\n\n{e:#}"));
                    }
                }
            });
        });
    }
    fn enter_debug(&mut self) {
        self.pages.retain(|p| !matches!(p, crate::Page::Config(_)));
        self.cur = self.cur.min(self.pages.len().saturating_sub(1));
        self.debugging = true;
        self.semi.reset("");
        self.dv.reset();
        for v in [View::Disassembly, View::Variables, View::Debug] {
            self.show_view(v);
        }
        self.push_bps();
        if let Some(s) = &mut self.ses {
            s.op(Op::Reset);
        }
    }
    pub fn end_debug(&mut self) {
        if let Some(s) = self.ses.take() {
            s.finish();
        }
        self.dv.gen += 1;
        self.dv.pc = None;
        self.debugging = false;
    }
    /// CPU vừa dừng: cập nhật thanh ghi, ngăn xếp và nhảy tới dòng đang đứng.
    fn halted(&mut self, gen: u32, st: Stop) {
        if gen != self.dv.gen {
            return;
        }
        let Some(s) = &mut self.ses else { return };
        s.stopped(&st);
        self.dv.follow = true;
        if let Some(e) = st.error {
            self.error("Remote communication error :", e);
        }
        self.show_frame();
    }
    /// Đưa editor tới dòng của khung ngăn xếp đang chọn.
    pub fn show_frame(&mut self) {
        let at = self.ses.as_ref().and_then(|s| s.cur()).and_then(|f| Some((PathBuf::from(f.file.clone()?), f.line)));
        self.dv.pc = None;
        let Some((f, l)) = at.filter(|x| x.0.is_file() && x.1 > 0) else { return };
        let f = model::normal(&f);
        self.dv.pc = Some((f.clone(), l as usize - 1));
        self.open_file(&f, Some(l as usize - 1));
    }
    /// Gửi danh sách breakpoint đang bật xuống phiên debug, và lưu lại.
    pub fn push_bps(&mut self) {
        self.store();
        let Some(s) = &self.ses else { return };
        let mut v: Vec<u32> = if self.cfg.skip_bps { vec![] } else { self.cfg.bps.iter().filter(|b| b.on).filter_map(|b| Some(s.dbg.addr_of(&b.file.to_string_lossy(), b.line as u32 + 1)?.0)).collect() };
        v.sort();
        v.dedup();
        let (n, max) = (v.len(), s.slots);
        s.set_bps(v);
        if n > max {
            self.warn("Breakpoints", format!("Cannot insert hardware breakpoint. You may have requested too many hardware breakpoints.\n\nChip này chỉ có {max} breakpoint phần cứng, các điểm sau đó sẽ không dừng."));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn failed_connection_says_why() {
        let e = anyhow::anyhow!("Permission denied").context("USB").context(super::NO_LINK);
        assert_eq!(super::told(&e), "Error: Connect failed, check config and cable connection\n       USB: Permission denied");
        assert_eq!(super::told(&anyhow::anyhow!("x")), "Error: x");
    }
    #[test]
    fn clock_text() {
        assert_eq!([super::khz("2M"), super::khz("1M"), super::khz("500K")], [2000, 1000, 500]);
    }
}
