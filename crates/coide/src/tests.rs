use crate::{build::*, model::*, xml::Node};
use std::path::{Path, PathBuf};

fn tmp(n: &str) -> PathBuf {
    let d = std::env::var_os("COIDE_TEST_DIR").map_or_else(std::env::temp_dir, PathBuf::from).join(format!("coide-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(d).unwrap()
}
fn mcu() -> Mcu {
    Mcu {
        id: 249,
        name: "STM32F051R8".into(),
        family: "Cortex M0".into(),
        manufacturer: "ST".into(),
        micro: "STM32F0XX_MD".into(),
        mem: vec![r#"{"type":"FLASH","id":0,"start":"0x08000000","size":"0x00010000"}"#.into(), r#"{"type":"RAM","id":0,"start":"0x20000000","size":"0x00002000"}"#.into()],
        ..Default::default()
    }
}
/// Kho giả: A cần B, B cần C.
fn repo(d: &Path) -> Index {
    for (id, n, f) in [(1, "A", "lib/a.h"), (2, "B", "lib/b.h"), (3, "C", "boot/c.h")] {
        let p = d.join(format!("repo/Components/{id}_{n}/src")).join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, n).unwrap();
    }
    let c = |id, n: &str, micro: &str, deps| Component { id, name: n.into(), micro: micro.into(), deps, kind: 2, layer: 2, mcus: vec![249], ..Default::default() };
    Index { components: vec![c(1, "A", "X,Y", vec![2]), c(2, "B", "X", vec![3]), c(3, "C", "", vec![])], ..Default::default() }
}

#[test]
fn xml_keeps_unknown_parts() {
    let s = "<?xml version=\"1.0\"?>\n<Project name=\"a &amp; b\"><La x=\"1\"><Con/></La></Project>";
    let n = Node::parse(s).unwrap();
    assert_eq!(n.get("name"), "a & b");
    assert_eq!(Node::parse(&n.to_xml()).unwrap(), n);
    assert!(Node::parse("<a><b></a>").is_err());
}

#[test]
fn new_project_matches_coide_defaults() {
    let d = tmp("new");
    let p = Project::create(&d, "bai1", &mcu(), 9, None).unwrap();
    assert_eq!(compiler_string(&p, "Cortex M0"), "-mcpu=cortex-m0; -mthumb; -Wall; -ffunction-sections; -g; -O0; -DSTM32F051R8; -DSTM32F0XX_MD; -I.; ");
    assert_eq!(linker_string(&p, "Cortex M0"), "-mcpu=cortex-m0; -mthumb; -g; -nostartfiles; -Map=bai1.map; -O0; --gc-sections; -L${linkdir}; -T${linkdir}/arm-gcc-link.ld; ");
    assert_eq!(p.opt("Debug", "defaultAlgorithm"), "STM32F05xx_64.elf");
    assert!(p.on("Debug", "runToMain"));
    let q = Project::open(&p.file()).unwrap();
    assert_eq!(q.root, p.root);
    assert_eq!(std::fs::read_to_string(d.join("main.c")).unwrap(), MAIN_C);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn components_bring_and_drop_dependencies() {
    let (d, r) = (tmp("comp"), tmp("repo"));
    let ix = repo(&r);
    assert_eq!(ix.deps(1), [3, 2]);
    let mut p = Project::create(&d, "t", &mcu(), 9, None).unwrap();
    p.check(&ix, &r, 1).unwrap();
    assert_eq!(p.comps(), [1, 2, 3]);
    let t: Vec<String> = p.tree().iter().map(|e| e.name.clone()).collect();
    assert_eq!(t, ["boot", "lib", "main.c"]);
    assert_eq!(p.dependents(&ix, 2)[0].name, "A");
    // sửa file của A thì bỏ tick không được xóa
    std::fs::write(d.join("lib/a.h"), "sua").unwrap();
    p.uncheck(&ix, &r, 1).unwrap();
    assert!(d.join("lib/a.h").exists());
    let defs = p.list("Compile", "DefinedSymbols");
    assert!(defs.contains(&"X".to_string()) && !defs.contains(&"Y".to_string()));
    p.uncheck(&ix, &r, 3).unwrap();
    assert!(!d.join("boot").exists());
    assert!(!p.tree().iter().any(|e| e.name == "boot"));
    std::fs::remove_dir_all(d).unwrap();
    std::fs::remove_dir_all(r).unwrap();
}

#[test]
fn files_groups_rename() {
    let d = tmp("files");
    let mut p = Project::create(&d, "t", &mcu(), 9, None).unwrap();
    std::fs::create_dir_all(d.join("x")).unwrap();
    std::fs::write(d.join("x/led.c"), "").unwrap();
    p.add_group("nhom");
    p.add_file("nhom", &d.join("x/led.c"));
    assert_eq!(p.real("nhom/led.c"), d.join("x/led.c"));
    p.rename("nhom/led.c", "den.c").unwrap();
    assert!(d.join("x/den.c").exists());
    p.rename("nhom", "g2").unwrap();
    assert_eq!(p.sources().len(), 2);
    assert_eq!(p.remove("g2").len(), 1);
    assert_eq!(p.sources(), [d.join("main.c")]);
    assert_eq!(relative(Path::new("/a/b"), Path::new("/a/c/d.c")), "../c/d.c");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn log_links_and_colours() {
    let l = "       [cc] /a/main.c:53:5: error: expected ';' before 'x'";
    let (s, e, f, n) = link_at(l).unwrap();
    assert_eq!((&l[s..e], f, n), ("/a/main.c:53", "/a/main.c", 53));
    assert_eq!(classify(l), Kind::Err);
    assert_eq!(classify("x.c:1:2: warning: unused"), Kind::Warn);
    assert!(link_at("       [cc] Starting link").is_none());
}

/// Chỉ chạy khi có arm-none-eabi-gcc (đặt GCC_HOME hoặc có trong PATH).
#[test]
fn builds_and_rebuilds_only_what_changed() {
    let Some(gcc) = std::env::var_os("GCC_HOME").map(PathBuf::from).or_else(find_gcc) else {
        eprintln!("bỏ qua: không có arm-none-eabi-gcc");
        return;
    };
    let d = tmp("build");
    let mut p = Project::create(&d, "b", &mcu(), 9, None).unwrap();
    std::fs::write(d.join("start.s"), ".section .isr_vector,\"a\"\n.word 0x20002000\n.word main\n").unwrap();
    std::fs::write(d.join("cau_hinh.h"), "#define N 5\n").unwrap();
    std::fs::write(d.join("main.c"), "#include \"cau_hinh.h\"\nint x = N;\nint main(void)\n{\n    while (1) x++;\n}\n").unwrap();
    p.add_path("start.s", "start.s");
    p.add_path("cau_hinh.h", "cau_hinh.h");
    let go = |p: &Project, re| {
        let mut v = vec![];
        let j = Job::new(p, "Cortex M0", &gcc, &d.join("ld"), re);
        let ok = build(&j, &mut |l| v.push(l.text));
        (ok, v.join("\n"), j.elf())
    };
    let (ok, log, elf) = go(&p, false);
    assert!(ok, "{log}");
    assert!(log.contains("[cc] 2 total files to be compiled.") && log.contains("Starting link") && log.contains("BUILD SUCCESSFUL"), "{log}");
    assert!(elf.with_extension("hex").exists() && elf.with_extension("bin").exists());
    let (ok, log, _) = go(&p, false);
    assert!(ok && log.contains("2 files are up to date.") && log.contains("[cc] 0 total files") && !log.contains("Starting link"), "{log}");
    // đổi header thì main.c phải dịch lại
    std::thread::sleep(std::time::Duration::from_millis(30));
    std::fs::write(d.join("cau_hinh.h"), "#define N 6\n").unwrap();
    let (ok, log, _) = go(&p, false);
    assert!(ok && log.contains("1 files to be recompiled from dependency analysis."), "{log}");
    // luật C của gcc 4.7: khai báo trong for là lỗi
    std::fs::write(d.join("main.c"), "int main(void)\n{\n    for (int i = 0; i < 3; i++);\n    while (1);\n}\n").unwrap();
    let (ok, log, _) = go(&p, false);
    assert!(!ok && log.contains("loop initial declarations are only allowed in C99") && log.contains("BUILD FAILED"), "{log}");
    std::fs::remove_dir_all(d).unwrap();
}

/// Cần dữ liệu thật do stm32-setup nhập: STM32_TOOLS_DATA=... cargo test -p coide -- --ignored
#[test]
#[ignore]
fn real_f051_project_builds() {
    let root = repo_root();
    let ix = Index::load(&root).expect("chạy stm32-setup trước");
    let gcc = std::env::var_os("GCC_HOME").map(PathBuf::from).or_else(find_gcc).expect("arm-none-eabi-gcc");
    let m = ix.mcus.iter().find(|m| m.name == "STM32F051R8").unwrap();
    let names: Vec<&str> = ix.groups(m.id, &[2]).iter().flat_map(|g| g.2.iter().map(|c| c.name.as_str())).collect();
    assert_eq!(names.iter().filter(|n| **n == "GPIO").count(), 1, "{names:?}");
    assert_eq!(names[..8], ["C Library", "Retarget printf", "Semihosting", "M0 Cmsis Core", "PWM", "METABuffer", "TimeOut", "CMSIS BOOT"]);
    let d = tmp("f051");
    let mut p = Project::create(&d, "bai1", m, 9, None).unwrap();
    p.check(&ix, &root, 422).unwrap();
    assert_eq!(p.comps(), [46, 418, 419, 422]);
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test_chay_thu.c"), d.join("main.c")).unwrap();
    let mut log = String::new();
    let j = Job::new(&p, &m.family, &gcc, &d.join("ld"), false);
    let ok = build(&j, &mut |l| log += &(l.text + "\n"));
    println!("{log}");
    assert!(ok && !log.contains("warning:"), "{log}");
    std::fs::remove_dir_all(d).unwrap();
}
