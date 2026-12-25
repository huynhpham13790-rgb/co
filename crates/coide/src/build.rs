//! Dịch project bằng arm-none-eabi-gcc và in log đúng dạng Console "Build" của CoIDE 1.7.8.
use crate::model::{normal, num, Project};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Command,
    time::{Instant, SystemTime},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Norm,
    Err,
    Warn,
}
pub struct Line {
    pub text: String,
    pub kind: Kind,
}

/// Mọi thứ cần để build, tách khỏi Project để chạy ở luồng khác.
pub struct Job {
    pub gcc_home: PathBuf,
    pub name: String,
    pub dir: PathBuf,
    pub out: PathBuf,
    /// Nơi đặt linker script sinh tự động.
    pub link_dir: PathBuf,
    pub ld: String,
    pub sources: Vec<PathBuf>,
    pub cflags: Vec<String>,
    pub defines: Vec<String>,
    pub includes: Vec<PathBuf>,
    pub lflags: Vec<String>,
    pub lib: bool,
    pub hex: bool,
    pub bin: bool,
    pub before: Vec<String>,
    pub after: Vec<String>,
    pub rebuild: bool,
}

fn cpu(family: &str) -> &'static str {
    let f = family.to_uppercase();
    match () {
        _ if f.contains("M0+") || f.contains("M0PLUS") => "cortex-m0plus",
        _ if f.contains("M3") => "cortex-m3",
        _ if f.contains("M4") => "cortex-m4",
        _ => "cortex-m0",
    }
}
fn opt_level(p: &Project) -> &'static str {
    match p.opt("Compile", "OptimizationLevel") {
        "1" => "-O1",
        "2" => "-O2",
        "3" => "-O3",
        "4" => "-Os",
        _ => "-O0",
    }
}
fn split(s: &str) -> Vec<String> {
    s.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}
fn fpu(p: &Project, family: &str) -> Vec<String> {
    // bản gốc ghi UseFPU, bản này ghi thêm FPU để phân biệt softfp và hard
    let fpu = Some(p.opt("Compile", "FPU")).filter(|s| !s.is_empty()).unwrap_or(p.opt("Compile", "UseFPU"));
    let abi = match fpu {
        "1" => "softfp",
        "2" => "hard",
        _ => return vec![],
    };
    if cpu(family) != "cortex-m4" {
        return vec![];
    }
    vec!["-mfpu=fpv4-sp-d16".into(), format!("-mfloat-abi={abi}")]
}

pub fn cflags(p: &Project, family: &str) -> Vec<String> {
    let mut v = vec![format!("-mcpu={}", cpu(family))];
    v.extend(fpu(p, family));
    v.extend(["-mthumb", "-Wall", "-ffunction-sections", "-g", opt_level(p)].map(String::from));
    v.extend(split(p.opt("Compile", "UserEditCompiler")));
    v
}
pub const LIBS: [&str; 5] = ["Not use C Library", "Use base C Library", "Use nano C Library", "Semihosting", "Retarget"];

/// Cờ linker như ô Linker Control String.
pub fn lflags(p: &Project, family: &str) -> Vec<String> {
    let mut v = vec![format!("-mcpu={}", cpu(family))];
    v.extend(fpu(p, family));
    v.extend(["-mthumb", "-g"].map(String::from));
    if p.opt("Link", "nostartfiles") != "0" {
        v.push("-nostartfiles".into());
    }
    v.push(format!("-Map={}.map", p.opt("Output", "Name")));
    v.push(opt_level(p).into());
    if p.opt("Link", "DiscardUnusedSections") != "0" {
        v.push("--gc-sections".into());
    }
    let l: &[&str] = match p.opt("Link", "Library") {
        "Use base C Library" => &["-lm", "-lgcc", "-lc"],
        "Use nano C Library" => &["--specs=nano.specs"],
        "Semihosting" => &["-lm", "-lgcc", "-lc", "-lrdimon"],
        "Retarget" => &["-lm", "-lgcc", "-lc", "-lnosys"],
        _ => &[],
    };
    v.extend(l.iter().map(|s| s.to_string()));
    v.extend(split(p.opt("Link", "UserEditLinker")));
    if p.opt("Link", "UseMemoryLayout") == "0" && !scatter(p).is_empty() {
        let f = p.disk(&scatter(p));
        v.push(format!("-L{}", f.parent().unwrap_or(&p.dir).display()));
        v.push(format!("-T{}", f.display()));
    } else {
        v.push("-L${linkdir}".into());
        v.push("-T${linkdir}/arm-gcc-link.ld".into());
    }
    v
}
/// File linker người dùng chọn ở ô Scatter File.
pub fn scatter(p: &Project) -> String {
    p.target().kid("BuildOption").and_then(|b| b.kid("Link")).and_then(|l| l.kid("LocateLinkFile")).filter(|l| l.get("type") == "1").map_or(String::new(), |l| l.get("path").into())
}

pub fn compiler_string(p: &Project, family: &str) -> String {
    let mut v = cflags(p, family);
    v.extend(p.list("Compile", "DefinedSymbols").iter().map(|d| format!("-D{d}")));
    v.extend(p.list("Compile", "Includepaths").iter().map(|d| format!("-I{d}")));
    v.iter().map(|s| format!("{s}; ")).collect()
}
pub fn linker_string(p: &Project, family: &str) -> String {
    lflags(p, family).iter().map(|s| format!("{s}; ")).collect()
}

/// Linker script theo bảng Memory Areas.
pub fn linker_script(p: &Project) -> String {
    let areas: Vec<(&str, u32, u32)> = [("rom", "IROM1"), ("rom1", "IROM2"), ("ram", "IRAM1"), ("ram1", "IRAM2")]
        .iter()
        .filter_map(|(n, k)| {
            let (s, l) = p.mem(k);
            Some((*n, num(&s)?, num(&l).filter(|&l| l > 0)?))
        })
        .collect();
    let ram = areas.iter().find(|a| a.0 == "ram").map_or((0x2000_0000, 0x1000), |a| (a.1, a.2));
    let in_flash = p.target().kid("BuildOption").and_then(|b| b.kid("Link")).and_then(|l| l.kid("MemoryAreas")).is_none_or(|m| m.get("debugInFlashNotRAM") != "0");
    let code = if in_flash { "rom" } else { "ram" };
    let mut s = String::from("/* Sinh tự động từ tab Link của Configuration, đừng sửa tay */\nOUTPUT_FORMAT(\"elf32-littlearm\", \"elf32-bigarm\", \"elf32-littlearm\")\nMEMORY\n{\n");
    for (n, a, l) in &areas {
        s += &format!("  {n:4} ({}) : ORIGIN = 0x{a:08X}, LENGTH = 0x{l:08X}\n", if n.starts_with("rom") { "rx" } else { "rwx" });
    }
    s += &format!("}}\n\n_eram = 0x{:08X};\n\nSECTIONS\n{{\n", ram.0 + ram.1);
    s += &format!(
        "  .text :
  {{
    KEEP(*(.isr_vector))
    *(.text*)
    KEEP(*(.init))
    KEEP(*(.fini))
    *crtbegin.o(.ctors)
    *crtbegin?.o(.ctors)
    *(EXCLUDE_FILE(*crtend?.o *crtend.o) .ctors)
    *(SORT(.ctors.*))
    *(.ctors)
    *crtbegin.o(.dtors)
    *crtbegin?.o(.dtors)
    *(EXCLUDE_FILE(*crtend?.o *crtend.o) .dtors)
    *(SORT(.dtors.*))
    *(.dtors)
    *(.rodata*)
    KEEP(*(.eh_frame*))
  }} > {code}

  .ARM.extab : {{ *(.ARM.extab* .gnu.linkonce.armextab.*) }} > {code}
  __exidx_start = .;
  .ARM.exidx : {{ *(.ARM.exidx* .gnu.linkonce.armexidx.*) }} > {code}
  __exidx_end = .;
  . = ALIGN(4);
  __etext = .;
  _sidata = __etext;

  .data : AT (__etext)
  {{
    __data_start__ = .;
    _sdata = .;
    *(vtable)
    *(.data*)
    . = ALIGN(4);
    PROVIDE_HIDDEN(__preinit_array_start = .);
    KEEP(*(.preinit_array))
    PROVIDE_HIDDEN(__preinit_array_end = .);
    PROVIDE_HIDDEN(__init_array_start = .);
    KEEP(*(SORT(.init_array.*)))
    KEEP(*(.init_array))
    PROVIDE_HIDDEN(__init_array_end = .);
    PROVIDE_HIDDEN(__fini_array_start = .);
    KEEP(*(SORT(.fini_array.*)))
    KEEP(*(.fini_array))
    PROVIDE_HIDDEN(__fini_array_end = .);
    KEEP(*(.jcr*))
    . = ALIGN(4);
    __data_end__ = .;
    _edata = .;
  }} > ram

  .bss :
  {{
    . = ALIGN(4);
    __bss_start__ = .;
    _sbss = .;
    *(.bss*)
    *(COMMON)
    . = ALIGN(4);
    __bss_end__ = .;
    _ebss = .;
  }} > ram

  .heap (COPY) :
  {{
    __end__ = .;
    _end = .;
    end = .;
    *(.heap*)
    __HeapLimit = .;
  }} > ram

  .co_stack (NOLOAD) :
  {{
    . = ALIGN(8);
    *(.co_stack .co_stack.*)
  }} > ram

  __StackTop = ORIGIN(ram) + LENGTH(ram);
  __StackLimit = __StackTop - SIZEOF(.co_stack);
  PROVIDE(__stack = __StackTop);
  ASSERT(__StackLimit >= __HeapLimit, \"region ram overflowed with stack\")
}}
"
    );
    s
}

impl Job {
    pub fn new(p: &Project, family: &str, gcc_home: &Path, link_dir: &Path, rebuild: bool) -> Self {
        // như bản gốc: thư mục của mỗi header và hai cấp cha
        let mut includes = vec![];
        let mut add = |d: &Path| {
            if !includes.iter().any(|x| x == d) {
                includes.push(d.to_path_buf());
            }
        };
        for h in p.by_ext(&["h", "hpp"]) {
            h.ancestors().skip(1).take(3).for_each(&mut add);
        }
        for i in p.list("Compile", "Includepaths") {
            add(&p.disk(&i));
        }
        let user = |k: &str| {
            let u = p.target().kid("BuildOption").and_then(|b| b.kid("User"));
            u.map_or(vec![], |u| u.kids.iter().filter(|r| r.get("type") == k && r.get("checked") == "1" && !r.get("value").is_empty()).map(|r| r.get("value").to_string()).collect())
        };
        let or = |s: &str, d: &str| if s.is_empty() { d.to_string() } else { s.to_string() };
        let mut lf = lflags(p, family);
        for l in p.target().kid("BuildOption").and_then(|b| b.kid("Link")).and_then(|l| l.kid("LinkedLibraries")).map_or(&[][..], |l| &l.kids) {
            lf.push(format!("-L{}", p.disk(l.get("dir")).display()));
            lf.push(format!("-l{}", l.get("libs")));
        }
        Job {
            gcc_home: gcc_home.into(),
            name: or(p.opt("Output", "Name"), p.name()),
            dir: p.dir.clone(),
            out: p.disk(&or(p.opt("Output", "Path"), "./")).join(p.target().get("name")),
            link_dir: link_dir.into(),
            ld: linker_script(p),
            sources: p.sources(),
            cflags: cflags(p, family),
            defines: p.list("Compile", "DefinedSymbols"),
            includes,
            lflags: lf,
            lib: p.opt("Output", "OutputFileType") == "1",
            hex: p.opt("Output", "HEX") != "0",
            bin: p.opt("Output", "BIN") != "0",
            before: user("Before"),
            after: user("After"),
            rebuild,
        }
    }
    pub fn elf(&self) -> PathBuf {
        self.out.join("Debug/bin").join(format!("{}.{}", self.name, if self.lib { "a" } else { "elf" }))
    }
}

type Out<'a> = &'a mut dyn FnMut(Line);

pub fn classify(s: &str) -> Kind {
    if s.contains("error:") || s.contains("undefined reference") || s.contains("cannot find") || s.contains("overflowed") || s.contains("will not fit") {
        Kind::Err
    } else if s.contains("warning:") {
        Kind::Warn
    } else {
        Kind::Norm
    }
}
/// Vị trí "đường_dẫn:dòng" trong một dòng log: (đầu, cuối, file, dòng).
pub fn link_at(s: &str) -> Option<(usize, usize, &str, u32)> {
    let st = s.find("] ").map_or(0, |i| i + 2);
    let r = &s[st..];
    let mut at = 0;
    while let Some(i) = r[at..].find(':').map(|i| i + at) {
        let n = r[i + 1..].chars().take_while(char::is_ascii_digit).count();
        let ext = r[..i].rsplit('.').next().unwrap_or("");
        if n > 0 && matches!(ext, "c" | "h" | "s" | "S" | "cpp" | "hpp" | "ld") {
            // bỏ phần đứng trước đường dẫn: "/usr/bin/ld: ", "In file included from "
            let mut f = r[..i].rsplit(": ").next().unwrap_or("").trim_start();
            for pre in ["In file included from ", "from "] {
                f = f.strip_prefix(pre).unwrap_or(f);
            }
            return Some((st + i - f.len(), st + i + 1 + n, f, r[i + 1..i + 1 + n].parse().ok().filter(|n| *n > 0)?));
        }
        at = i + 1;
    }
    None
}

fn norm(out: Out, s: impl Into<String>) {
    out(Line { text: s.into(), kind: Kind::Norm });
}
fn cc(out: Out, s: &str) {
    out(Line { text: format!("       [cc] {s}"), kind: classify(s) });
}

/// Chạy một lệnh, gộp stderr và stdout.
fn run(c: &mut Command) -> (bool, String) {
    match c.env("LC_ALL", "C").output() {
        Ok(o) => (o.status.success(), String::from_utf8_lossy(&[o.stderr, o.stdout].concat()).into_owned()),
        Err(e) => (false, format!("error: {}: {e}", c.get_program().to_string_lossy())),
    }
}
fn mtime(p: &Path) -> Option<SystemTime> {
    p.metadata().ok()?.modified().ok()
}

/// Cờ thêm cho gcc đời mới để luật C và cảnh báo giống gcc 4.7.4 đi kèm CoIDE.
fn compat(gcc: &Path) -> Vec<&'static str> {
    let (_, v) = run(Command::new(gcc).arg("-dumpversion"));
    let major: u32 = v.trim().split('.').next().and_then(|s| s.parse().ok()).unwrap_or(4);
    if major < 5 {
        return vec![];
    }
    vec![
        "-std=gnu90",
        "-fcommon",
        "-fno-diagnostics-show-caret",
        "-fdiagnostics-color=never",
        "-fdiagnostics-show-option",
        "-Wno-misleading-indentation",
        "-Wno-multistatement-macros",
        "-Wno-int-in-bool-context",
        "-Wno-array-bounds",
        "-Wno-stringop-overflow",
        "-Wno-unused-const-variable",
        "-Wno-expansion-to-defined",
    ]
}

/// Các header mà file kéo theo; ghi lại file nào được đọc lần đầu.
fn scan(f: &Path, inc: &[PathBuf], cache: &mut BTreeMap<PathBuf, Vec<PathBuf>>, order: &mut Vec<PathBuf>) {
    if cache.contains_key(f) {
        return;
    }
    order.push(f.to_path_buf());
    cache.insert(f.to_path_buf(), vec![]);
    let s = std::fs::read(f).unwrap_or_default();
    let mut v = vec![];
    for l in String::from_utf8_lossy(&s).lines() {
        let Some(r) = l.trim_start().strip_prefix('#').map(str::trim_start).and_then(|l| l.strip_prefix("include")) else { continue };
        let Some(n) = r.trim().get(1..).and_then(|r| r.split(['"', '>']).next()) else { continue };
        let here = f.parent().map(|d| d.join(n)).into_iter();
        if let Some(h) = here.chain(inc.iter().map(|d| d.join(n))).map(|p| normal(&p)).find(|p| p.is_file()) {
            v.push(h);
        }
    }
    for h in &v {
        scan(h, inc, cache, order);
    }
    cache.insert(f.to_path_buf(), v);
}
fn newest(f: &Path, cache: &BTreeMap<PathBuf, Vec<PathBuf>>, seen: &mut BTreeSet<PathBuf>) -> Option<SystemTime> {
    if !seen.insert(f.to_path_buf()) {
        return None;
    }
    let deps = cache.get(f).into_iter().flatten().filter_map(|h| newest(h, cache, seen)).collect::<Vec<_>>();
    deps.into_iter().chain(mtime(f)).max()
}

/// Dịch và link. Trả về true khi BUILD SUCCESSFUL.
pub fn build(j: &Job, out: Out) -> bool {
    let t = Instant::now();
    norm(out, format!("GCC HOME: {}", j.gcc_home.display()));
    let ok = steps(j, out);
    let s = t.elapsed().as_secs();
    let k = if ok { Kind::Norm } else { Kind::Err };
    norm(out, "");
    out(Line { text: format!("BUILD {}", if ok { "SUCCESSFUL" } else { "FAILED" }), kind: k });
    out(Line { text: format!("Total time: {s} second{}", if s == 1 { "" } else { "s" }), kind: k });
    ok
}

fn hooks(cmds: &[String], j: &Job, out: Out) -> bool {
    cmds.iter().all(|c| {
        let (ok, s) = run(Command::new("sh").arg("-c").arg(c).current_dir(&j.dir));
        s.lines().for_each(|l| out(Line { text: format!("     [exec] {l}"), kind: if ok { Kind::Norm } else { Kind::Err } }));
        ok
    })
}

/// "a.b.c" -> "a.b.o".
fn object(s: &Path) -> String {
    format!("{}.o", s.file_stem().unwrap_or_default().to_string_lossy())
}

/// Xóa kết quả build, in log như Ant.
pub fn clean(j: &Job, out: Out) -> bool {
    let d = j.out.join("Debug");
    norm(out, "clean:");
    let r = if d.exists() {
        norm(out, format!("   [delete] Deleting directory {}", d.display()));
        std::fs::remove_dir_all(&d)
    } else {
        Ok(())
    };
    if let Err(e) = &r {
        out(Line { text: format!("   [delete] error: {}: {e}", d.display()), kind: Kind::Err });
    }
    norm(out, "");
    out(Line { text: format!("BUILD {}", if r.is_ok() { "SUCCESSFUL" } else { "FAILED" }), kind: if r.is_ok() { Kind::Norm } else { Kind::Err } });
    r.is_ok()
}

fn steps(j: &Job, out: Out) -> bool {
    let tool = |n: &str| j.gcc_home.join(format!("arm-none-eabi-{n}"));
    let (bin, obj) = (j.out.join("Debug/bin"), j.out.join("Debug/obj"));
    if !hooks(&j.before, j, out) {
        return false;
    }
    if j.rebuild {
        let _ = std::fs::remove_dir_all(j.out.join("Debug"));
    }
    norm(out, "compile:");
    for d in [&bin, &obj] {
        if d.is_dir() {
            norm(out, format!("    [mkdir] Skipping {} because it already exists.", d.display()));
        } else if let Err(e) = std::fs::create_dir_all(d) {
            out(Line { text: format!("    [mkdir] error: {}: {e}", d.display()), kind: Kind::Err });
            return false;
        } else {
            norm(out, format!("    [mkdir] Created dir: {}", d.display()));
        }
    }
    let ld = j.link_dir.join("arm-gcc-link.ld");
    if std::fs::read_to_string(&ld).ok().as_ref() != Some(&j.ld) {
        let _ = std::fs::create_dir_all(&j.link_dir);
        if let Err(e) = std::fs::write(&ld, &j.ld) {
            cc(out, &format!("error: {}: {e}", ld.display()));
            return false;
        }
    }

    let gcc = tool("gcc");
    let extra = compat(&gcc);
    let mut args: Vec<String> = j.cflags.clone();
    args.push("-c".into());
    args.extend(j.defines.iter().map(|d| format!("-D{d}")));
    args.extend(j.includes.iter().map(|d| format!("-I{}", d.display())));
    let sig = format!("{} {}", args.join("\n"), extra.join(" "));
    let sig_file = obj.join("flags.txt");
    let same = std::fs::read_to_string(&sig_file).ok().as_ref() == Some(&sig);
    let o = |s: &Path| obj.join(object(s));

    // file có .o mới hơn chính nó thì còn phải xem header
    let (mut todo, maybe): (Vec<&PathBuf>, Vec<&PathBuf>) = j.sources.iter().partition(|s| !same || mtime(&o(s)).is_none() || mtime(&o(s)) < mtime(s));
    if !maybe.is_empty() {
        cc(out, &format!("Starting dependency analysis for {} files.", maybe.len()));
        let (mut cache, mut order) = (BTreeMap::new(), vec![]);
        maybe.iter().for_each(|s| scan(s, &j.includes, &mut cache, &mut order));
        for f in &order {
            cc(out, &format!("Parsing {}", crate::model::relative(&obj, f)));
        }
        let old: Vec<&PathBuf> = maybe.iter().filter(|s| newest(s, &cache, &mut BTreeSet::new()) > mtime(&o(s))).copied().collect();
        cc(out, &format!("{} files are up to date.", maybe.len() - old.len()));
        cc(out, &format!("{} files to be recompiled from dependency analysis.", old.len()));
        todo.extend(old);
    }
    cc(out, &format!("{} total files to be compiled.", todo.len()));
    let mut ok = true;
    if !todo.is_empty() {
        let files: Vec<String> = todo.iter().map(|f| f.display().to_string()).collect();
        cc(out, &format!("arm-none-eabi-gcc {} {}", args.join(" "), files.join(" ")));
        let _ = std::fs::remove_file(&sig_file);
        todo.iter().for_each(|f| drop(std::fs::remove_file(o(f))));
        // chia cho các nhân CPU, in kết quả theo đúng thứ tự file
        let n = std::thread::available_parallelism().map_or(2, |n| n.get());
        for part in todo.chunks(n) {
            let res: Vec<(bool, String)> = std::thread::scope(|sc| {
                let hs: Vec<_> = part
                    .iter()
                    .map(|f| {
                        let (gcc, args, extra, obj) = (&gcc, &args, &extra, &obj);
                        sc.spawn(move || {
                            let asm = f.extension().is_some_and(|e| e == "s" || e == "S" || e == "asm");
                            let cpp = f.extension().is_some_and(|e| e == "cpp" || e == "cc" || e == "cxx");
                            let ex = extra.iter().filter(|x| !(asm || cpp) || !x.starts_with("-std"));
                            run(Command::new(gcc).args(args).args(ex).arg(f).current_dir(obj))
                        })
                    })
                    .collect();
                hs.into_iter().map(|h| h.join().unwrap_or((false, "error: internal".into()))).collect()
            });
            for (good, s) in res {
                ok &= good;
                s.lines().for_each(|l| cc(out, l));
            }
        }
        let _ = std::fs::write(&sig_file, &sig);
    }
    if !ok {
        return false;
    }

    let elf = j.elf();
    let objs: Vec<PathBuf> = j.sources.iter().map(|s| o(s)).collect();
    let stale = objs.iter().chain([&ld]).any(|x| mtime(x) > mtime(&elf));
    let lsig = j.lflags.join("\n") + &objs.iter().map(|o| format!("\n{}", o.display())).collect::<String>();
    let lsig_file = obj.join("link.txt");
    if !elf.exists() || stale || std::fs::read_to_string(&lsig_file).ok().as_ref() != Some(&lsig) {
        let _ = std::fs::remove_file(&elf);
        let rel: Vec<String> = objs.iter().map(|o| format!("../obj/{}", o.file_name().unwrap_or_default().to_string_lossy())).collect();
        let name = elf.file_name().unwrap_or_default().to_string_lossy().into_owned();
        cc(out, "Starting link");
        let (prog, a) = if j.lib {
            ("ar", [vec!["rcs".to_string(), name], rel].concat())
        } else {
            let fl: Vec<String> = j.lflags.iter().map(|f| f.replace("${linkdir}", &j.link_dir.display().to_string())).map(|f| if f.starts_with("-T") || f.starts_with("-Map") || f.starts_with("--gc") { format!("-Wl,{f}") } else { f }).collect();
            // thư viện phải đứng sau file .o thì linker mới tìm ra
            let (libs, fl): (Vec<String>, Vec<String>) = fl.into_iter().partition(|f| f.starts_with("-l"));
            ("gcc", [fl, vec!["-g".into(), "-o".into(), name], rel, libs].concat())
        };
        cc(out, &format!("arm-none-eabi-{prog} {}", a.join(" ")));
        let quiet = if j.lib || extra.is_empty() { &[][..] } else { &["-Wl,--no-warn-rwx-segments"][..] };
        let (mut good, mut s) = run(Command::new(tool(prog)).args(&a).args(quiet).current_dir(&bin));
        if !good && s.contains("no-warn-rwx-segments") {
            (good, s) = run(Command::new(tool(prog)).args(&a).current_dir(&bin));
        }
        // ld đời mới kèm mỗi undefined reference hai dòng khó hiểu mà ld của CoIDE không có
        let noise = |l: &str| s.contains("undefined reference") && (l.contains("Unknown destination type (ARM/Thumb)") || l.contains("dangerous relocation: unsupported relocation"));
        s.lines().filter(|l| !noise(l)).for_each(|l| cc(out, l));
        if !good {
            return false;
        }
        let _ = std::fs::write(&lsig_file, &lsig);
    }
    if !j.lib {
        for (on, fmt, ext) in [(j.bin, "binary", "bin"), (j.hex, "ihex", "hex")] {
            if on {
                let (good, s) = run(Command::new(tool("objcopy")).args(["-O", fmt]).arg(&elf).arg(elf.with_extension(ext)));
                if !good {
                    s.lines().for_each(|l| out(Line { text: format!("     [exec] {l}"), kind: Kind::Err }));
                    return false;
                }
            }
        }
        norm(out, "Program Size:");
        let (_, s) = run(Command::new(tool("size")).arg(elf.file_name().unwrap_or_default()).current_dir(&bin));
        s.lines().for_each(|l| norm(out, format!("   {l}")));
    }
    hooks(&j.after, j, out)
}

/// Thư mục chứa arm-none-eabi-gcc, tìm trong PATH.
pub fn find_gcc() -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).find(|d| is_gcc_home(d))
}
pub fn is_gcc_home(d: &Path) -> bool {
    d.join("arm-none-eabi-gcc").is_file()
}
