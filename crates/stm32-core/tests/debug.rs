//! Nạp chương trình mẫu vào chip ảo rồi debug bằng thông tin trong .elf.
use stm32_core::{dwarf::Dbg, sim::Sim, target::{sim_target, ResetKind}, Image, ProgOpts, Target};

const ELF: &[u8] = include_bytes!("data/mau.elf");

fn start() -> (Dbg, Target) {
    let mut t = sim_target(Sim::f051r8());
    t.program(&Image::from_elf(ELF).unwrap(), ProgOpts { verify: true, ..Default::default() }, &mut |_, _| {}).unwrap();
    t.link.reset(ResetKind::System, true).unwrap();
    (Dbg::parse(ELF).unwrap(), t)
}
fn run_to(t: &mut Target, addr: u32) {
    t.link.set_bp(0, Some(addr)).unwrap();
    t.link.run().unwrap();
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        if t.link.halted().unwrap() {
            return;
        }
    }
    panic!("không dừng ở 0x{addr:08x}");
}
fn regs(t: &mut Target) -> [u32; 16] {
    std::array::from_fn(|i| t.link.reg(i as u8).unwrap())
}
fn line_of(text: &str) -> u32 {
    include_str!("data/mau.c").lines().position(|l| l.contains(text)).unwrap() as u32 + 1
}

#[test]
fn stop_in_nested_call_and_read_variables() {
    let (d, mut t) = start();
    let (addr, line) = d.addr_of("mau.c", line_of("return tong;")).unwrap();
    assert_eq!(line, line_of("return tong;"));
    run_to(&mut t, addr);
    run_to(&mut t, addr);
    let r = regs(&mut t);
    let mut mem = |a: u32, n: usize| t.read_vec(a, n).ok();
    let st = d.unwind(r, &mut mem);
    assert_eq!(st.iter().map(|f| f.func.as_str()).collect::<Vec<_>>(), ["cong", "tinh", "main"]);
    assert_eq!(st[1].line, line_of("kq = cong(kq, mang[i]);"));
    assert_eq!(st[2].line, line_of("kq = tinh(&goi);"));

    let mut show = |e: &str, k: usize| d.expr(e, Some(&st[k]), &mut mem).map(|i| d.show(&i, &st[k].regs, &mut mem));
    assert_eq!(show("x", 0).unwrap(), "1");
    assert_eq!(show("tong", 0).unwrap(), "3");
    assert_eq!(show("i", 1).unwrap(), "1");
    assert_eq!(show("g->b", 1).unwrap(), "-7");
    assert_eq!(show("mang[i]", 1).unwrap(), "2");
    assert_eq!(show("goi.a", 0).unwrap(), "65 'A'");
    assert_eq!(show("goi.c", 0).unwrap(), "XANH");
    assert_eq!(show("goi.p", 0).unwrap(), "5");
    assert_eq!(show("goi.q", 0).unwrap(), "17");
    assert_eq!(show("ten", 0).unwrap(), "\"xin\"");
    assert_eq!(show("thuc", 0).unwrap(), "1.5");
    assert_eq!(show("goi", 0).unwrap(), "{...}");
    // phép tính: ưu tiên, kết hợp trái, ngoặc, dấu một ngôi, số thực, con trỏ
    for (e, v) in [
        ("x + tong * 2", "7"),
        ("10 - 3 - 2", "5"),
        ("(x + tong) * 2", "8"),
        ("-goi.b + 1", "8"),
        ("goi.b < 0 && x == 1", "1"),
        ("!x", "0"),
        ("~0", "-1"),
        ("mang[x + 1] << 4 | 1", "49"),
        ("0xff & ~0xf", "240"),
        ("thuc * 2", "3"),
        ("*(&goi.b)", "-7"),
    ] {
        assert_eq!(show(e, 0).as_deref(), Ok(v), "{e}");
    }
    assert_eq!(show("g->b * -1", 1).unwrap(), "7");
    assert_eq!(show("*(mang + 1)", 1).unwrap_err(), "Argument to arithmetic operation not a number or boolean.");
    assert_eq!(show("x / 0", 0).unwrap_err(), "Division by zero");
    assert_eq!(show("x +", 0).unwrap_err(), "A syntax error in expression.");
    assert_eq!(show("khongco", 0).unwrap_err(), "No symbol \"khongco\" in current context.");
}

#[test]
fn types_and_lines() {
    let (d, _) = start();
    let g = |n: &str| d.globals.iter().find(|v| v.name == n).unwrap();
    assert_eq!(d.type_name(g("mang").ty), "int [4]");
    assert_eq!(d.type_name(g("goi").ty), "Goi");
    assert_eq!(d.type_name(g("dem").ty), "volatile int");
    let m = d.func_break("main").unwrap();
    assert_eq!(d.line_at(m).unwrap().1, line_of("RCC_AHBENR |="));
    assert_eq!(d.sym_at(m).unwrap().0, "main");
}

#[test]
fn whole_program_runs() {
    let (_, mut t) = start();
    t.link.run().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(10));
    t.link.halt().unwrap();
    // PC8 được bật
    assert_eq!(t.link.read32(0x4800_0814).unwrap(), 1 << 8);
}
