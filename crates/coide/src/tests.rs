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
    p.check(&ix, &r, 1, false).unwrap();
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
    p.add_file("nhom", &d.join("x/led.c")).unwrap();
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
fn component_without_files_is_refused() {
    let (d, r) = (tmp("lost"), tmp("lost-repo"));
    let mut ix = repo(&r);
    ix.components.push(Component { id: 4, name: "Driver D".into(), micro: "D_ON".into(), kind: 1, ..Default::default() });
    ix.components.push(Component { id: 5, name: "E".into(), deps: vec![4], ..Default::default() });
    std::fs::create_dir_all(r.join("repo/Components/5_E/src")).unwrap();
    std::fs::write(r.join("repo/Components/5_E/src/e.c"), "").unwrap();
    let mut p = Project::create(&d, "t", &mcu(), 9, None).unwrap();
    let before = p.root.clone();
    let e = p.check(&ix, &r, 4, false).unwrap_err().to_string();
    assert!(e.contains("Driver D"), "{e}");
    assert_eq!(p.root, before);
    // chỉ thiếu component phụ thuộc thì vẫn thêm, và báo tên cái thiếu
    assert_eq!(p.check(&ix, &r, 5, false).unwrap(), ["Driver D"]);
    assert_eq!(p.comps(), [5]);
    assert!(p.add_example(&ix, &r, 99, false).is_err());
    std::fs::remove_dir_all(d).unwrap();
    std::fs::remove_dir_all(r).unwrap();
}

#[test]
fn existing_files_are_listed_before_overwriting() {
    let (d, r) = (tmp("over"), tmp("over-repo"));
    let ix = repo(&r);
    let mut p = Project::create(&d, "t", &mcu(), 9, None).unwrap();
    std::fs::create_dir_all(d.join("lib")).unwrap();
    std::fs::write(d.join("lib/a.h"), "code cua toi").unwrap();
    std::fs::write(d.join("lib/b.h"), "B").unwrap();
    assert_eq!(p.clash(&ix, &r, 1, false), ["lib/a.h"]);
    p.check(&ix, &r, 1, false).unwrap();
    assert_eq!(std::fs::read_to_string(d.join("lib/a.h")).unwrap(), "code cua toi");
    p.root.at("Components").kids.clear();
    p.check(&ix, &r, 1, true).unwrap();
    assert_eq!(std::fs::read_to_string(d.join("lib/a.h")).unwrap(), "A");
    assert!(p.clash(&ix, &r, 1, false).is_empty());
    std::fs::remove_dir_all(d).unwrap();
    std::fs::remove_dir_all(r).unwrap();
}

/// Project chép từ Windows: dấu \, sai hoa thường, tên file .coproj khác tên project.
#[test]
fn windows_paths_and_names() {
    let d = tmp("win");
    std::fs::create_dir_all(d.join("Lib/Src")).unwrap();
    std::fs::write(d.join("Lib/Src/Led.c"), "").unwrap();
    let mut p = Project::create(&d, "ten_cu", &mcu(), 9, None).unwrap();
    p.add_path("lib/led.c", "lib\\src\\LED.C");
    p.set_list("Compile", "Includepaths", &["lib\\SRC".into()]);
    p.set_opt("Output", "Path", ".\\out\\");
    p.save().unwrap();
    std::fs::rename(d.join("ten_cu.coproj"), d.join("bai thi.coproj")).unwrap();
    let mut p = Project::open(&d.join("bai thi.coproj")).unwrap();
    assert_eq!(p.real("lib/led.c"), d.join("Lib/Src/Led.c"));
    assert!(p.sources().contains(&d.join("Lib/Src/Led.c")));
    let j = Job::new(&p, "Cortex M0", Path::new("/gcc"), Path::new("/ld"), false);
    assert!(j.includes.contains(&d.join("Lib/Src")));
    assert_eq!(j.out, d.join("out/ten_cu"));
    // lưu về đúng file đã mở, không sinh ra file .coproj thứ hai
    p.save().unwrap();
    assert!(!d.join("ten_cu.coproj").exists());
    assert_eq!(p.name(), "ten_cu");
    // thêm trùng tên, đổi tên đè lên file khác
    std::fs::write(d.join("Led.c"), "khac").unwrap();
    assert!(p.add_file("lib", &d.join("Led.c")).is_ok() && p.add_file("lib", &d.join("main.c")).is_ok());
    std::fs::create_dir_all(d.join("b")).unwrap();
    std::fs::write(d.join("b/main.c"), "khac").unwrap();
    assert!(p.add_file("lib", &d.join("b/main.c")).is_err());
    assert!(p.add_file("lib", &d.join("main.c")).is_ok());
    assert!(p.rename("main.c", "Led.c").is_err());
    assert_eq!(std::fs::read_to_string(d.join("Led.c")).unwrap(), "khac");
    assert!(p.rename("main.c", "a/b.c").is_err());
    p.rename("main.c", "Main.c").unwrap();
    assert!(d.join("Main.c").exists());
    assert_eq!(p.remove("lib/led.c"), [d.join("Lib/Src/Led.c")]);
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
    for (l, f) in [
        ("       [cc] /usr/bin/ld: /a b/m.c:4:(.text+0x8): undefined reference to `foo'", "/a b/m.c"),
        ("       [cc] In file included from /a/x.h:4:", "/a/x.h"),
        ("       [cc]                  from /a/main.c:4:", "/a/main.c"),
        ("/a/m.c:4: undefined reference to `x: y.c:5'", "/a/m.c"),
    ] {
        let (s, e, g, n) = link_at(l).unwrap();
        assert_eq!((&l[s..e], g, n), (format!("{f}:4").as_str(), f, 4));
    }
    assert!(link_at("x.c:0:").is_none());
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
    std::fs::write(d.join("a.b.c"), "int ab;\n").unwrap();
    std::fs::write(d.join("a.c.c"), "int ac;\n").unwrap();
    p.add_path("a.b.c", "a.b.c");
    p.add_path("a.c.c", "a.c.c");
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
    assert!(log.contains("[cc] 4 total files to be compiled.") && log.contains("Starting link") && log.contains("BUILD SUCCESSFUL"), "{log}");
    assert!(elf.with_extension("hex").exists() && elf.with_extension("bin").exists());
    let (ok, log, _) = go(&p, false);
    assert!(ok && log.contains("4 files are up to date.") && log.contains("[cc] 0 total files") && !log.contains("Starting link"), "{log}");
    // đổi header thì main.c phải dịch lại
    std::thread::sleep(std::time::Duration::from_millis(30));
    std::fs::write(d.join("cau_hinh.h"), "#define N 6\n").unwrap();
    let (ok, log, _) = go(&p, false);
    assert!(ok && log.contains("1 files to be recompiled from dependency analysis."), "{log}");
    // luật C của gcc 4.7: khai báo trong for là lỗi
    std::fs::write(d.join("main.c"), "int main(void)\n{\n    for (int i = 0; i < 3; i++);\n    while (1);\n}\n").unwrap();
    let (ok, log, _) = go(&p, false);
    assert!(!ok && log.contains("loop initial declarations are only allowed in C99") && log.contains("BUILD FAILED"), "{log}");
    // gọi hai lần một hàm không có: cả hai dòng đều dẫn được tới code, không có dòng thừa của ld mới
    std::fs::write(d.join("main.c"), "void f(void);\nint main(void)\n{\n    f();\n    f();\n    while (1);\n}\n").unwrap();
    let (ok, log, elf) = go(&p, false);
    let at: Vec<u32> = log.lines().filter(|l| l.contains("undefined reference")).filter_map(|l| link_at(l).filter(|x| x.2 == d.join("main.c").to_str().unwrap())).map(|x| x.3).collect();
    assert!(!ok && at == [4, 5] && !log.contains("dangerous relocation"), "{log}");
    let mut v = vec![];
    assert!(clean(&Job::new(&p, "Cortex M0", &gcc, &d.join("ld"), false), &mut |l| v.push(l.text)));
    assert!(!elf.parent().unwrap().exists() && v.iter().any(|l| l == "BUILD SUCCESSFUL"));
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
    p.check(&ix, &root, 422, false).unwrap();
    assert_eq!(p.comps(), [46, 418, 419, 422]);
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test_chay_thu.c"), d.join("main.c")).unwrap();
    let mut log = String::new();
    let j = Job::new(&p, &m.family, &gcc, &d.join("ld"), false);
    let ok = build(&j, &mut |l| log += &(l.text + "\n"));
    println!("{log}");
    assert!(ok && !log.contains("warning:"), "{log}");
    std::fs::remove_dir_all(d).unwrap();
}

// -------------------------------------------------------------------- cả chương trình, không mở cửa sổ
use crate::{editor, App, Cfg, Page, Slot};
use egui::{Event, Key, Modifiers};

const NO: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers { ctrl: true, ..Modifiers::COMMAND };
const CS: Modifiers = Modifiers { shift: true, ..CTRL };

struct Win {
    ctx: egui::Context,
    a: App,
    d: PathBuf,
    t: f64,
}
impl Win {
    /// Project có hai file a.c, b.c đang mở, b.c ở trước.
    fn new(n: &str) -> Self {
        let d = tmp(n);
        for (f, s) in [("a.c", "int a;\nint aa;\nint aaa;\n"), ("b.c", "int b;\n")] {
            std::fs::write(d.join(f), s).unwrap();
        }
        let mut p = Project::create(&d, n, &mcu(), 9, None).unwrap();
        p.add_path("a.c", "a.c");
        p.add_path("b.c", "b.c");
        p.save().unwrap();
        let ctx = egui::Context::default();
        winkit::skin::install(&ctx);
        let mut w = Win { a: App::new(&ctx, Cfg::default(), d.join("khong co kho"), None), ctx, d, t: 0.0 };
        w.a.msg = None;
        w.a.set_project(p);
        for f in ["a.c", "b.c"] {
            w.a.open_file(&w.d.join(f), None);
        }
        w.go(vec![]);
        w.go(vec![]);
        w
    }
    fn go(&mut self, mut events: Vec<Event>) {
        self.t += 0.05;
        let modifiers = events.iter().find_map(|e| if let Event::Key { modifiers, .. } = e { Some(*modifiers) } else { None }).unwrap_or_default();
        events.insert(0, Event::ModifiersChanged(modifiers));
        let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 728.0))), time: Some(self.t), events, ..Default::default() };
        let a = &mut self.a;
        self.ctx.clone().run_ui(raw, |ui| a.frame(ui)).drop_without_applying_deltas();
    }
    fn key(&mut self, m: Modifiers, k: Key) {
        self.go(vec![Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m }]);
        self.go(vec![]);
    }
    fn text(&mut self, s: &str) {
        self.go(vec![Event::Text(s.into())]);
    }
    fn ed(&self) -> (String, String) {
        self.a.ed_ref().map_or(Default::default(), |e| (e.title.clone(), e.text.all()))
    }
    fn focused(&self) -> bool {
        self.a.ed_ref().is_some_and(|e| self.ctx.memory(|m| m.has_focus(editor::id_of(&e.path))))
    }
}
impl Drop for Win {
    fn drop(&mut self) {
        // test hỏng giữa chừng thì App không được cứu file vào thư mục cấu hình của người dùng
        self.a.files().for_each(|f| f.text.mark_saved());
        let _ = std::fs::remove_dir_all(&self.d);
    }
}

#[test]
fn keyboard_stays_with_the_editor() {
    let mut w = Win::new("focus");
    assert!(w.focused());
    w.text("x");
    assert_eq!(w.ed(), ("b.c".into(), "xint b;\n".into()));
    // chuyển tab bằng phím rồi gõ ngay: b.c, Welcome, a.c
    w.key(CTRL, Key::F6);
    assert_eq!(w.ed().0, "");
    w.key(CTRL, Key::F6);
    w.text("y");
    assert_eq!(w.ed(), ("a.c".into(), "yint a;\nint aa;\nint aaa;\n".into()));
    // đóng tab sạch thì tab kế nhận phím
    w.a.pages.clear();
    w.a.open_file(&w.d.join("a.c"), None);
    w.a.open_file(&w.d.join("b.c"), None);
    w.go(vec![]);
    w.key(CTRL, Key::W);
    w.text("z");
    assert_eq!(w.ed(), ("a.c".into(), "zint a;\nint aa;\nint aaa;\n".into()));
    // Alt+Shift+O bật tắt Mark Occurrences, không gõ chữ O vào bài
    let on = w.a.cfg.mark_occurrences;
    let m = Modifiers { shift: true, ..Modifiers::ALT };
    w.go(vec![Event::Key { key: Key::O, physical_key: None, pressed: true, repeat: false, modifiers: m }, Event::Text("O".into())]);
    assert!(w.a.cfg.mark_occurrences != on && w.ed().1.starts_with("zint"));
    // Ctrl+Shift+F không mở hộp Find
    w.key(CS, Key::F);
    assert!(w.a.find.is_none());
    w.key(CTRL, Key::F);
    assert!(w.a.find.is_some());
}

#[test]
fn unsaved_code_is_never_dropped_silently() {
    let mut w = Win::new("prompt");
    let q = Project::create(&w.d.join("khac"), "khac", &mcu(), 9, None).unwrap().file();
    w.text("đ");
    let kept = "đint b;\n".to_string();
    // mở project khác, đóng hết tab, đóng project: đều phải hỏi, Cancel thì còn nguyên
    let ask: [fn(&mut Win, &Path); 4] = [|w, q| w.a.open_project(q), |w, _| w.key(CS, Key::W), |w, _| w.a.cmd("close-project"), |w, _| w.key(CTRL, Key::F4)];
    for f in ask {
        f(&mut w, &q);
        let m = w.a.msg.take().expect("phải hỏi trước khi bỏ code");
        assert_eq!(m.title, "Save Resource");
        w.a.pending = None;
        assert!(w.a.files().any(|f| f.text.all() == kept));
    }
    // Yes: lưu rồi mới chuyển project
    w.a.open_project(&q);
    w.a.msg = None;
    let f = w.a.pending.take().unwrap();
    f(&mut w.a, true);
    assert_eq!(std::fs::read_to_string(w.d.join("b.c")).unwrap(), kept);
    assert_eq!(w.a.proj.as_ref().unwrap().name(), "khac");
}

#[test]
fn conflict_does_not_stop_the_chain() {
    let mut w = Win::new("conflict");
    w.text("x");
    std::fs::write(w.d.join("b.c"), "sua o ngoai").unwrap();
    std::fs::File::open(w.d.join("b.c")).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
    let v = w.a.dirty();
    w.a.save_then(v, Box::new(|a| a.warn("xong", "")));
    assert_eq!(w.a.msg.take().unwrap().title, "Update conflict");
    assert_eq!(std::fs::read_to_string(w.d.join("b.c")).unwrap(), "sua o ngoai");
    let f = w.a.pending.take().unwrap();
    f(&mut w.a, true);
    assert_eq!(w.a.msg.take().unwrap().title, "xong");
    assert_eq!(std::fs::read_to_string(w.d.join("b.c")).unwrap(), "xint b;\n");
}

#[test]
fn breakpoints_and_marks_follow_the_code() {
    let mut w = Win::new("bps");
    let (a, b) = (w.d.join("a.c"), w.d.join("b.c"));
    w.a.open_file(&a, Some(1));
    w.go(vec![]);
    w.a.marks.insert(a.clone(), vec![]);
    w.a.ed().unwrap().marks = vec![(2, false, "loi".into())];
    w.a.toggle_bp(a.clone(), 1);
    w.a.toggle_bp(b.clone(), 0);
    w.key(NO, Key::Enter);
    let at = |w: &Win| w.a.cfg.bps.iter().map(|b| (b.file.file_name().unwrap().to_str().unwrap().to_string(), b.line)).collect::<Vec<_>>();
    assert_eq!(at(&w), [("a.c".into(), 2), ("b.c".into(), 0)]);
    assert_eq!(w.a.ed_ref().unwrap().marks[0].0, 3);
    w.key(CTRL, Key::Z);
    assert_eq!((at(&w)[0].1, w.a.ed_ref().unwrap().marks[0].0), (1, 2));
    // đóng rồi mở lại vẫn còn dấu lỗi
    w.key(CTRL, Key::W);
    w.a.open_file(&a, None);
    assert_eq!(w.a.ed_ref().unwrap().marks.len(), 1);
    // chương trình khác thêm một dòng vào đầu file
    std::fs::write(&a, "moi\nint a;\nint aa;\nint aaa;\n").unwrap();
    std::fs::File::open(&a).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
    w.a.ed().unwrap().reload().unwrap();
    w.go(vec![]);
    assert_eq!((at(&w)[0].1, w.a.ed_ref().unwrap().marks[0].0), (2, 3));
}

#[test]
fn search_sees_unsaved_text() {
    let mut w = Win::new("search");
    w.text("led ");
    w.a.search("led", "*", true, "project");
    assert_eq!(w.a.hits.list, [(w.d.join("b.c"), vec![(0, "led int b;".to_string())])]);
    w.a.search("aaa", "*", true, "file");
    assert!(w.a.hits.list.is_empty());
    w.a.search("aaa", "*", true, "workspace");
    assert_eq!(w.a.hits.list.len(), 1);
}

#[test]
fn project_tree_by_keyboard() {
    let mut w = Win::new("tree");
    w.a.pages.clear();
    w.a.focus = Slot::Left;
    w.key(NO, Key::ArrowDown);
    assert_eq!(w.a.tree_sel, [""]);
    w.key(NO, Key::ArrowDown);
    assert_eq!(w.a.tree_sel, ["a.c"]);
    w.key(NO, Key::ArrowLeft);
    w.key(NO, Key::ArrowLeft);
    assert!(w.a.tree_open.is_empty());
    w.key(NO, Key::ArrowRight);
    w.key(NO, Key::End);
    w.key(NO, Key::ArrowUp);
    w.key(NO, Key::Enter);
    assert_eq!(w.ed().0, "b.c");
}

#[test]
fn crash_leaves_a_copy_of_unsaved_code() {
    let mut w = Win::new("crash");
    w.text("chưa lưu ");
    w.a.rescue();
    let f = w.d.join("b.c.recovered");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "chưa lưu int b;\n");
    assert_eq!(w.a.cfg.rescued, [f.clone()]);
    w.a.rescue();
    assert_eq!(w.a.cfg.rescued.len(), 1);
    // panic ở ngoài lúc vẽ
    std::fs::remove_file(&f).unwrap();
    w.a.cfg.rescued.clear();
    w.text("x");
    let e = App::new(&w.ctx, Cfg::default(), w.d.join("khong co kho"), None);
    let mut a = std::mem::replace(&mut w.a, e);
    a.cfg.rescued.clear();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _a = a;
        panic!("panic cố ý trong test");
    }));
    assert!(r.is_err() && std::fs::read_to_string(&f).unwrap().contains('x'));
    w.a.cfg.rescued = vec![f.clone()];
    // lần mở sau báo và mở lại file đã cứu
    let ix = r#"{"mcus":[],"components":[],"examples":[],"boards":[]}"#;
    std::fs::write(w.d.join("index.json"), ix).unwrap();
    let mut b = App::new(&w.ctx, w.a.cfg.clone(), w.d.clone(), None);
    assert_eq!(b.msg.take().unwrap().title, "Recovered files");
    let g = b.pending.take().unwrap();
    g(&mut b, true);
    assert_eq!(b.ed_ref().unwrap().path, f);
    assert!(b.cfg.rescued.is_empty() && b.pages.iter().any(|p| matches!(p, Page::Welcome)));
}

/// Mở từng hộp thoại, từng khung rồi gõ vài phím: không được panic và code không đổi.
#[test]
fn every_dialog_and_view_draws() {
    use crate::dialogs::Dlg;
    let mut w = Win::new("draw");
    let was = w.ed();
    let mk: [fn(&App) -> Option<Dlg>; 10] =
        [|a| Some(Dlg::wizard(a)), |a| Some(Dlg::prefs(a)), |a| Some(Dlg::toolchain(a)), |a| Some(Dlg::targets(a)), |a| Some(Dlg::search(a)), |a| Some(Dlg::goto(a)), |a| Some(Dlg::group(a)), Dlg::rename, |a| Some(Dlg::outline(a)), |a| Some(Dlg::elements(a))];
    for f in mk {
        w.a.tree_sel = vec!["b.c".into()];
        w.a.dlg = f(&w.a);
        assert!(w.a.dlg.is_some());
        w.go(vec![]);
        w.text("đ");
        w.key(NO, Key::ArrowDown);
        w.key(NO, Key::Backspace);
        w.key(NO, Key::Escape);
        (w.a.dlg, w.a.msg, w.a.pending) = (None, None, None);
        w.go(vec![]);
        assert!(w.ed() == was && w.focused());
    }
    for id in "config repo welcome v-project v-components v-help v-outline v-peripherals v-breakpoints v-console v-debug v-disassembly v-expressions v-semihosting v-membrowser v-registers v-variables find occur layout".split(' ') {
        w.a.cmd(id);
        w.go(vec![]);
        w.go(vec![]);
    }
}

#[test]
fn preferences_change_the_editor() {
    let mut w = Win::new("prefs");
    let c = |w: &Win| (w.a.cfg.tab_width, w.a.cfg.spaces_for_tabs, w.a.cfg.font_size);
    let open = |w: &mut Win, tab: &str| {
        w.a.dlg = Some(crate::dialogs::Dlg::prefs(&w.a));
        if let Some(crate::dialogs::Dlg::Prefs(f, _)) = &mut w.a.dlg {
            f.set("e_tab", tab);
            f.check("e_soft", true);
        }
        w.go(vec![]);
        w.key(NO, Key::Enter);
    };
    open(&mut w, "0");
    assert_eq!(c(&w), (4, false, 10));
    assert_eq!(w.a.msg.take().unwrap().title, "Preferences");
    assert!(w.a.dlg.is_some());
    w.a.dlg = None;
    open(&mut w, "2");
    assert_eq!(c(&w), (2, true, 10));
    assert!(w.a.dlg.is_none());
    w.go(vec![]);
    w.key(NO, Key::Tab);
    assert_eq!(w.ed().1, "  int b;\n");
    // cấu hình cũ chưa có các mục mới, hay ghi số vô lý
    let old: Cfg = serde_json::from_str(r#"{"font_size":0,"tab_width":900}"#).unwrap();
    assert_eq!((old.look().tab, old.look().size, old.line_numbers, old.mark_occurrences), (16, 6.0 * 1.3, true, true));
}
