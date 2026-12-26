//! Kiểm tra trên board STM32F0 thật. Chỉ chạy khi gọi rõ:
//! cargo test -p stm32-core --test board -- --ignored --nocapture
//! Flash và option bytes được sao lưu trước và trả lại sau, kể cả khi test hỏng.
//! Bản sao flash nằm trong thư mục tạm, chỉ xóa khi đã trả lại và so khớp.
use std::time::{Duration, Instant};
use stm32_core::{connect, dwarf::Dbg, flash, target::ResetKind, ConnectCfg, Image, Mode, ProgOpts, Target};

const ELF: &[u8] = include_bytes!("data/mau.elf");
const FLASH: u32 = 0x0800_0000;
const RAM: u32 = 0x2000_0000;

fn open(mode: Mode) -> Target {
    let t = connect(&ConnectCfg { mode, ..Default::default() }).unwrap_or_else(|e| panic!("{mode:?}: {e:#}"));
    assert!(!t.info.sim, "đang dùng chip ảo, bỏ STM32_CHIP_AO đi");
    t
}
fn quiet(_: stm32_core::Stage, _: f32) {}
fn verify() -> ProgOpts {
    ProgOpts { verify: true, ..Default::default() }
}
fn wait_halt(t: &mut Target) -> u32 {
    let s = Instant::now();
    while !t.link.halted().unwrap() {
        assert!(s.elapsed() < Duration::from_secs(2), "không dừng");
    }
    t.link.reg(15).unwrap()
}

struct Restore {
    data: Vec<u8>,
    ob: flash::OptionBytes,
    file: std::path::PathBuf,
}
impl Restore {
    fn new(t: &mut Target) -> Self {
        let data = t.read_vec(FLASH, t.info.flash_kb as usize * 1024).unwrap();
        let ob = flash::read_options(&mut *t.link, &t.info).unwrap();
        let file = std::env::temp_dir().join(format!("stm32-sao-luu-{}.bin", std::process::id()));
        std::fs::write(&file, &data).unwrap();
        println!("sao lưu flash: {}, {ob:?}", file.display());
        Restore { data, ob, file }
    }
    fn put_back(&self) -> anyhow::Result<()> {
        let mut t = connect(&ConnectCfg { mode: Mode::UnderReset, ..Default::default() })?;
        if flash::read_options(&mut *t.link, &t.info)? != self.ob {
            flash::write_options(&mut *t.link, &t.info, &self.ob)?;
        }
        let n = self.data.iter().rposition(|&b| b != 0xff).map_or(0, |i| (i + 4) & !3);
        t.erase_all()?;
        t.program(&Image { segs: vec![(FLASH, self.data[..n].to_vec())] }, verify(), &mut quiet)?;
        anyhow::ensure!(t.read_vec(FLASH, self.data.len())? == self.data, "nội dung chưa khớp");
        t.link.reset(ResetKind::System, false)
    }
}
impl Drop for Restore {
    fn drop(&mut self) {
        for _ in 0..3 {
            match self.put_back() {
                Ok(()) => {
                    let _ = std::fs::remove_file(&self.file);
                    return println!("đã trả lại chương trình cũ");
                }
                Err(e) => println!("chưa trả lại được: {e:#}"),
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        println!("CHIP CHƯA ĐƯỢC TRẢ LẠI. Nạp lại bằng: ST-LINK_CLI -c SWD UR -P {} 0x08000000 -V", self.file.display());
    }
}

#[test]
#[ignore = "cần board thật"]
fn everything_on_a_real_board() {
    // HotPlug không được dừng hay reset chip
    let mut t = open(Mode::HotPlug);
    println!("{:?}", t.info);
    let run = !t.link.halted().unwrap();
    let size = t.info.flash_kb as usize * 1024;
    let keep = Restore::new(&mut t);
    assert_eq!(!t.link.halted().unwrap(), run);
    drop(t);

    let mut t = open(Mode::UnderReset);
    assert!(t.link.halted().unwrap());
    drop(t);
    t = open(Mode::Normal);
    assert!(t.link.halted().unwrap());
    assert_eq!(t.link.reg(15).unwrap(), t.link.read32(FLASH + 4).unwrap() & !1, "dừng ở Reset_Handler");

    // RAM: địa chỉ và độ dài lẻ, vượt ranh giới 1 KB
    let pat: Vec<u8> = (0..3001u32).map(|i| (i * 7 + i / 256) as u8).collect();
    for (at, n) in [(0, 1), (1, 1), (1, 2), (2, 2), (3, 6), (0x3fe, 5), (0x3fd, 3001), (0, 2048), (64, 64)] {
        t.link.write(RAM + at, &pat[..n]).unwrap();
        assert!(t.read_vec(RAM + at, n).unwrap() == pat[..n], "RAM +{at} dài {n}");
    }
    t.link.write16(RAM + 0x102, 0xbeef).unwrap();
    assert_eq!(t.read_vec(RAM + 0x102, 2).unwrap(), [0xef, 0xbe]);

    // thanh ghi
    for n in [0u8, 7, 12, 14] {
        t.link.set_reg(n, 0x1234_5670 + n as u32).unwrap();
        assert_eq!(t.link.reg(n).unwrap(), 0x1234_5670 + n as u32);
    }

    // xóa cả chip rồi ghi kín 64 KB
    t.erase_all().unwrap();
    assert_eq!(t.blank_check().unwrap(), None);
    let mut x = 1u32;
    let full: Vec<u8> = (0..size)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        })
        .collect();
    let s = Instant::now();
    t.program(&Image { segs: vec![(FLASH, full.clone())] }, verify(), &mut quiet).unwrap();
    println!("ghi và kiểm tra {size} byte: {:?}", s.elapsed());

    // xóa một trang không đụng trang bên cạnh
    t.erase_page(FLASH + 0x1400, 1024).unwrap();
    let got = t.read_vec(FLASH, size).unwrap();
    assert!(got[0x1400..0x1800].iter().all(|&b| b == 0xff));
    assert!(got[..0x1400] == full[..0x1400] && got[0x1800..] == full[0x1800..]);

    // ghi đè lên chỗ đã có dữ liệu mà không xóa: phải báo đúng địa chỉ
    let e = t.program(&Image { segs: vec![(FLASH + 0x100, vec![0x55; 4])] }, ProgOpts { skip_erase: true, ..Default::default() }, &mut quiet).unwrap_err();
    println!("ghi đè: {e:#}");
    assert!(format!("{e:#}").contains("0x08000100"));

    // sửa vài byte tại chỗ, địa chỉ lẻ, vắt qua hai trang
    t.patch(FLASH + 0x7fd, &[1, 2, 3, 4, 5, 6]).unwrap();
    let mut want = got;
    want[0x7fd..0x803].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
    assert!(t.read_vec(FLASH, size).unwrap() == want);

    // tần số thấp nhất: khối 1 KB mất vài giây
    drop(t);
    let mut slow = connect(&ConnectCfg { khz: 5, mode: Mode::HotPlug, ..Default::default() }).unwrap();
    assert_eq!(slow.info.khz, 5);
    assert!(slow.read_vec(FLASH, 1024).unwrap() == want[..1024]);
    drop(slow);
    t = open(Mode::Normal);

    // watchdog đang chạy (khoảng 0,4 giây) không được cắt ngang lúc nạp 64 KB
    t.link.write32(0x4000_3000, 0xcccc).unwrap();
    let rcc = t.link.read32(0x4002_1018).unwrap();
    t.program(&Image { segs: vec![(FLASH, full.clone())] }, verify(), &mut quiet).unwrap();

    assert_eq!(t.link.read32(0x4002_1018).unwrap(), rcc, "clock của DBGMCU phải trả về như cũ");

    // chạy chương trình mẫu: breakpoint, bước lệnh, đọc biến
    let img = Image::from_elf(ELF).unwrap();
    t.program(&img, verify(), &mut quiet).unwrap();
    t.link.reset(ResetKind::System, true).unwrap();
    let d = Dbg::parse(ELF).unwrap();
    let line = include_str!("data/mau.c").lines().position(|l| l.contains("return tong;")).unwrap() as u32 + 1;
    let at = d.addr_of("mau.c", line).unwrap().0;
    let slots = t.link.bp_slots().unwrap();
    assert_eq!(slots, 4, "Cortex-M0 của STM32F0 có 4 breakpoint");
    for slot in 0..slots as usize {
        t.link.reset(ResetKind::System, true).unwrap();
        t.link.set_bp(slot, Some(at)).unwrap();
        t.link.run().unwrap();
        assert_eq!(wait_halt(&mut t), at, "breakpoint {slot}");
        // chạy tiếp từ chính breakpoint phải gặp lại nó ở vòng sau
        t.link.run().unwrap();
        assert_eq!(wait_halt(&mut t), at);
        t.link.step().unwrap();
        assert_ne!(t.link.reg(15).unwrap(), at, "bước qua breakpoint");
        t.link.set_bp(slot, None).unwrap();
    }
    t.link.reset(ResetKind::System, true).unwrap();
    t.link.set_bp(0, Some(at)).unwrap();
    // reset không được làm mất breakpoint
    t.link.reset(ResetKind::Hardware, true).unwrap();
    t.link.run().unwrap();
    wait_halt(&mut t);
    t.link.run().unwrap();
    assert_eq!(wait_halt(&mut t), at);
    let regs: [u32; 16] = std::array::from_fn(|i| t.link.reg(i as u8).unwrap());
    let mut mem = |a: u32, n: usize| t.read_vec(a, n).ok();
    let st = d.unwind(regs, &mut mem);
    assert_eq!(st.iter().map(|f| f.func.as_str()).collect::<Vec<_>>(), ["cong", "tinh", "main"]);
    for (e, k, v) in [("tong", 0, "3"), ("g->b", 1, "-7"), ("goi.c", 0, "XANH"), ("thuc", 0, "1.5")] {
        let i = d.expr(e, Some(&st[k]), &mut mem).unwrap();
        assert_eq!(d.show(&i, &st[k].regs, &mut mem), v, "{e}");
    }
    // sửa flash lúc chương trình đang chạy không được làm hỏng RAM của nó
    t.link.set_bp(0, None).unwrap();
    let ram = t.read_vec(RAM, 2048).unwrap();
    let pc = t.link.reg(15).unwrap();
    t.patch(FLASH + 0x8001, &[0x12]).unwrap();
    assert!(t.read_vec(RAM, 2048).unwrap() == ram);
    assert_eq!(t.link.reg(15).unwrap(), pc);
    assert_eq!(t.read_vec(FLASH + 0x8000, 3).unwrap()[1], 0x12);
    assert!(t.link.set_bp(0, Some(RAM + 0x100)).is_err(), "FPB không đặt được breakpoint trong RAM");

    // bước từng lệnh phải giống hệt chip ảo
    let mut sim = stm32_core::target::sim_target(stm32_core::sim::Sim::f051r8());
    sim.program(&img, verify(), &mut quiet).unwrap();
    sim.link.reset(ResetKind::System, true).unwrap();
    t.link.set_bp(0, None).unwrap();
    t.link.reset(ResetKind::System, true).unwrap();
    for i in 0..300 {
        let (a, b) = (t.link.reg(15).unwrap(), sim.link.reg(15).unwrap());
        assert_eq!(a, b, "lệnh thứ {i}: chip 0x{a:08x}, chip ảo 0x{b:08x}");
        t.link.step().unwrap();
        sim.link.step().unwrap();
    }

    // chạy rồi dừng
    t.link.run().unwrap();
    assert!(!t.link.halted().unwrap());
    t.link.halt().unwrap();
    assert!(t.link.halted().unwrap());
    t.link.reset(ResetKind::System, false).unwrap();
    assert!(!t.link.halted().unwrap());

    // option bytes: chỉ đổi hai byte dữ liệu tự do rồi trả lại
    let old = flash::read_options(&mut *t.link, &t.info).unwrap();
    assert_eq!(old.level(t.info.dev_id), 0);
    let mut new = old.clone();
    new.data = [0x5a, 0xc3];
    flash::write_options(&mut *t.link, &t.info, &new).unwrap();
    let got = flash::read_options(&mut *t.link, &t.info).unwrap();
    flash::write_options(&mut *t.link, &t.info, &old).unwrap();
    assert_eq!(got, new);
    assert_eq!(flash::read_options(&mut *t.link, &t.info).unwrap(), old);
    assert!(t.compare(&img, &mut quiet).unwrap().is_none(), "đổi option bytes không được làm mất flash");

    // Hardware Reset: phải là chân NRST kéo xuống chứ không phải reset bằng phần mềm, rồi chương trình chạy tiếp
    const RCC_CSR: u32 = 0x4002_1024;
    t.link.reset(ResetKind::System, false).unwrap();
    let soft = t.link.read32(RCC_CSR).unwrap();
    t.link.write32(RCC_CSR, 1 << 24).unwrap();
    t.link.reset(ResetKind::Hardware, false).unwrap();
    let hard = t.link.read32(RCC_CSR).unwrap();
    println!("RCC_CSR sau reset: System 0x{soft:08x}, Hardware 0x{hard:08x}");
    assert!(soft & 1 << 28 != 0 && hard & 1 << 28 == 0 && hard & 1 << 26 != 0);
    assert!(!t.link.halted().unwrap());

    // khóa ghi 4 trang đầu: nạp thẳng bị từ chối, nạp qua without_wrp được và khóa còn nguyên
    let mut lock = old.clone();
    lock.wrp[0] = 0xfe;
    flash::write_options(&mut *t.link, &t.info, &lock).unwrap();
    assert!(t.write_protected(&[(FLASH, 4)]).unwrap() && !t.write_protected(&[(FLASH + 0x1000, 4)]).unwrap());
    let e = t.program(&img, verify(), &mut quiet).unwrap_err();
    println!("nạp khi đang khóa: {e:#}");
    assert!(t.compare(&img, &mut quiet).unwrap().is_none(), "vùng khóa không được đổi");
    let new = Image { segs: vec![(FLASH, full[..0x1800].to_vec())] };
    for img in [&new, &img] {
        let mut done = None;
        t.without_wrp(|t| {
            done = Some(t.program(img, verify(), &mut quiet));
            t.link.reset(ResetKind::System, true).unwrap();
        })
        .unwrap();
        done.unwrap().unwrap();
        assert!(t.compare(img, &mut quiet).unwrap().is_none());
        assert_eq!(flash::read_options(&mut *t.link, &t.info).unwrap(), lock);
    }
    t.without_wrp(|t| t.link.reset(ResetKind::System, false).unwrap()).unwrap();
    assert!(!t.link.halted().unwrap(), "chương trình phải chạy tiếp sau khi trả lại khóa");
    flash::write_options(&mut *t.link, &t.info, &old).unwrap();
    assert_eq!(flash::read_options(&mut *t.link, &t.info).unwrap(), old);
    drop(t);
    drop(keep);
}
