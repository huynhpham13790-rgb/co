//! ST-LINK_CLI cho Linux: cùng tên lệnh và thông báo với bản 3.1.0 của ST.
use anyhow::{bail, Context, Result};
use std::{io::Write, path::Path, time::Instant};
use stm32_core::{connect, flash, list_probes, ConnectCfg, Image, Mode, ProgOpts, ResetKind, Stage, Target};

const HELP: &str = "\
STM32 ST-LINK CLI (bản Linux)
STM32 ST-LINK Command Line Interface

Usage : ST-LINK_CLI [Command_1][Arguments_1][Command_2][Arguments_2]...

- Core commands --------------------------------------------------------
-c [SWD|JTAG] [SN=<sn>] [FREQ=<kHz>] [UR|HOTPLUG]   Connect to the device
-List     List the corresponding firmware version and the unique Serial Number
-r8  <Address> <NumBytes>       Read memory (8 bit)
-r32 <Address> <NumBytes>       Read memory (32 bit)
-w8  <Address> <Data>           Write 8-bit data
-w32 <Address> <Data>           Write 32-bit data
-Rst      System reset
-HardRst  Hardware reset
-Run [<Address>]                Set the program counter and run
-Halt     Halt core
-Step     Step core
-SCore    Get Core status
-CoreReg  Read Core registers
-TVolt    Display target voltage
-Cksum <File> | <Address> <Size>  Generates a checksum value
-Dump <Address> <Size> <File>   Read target memory and save it in a file
-CmpFile <File> [<Address>]     Compare device memory with a file

- Flash commands -------------------------------------------------------
-ME       Full chip erase
-SE <Start_Sector> [<End_Sector>]  Erase flash sector(s)
-P <File> [<Address>] [Skip_Erase]  Load file (.bin .hex .srec .s19 .elf)
-V [while_programming|after_programming]  Verify the programming operation

- Option bytes commands ------------------------------------------------
-rOB      Display all option bytes
-OB [RDP=<Level>] [IWDG_SW=<0|1>] [nRST_STOP=<0|1>] [nRST_STDBY=<0|1>] [nBoot1=<0|1>] [VDDA=<0|1>]
    [Data0=<Value>] [Data1=<Value>] [WRP=<Value>]

-Q        Enable quiet mode. No progress bar displayed
--chip-ao Dùng chip ảo STM32F051R8 (không cần board)
";

fn num(s: &str) -> Result<u32> {
    let r = s.strip_prefix("0x").or(s.strip_prefix("0X")).map_or_else(|| s.parse().or_else(|_| u32::from_str_radix(s, 16)), |h| u32::from_str_radix(h, 16));
    r.with_context(|| format!("Argument error: {s}"))
}

/// Tách dòng lệnh thành từng lệnh kèm tham số.
fn split(args: &[String]) -> Vec<(String, Vec<String>)> {
    let mut v: Vec<(String, Vec<String>)> = vec![];
    for a in args {
        match a.strip_prefix('-') {
            Some(c) if !c.is_empty() && !c.starts_with('-') => v.push((c.to_lowercase(), vec![])),
            _ => {
                if let Some(l) = v.last_mut() {
                    l.1.push(a.clone());
                }
            }
        }
    }
    v
}

struct Cli {
    cfg: ConnectCfg,
    t: Option<Target>,
    quiet: bool,
    verify: bool,
}

impl Cli {
    fn target(&mut self) -> Result<&mut Target> {
        if self.t.is_none() {
            let t = connect(&self.cfg)?;
            println!("ST-LINK SN : {}", t.info.serial);
            println!("ST-LINK Firmware version : {}", t.info.probe);
            println!("Connected via {}.", if self.cfg.jtag { "JTAG" } else { "SWD" });
            println!("SWD Frequency = {}K.", self.cfg.khz);
            if let Some(v) = t.info.voltage {
                println!("Target voltage = {v:.1} V.");
            }
            println!(
                "Connection mode : {}.",
                match self.cfg.mode {
                    Mode::Normal => "Normal",
                    Mode::HotPlug => "HotPlug",
                    Mode::UnderReset => "Connect Under Reset",
                }
            );
            println!("Device ID:0x{:03X} \nDevice flash Size : {} Kbytes\nDevice family :{}\n", t.info.dev_id, t.info.flash_kb, t.info.dev.family);
            self.t = Some(t);
        }
        Ok(self.t.as_mut().unwrap())
    }

    fn run(&mut self, c: &str, a: &[String]) -> Result<()> {
        let arg = |i: usize| a.get(i).map(|s| s.as_str()).context("Argument error. Use -? for help.");
        match c {
            "?" | "h" | "help" => print!("{HELP}"),
            "q" => self.quiet = true,
            "v" => {} // xử lý trước, vì -V đứng sau -P
            "nolog" | "log" | "noprompt" => {}
            "list" => {
                let l = list_probes();
                if l.is_empty() {
                    bail!("No ST-LINK detected!");
                }
                for (i, p) in l.iter().enumerate() {
                    println!("ST-LINK Probe {i}:\n     SN: {}\n     FW: {}", p.serial, stm32_core::stlink_v2::version(&p.serial).ok().flatten().map_or(p.name.clone(), |v| v.to_string()));
                }
            }
            "c" => {
                for x in a {
                    let u = x.to_uppercase();
                    match u.as_str() {
                        "SWD" => self.cfg.jtag = false,
                        "JTAG" => self.cfg.jtag = true,
                        "UR" => self.cfg.mode = Mode::UnderReset,
                        "HOTPLUG" => self.cfg.mode = Mode::HotPlug,
                        _ => {
                            if let Some(s) = u.strip_prefix("SN=") {
                                self.cfg.serial = Some(s.into());
                            } else if let Some(f) = u.strip_prefix("FREQ=") {
                                self.cfg.khz = num(f)?;
                            }
                        }
                    }
                }
                self.target()?;
            }
            "me" => {
                println!("Full chip erase...");
                self.target()?.erase_all()?;
                println!("Flash memory erased.");
            }
            "se" => {
                let (from, to) = (num(arg(0)?)? as usize, a.get(1).map_or(num(arg(0)?), |s| num(s))? as usize);
                let t = self.target()?;
                let pages = t.info.dev.pages(t.info.flash_kb);
                for i in from..=to {
                    let (p, n) = *pages.get(i).context("Error occured during erase operation!")?;
                    t.erase_page(p, n)?;
                    println!("Memory Sector @0x{p:08X} erased");
                }
            }
            "p" => {
                let path = arg(0)?.to_string();
                let base = a.get(1).filter(|s| !s.eq_ignore_ascii_case("skip_erase")).map_or(Ok(0x0800_0000), |s| num(s))?;
                let skip = a.iter().any(|s| s.eq_ignore_ascii_case("skip_erase"));
                println!("Loading file...");
                let img = Image::load(Path::new(&path), base)?;
                let (verify, quiet) = (self.verify, self.quiet);
                let t = self.target()?;
                if flash::read_protection(&mut *t.link, &t.info)? != 0 {
                    bail!("Read out protection is activated");
                }
                println!("Flash Programming:\n  File : {path}\n  Address : 0x{:08X}\nMemory programming...", img.start());
                let start = Instant::now();
                let mut last = 101;
                t.program(&img, ProgOpts { skip_erase: skip, verify, chip_erase: false }, &mut |s, f| {
                    let p = (f * 100.0) as i32;
                    if !quiet && s == Stage::Program && p != last {
                        last = p;
                        print!("\r {} {p}%", "\u{2588}".repeat(p as usize / 2));
                        let _ = std::io::stdout().flush();
                    }
                })?;
                if !quiet {
                    println!();
                }
                let d = start.elapsed();
                println!("Memory programmed in {}s and {}ms.", d.as_secs(), d.subsec_millis());
                if verify {
                    println!("Verification...OK");
                }
                println!("Programmed memory Checksum: 0x{:08X}\nProgramming Complete.", img.checksum());
            }
            "r8" | "r32" => {
                let (at, n) = (num(arg(0)?)?, num(arg(1)?)? as usize);
                let d = self.target()?.read_vec(at, n)?;
                for (i, l) in d.chunks(16).enumerate() {
                    let w: Vec<String> = if c == "r8" { l.iter().map(|b| format!("{b:02X}")).collect() } else { l.chunks(4).map(|w| w.iter().rev().map(|b| format!("{b:02X}")).collect()).collect() };
                    println!("0x{:08X} : {}", at + 16 * i as u32, w.join(" "));
                }
            }
            "w8" | "w32" => {
                let (at, v) = (num(arg(0)?)?, num(arg(1)?)?);
                self.target()?.patch(at, &v.to_le_bytes()[..if c == "w8" { 1 } else { 4 }])?;
                println!("0x{v:08X} written @0x{at:08X}");
            }
            "dump" => {
                let (at, n, p) = (num(arg(0)?)?, num(arg(1)?)? as usize, arg(2)?.to_string());
                println!("Dumping memory ...\nAddress = 0x{at:08X}\nMemory Size = 0x{n:08X}\n");
                let d = self.target()?.read_vec(at, n)?;
                Image { segs: vec![(at, d)] }.save(Path::new(&p))?;
                println!("Dumping memory to {p} succeded");
            }
            "cmpfile" => {
                let img = Image::load(Path::new(arg(0)?), a.get(1).map_or(Ok(0x0800_0000), |s| num(s))?)?;
                match self.target()?.compare(&img, &mut |_, _| {})? {
                    None => println!("No difference found.\nThis file is already downloaded"),
                    Some(x) => bail!("1st difference found @: 0x{x:08X}"),
                }
            }
            "cksum" => {
                let s = match (arg(0)?, a.get(1)) {
                    (at, Some(n)) if num(at).is_ok() => {
                        let (at, n) = (num(at)?, num(n)? as usize);
                        self.target()?.read_vec(at, n)?.iter().fold(0u32, |x, &b| x.wrapping_add(b as u32))
                    }
                    (f, _) => Image::load(Path::new(f), 0)?.checksum(),
                };
                println!("Checksum : 0x{s:08X}");
            }
            "rst" | "hardrst" => {
                let k = if c == "rst" { ResetKind::System } else { ResetKind::Hardware };
                self.target()?.link.reset(k, false)?;
                println!("{}", if c == "rst" { "MCU Reset." } else { "Hard reset is performed." });
            }
            "run" => {
                let at = a.first().map(|s| num(s)).transpose()?;
                let t = self.target()?;
                match at {
                    // địa chỉ bảng vector: lấy SP và PC từ đó
                    Some(v) => {
                        t.link.halt()?;
                        let (sp, pc) = (t.link.read32(v)?, t.link.read32(v + 4)?);
                        t.link.set_reg(13, sp)?;
                        t.link.set_reg(15, pc)?;
                        t.link.run()?;
                    }
                    None => t.link.reset(ResetKind::System, false)?,
                }
                println!("Application is running.");
            }
            "halt" => {
                self.target()?.link.halt()?;
                println!("Core is Halted");
            }
            "step" => {
                let t = self.target()?;
                t.link.halt()?;
                t.link.step()?;
                println!("PC = 0x{:08X}", t.link.reg(15)?);
            }
            "score" => println!("{}", if self.target()?.link.halted()? { "Core is Halted" } else { "Core is Running." }),
            "corereg" => {
                let t = self.target()?;
                t.link.halt()?;
                for (i, n) in ["R0", "R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9", "R10", "R11", "R12", "R13", "R14", "PC", "xPSR", "MSP", "PSP"].iter().enumerate() {
                    println!("{n:4} = 0x{:08X}", t.link.reg(i as u8)?);
                }
            }
            "tvolt" => println!("Target voltage: {}", self.target()?.info.voltage.map_or("?".into(), |v| format!("{v:.2} V"))),
            "rob" => {
                let t = self.target()?;
                let o = flash::read_options(&mut *t.link, &t.info)?;
                println!("Option bytes:\nRDP        : Level {}", o.level(t.info.dev_id));
                for (i, n) in [(0, "IWDG_SW"), (1, "nRST_STOP"), (2, "nRST_STDBY"), (4, "nBoot1"), (5, "VDDA"), (6, "nRAM_Parity")] {
                    println!("{n:11}: {}", o.user >> i & 1);
                }
                println!("Data0      : 0x{:02X}\nData1      : 0x{:02X}\nWRP        : 0x{:08X}", o.data[0], o.data[1], u32::from_le_bytes(o.wrp));
            }
            "ob" => {
                let t = self.target()?;
                let mut o = flash::read_options(&mut *t.link, &t.info)?;
                for x in a {
                    let (k, v) = x.split_once('=').context("Argument error. Use -? for help.")?;
                    let v = num(v)?;
                    let mut bit = |b: u8| o.user = o.user & !(1 << b) | ((v & 1) as u8) << b;
                    match k.to_lowercase().as_str() {
                        "rdp" if v == 2 => bail!("Bản Linux không cho ghi RDP Level 2 vì chip sẽ bị khóa vĩnh viễn"),
                        "rdp" => o.set_level(t.info.dev_id, v as u8),
                        "iwdg_sw" => bit(0),
                        "nrst_stop" => bit(1),
                        "nrst_stdby" => bit(2),
                        "nboot1" => bit(4),
                        "vdda" => bit(5),
                        "data0" => o.data[0] = v as u8,
                        "data1" => o.data[1] = v as u8,
                        "wrp" => o.wrp = v.to_le_bytes(),
                        _ => bail!("Argument error: {k}"),
                    }
                }
                flash::write_options(&mut *t.link, &t.info, &o)?;
                println!("Option bytes updated successfully.");
            }
            _ => bail!("Argument error: -{c}. Use -? for help."),
        }
        Ok(())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--chip-ao") {
        std::env::set_var("STM32_CHIP_AO", "1");
    }
    let cmds = split(&args.into_iter().filter(|a| a != "--chip-ao").collect::<Vec<_>>());
    if cmds.is_empty() {
        print!("{HELP}");
        return;
    }
    let mut cli = Cli { cfg: ConnectCfg::default(), t: None, quiet: cmds.iter().any(|c| c.0 == "q"), verify: cmds.iter().any(|c| c.0 == "v") };
    for (c, a) in &cmds {
        if let Err(e) = cli.run(c, a) {
            eprintln!("{e:#}");
            // exit() bỏ qua Drop, mà Drop mới là chỗ thả chip chạy tiếp
            drop(cli.t.take());
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn arguments_follow_their_command() {
        let v: Vec<String> = ["-c", "SWD", "UR", "-P", "a.hex", "0x08000000", "-V", "-Rst"].map(String::from).to_vec();
        let c = super::split(&v);
        assert_eq!(c[0], ("c".into(), vec!["SWD".to_string(), "UR".into()]));
        assert_eq!(c[1].1, ["a.hex", "0x08000000"]);
        assert_eq!(c.len(), 4);
        assert_eq!(super::num("0x10").unwrap(), 16);
        assert_eq!(super::num("4096").unwrap(), 4096);
    }
}
