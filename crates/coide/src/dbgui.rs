//! Các khung nhìn khi debug: Debug, Variables, Expressions, Registers, Memory, Disassembly, Peripherals, Breakpoints.
use crate::{
    debug::{Asm, Op, Periph, Session, Why},
    dialogs::Dlg,
    ui::{self, hex},
    views::clip,
    App, View,
};
use egui::{pos2, vec2, Align2, Color32, Id, Key, Rect, Sense, Stroke, Ui};
use std::{collections::HashSet, path::PathBuf};
use stm32_core::dwarf::{Frame, Item, Place};
use winkit::{skin, MenuItem};

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Fmt {
    #[default]
    Natural,
    Hex,
    Decimal,
    Binary,
}

#[derive(Default)]
pub struct DbgView {
    /// Instruction Stepping Mode.
    pub inst: bool,
    pub bp_sel: usize,
    /// Dòng nguồn đang đứng (file, dòng từ 0).
    pub pc: Option<(PathBuf, usize)>,
    pub per: Vec<Periph>,
    /// Số thứ tự phiên debug, để bỏ tin nhắn đến muộn.
    pub gen: u32,
    /// Cuộn Disassembly theo PC ở lần vẽ tới.
    pub follow: bool,
    open: HashSet<String>,
    sel: String,
    edit: Option<(String, String)>,
    fmt: Fmt,
    /// Ô địa chỉ và địa chỉ đang xem của Memory (0) và Memory Browser (1).
    addr: [String; 2],
    base: [Option<u32>; 2],
    mons: Vec<(String, u32)>,
    dis: String,
    root_closed: bool,
}
impl DbgView {
    pub fn reset(&mut self) {
        self.pc = None;
        self.edit = None;
        self.follow = true;
        self.open.insert("regs".into());
    }
}

/// Một dòng của bảng dạng cây.
struct Line {
    depth: usize,
    key: String,
    open: Option<bool>,
    icon: &'static str,
    cells: Vec<String>,
    changed: bool,
    /// Nơi ghi khi sửa giá trị: (chỗ, số byte).
    to: Option<(Place, u32)>,
}
enum Hit {
    Toggle(String),
    Edit(Place, u32, String),
    Double,
    Context(egui::Pos2),
    /// Gõ biểu thức mới ngay trong bảng Expressions.
    New(String),
}
const NEW_EXPR: &str = "ex-new";

/// Đổi chuỗi số nguyên sang cách viết đang chọn.
fn form(s: &str, f: Fmt, size: u32) -> String {
    let head = s.split(' ').next().unwrap_or("");
    let n = head.strip_prefix("0x").map_or_else(|| head.parse::<i64>().ok(), |h| i64::from_str_radix(h, 16).ok());
    let Some(n) = n.filter(|_| f != Fmt::Natural) else { return s.into() };
    let m = if size >= 8 { u64::MAX } else { (1u64 << (8 * size.max(1))) - 1 };
    let u = n as u64 & m;
    match f {
        Fmt::Hex => format!("0x{u:x}"),
        Fmt::Binary => format!("0b{u:b}"),
        _ => n.to_string(),
    }
}
/// Số người dùng gõ: 10, 0x1f, 0b101, 'a', -3.
fn number(s: &str) -> Option<i64> {
    let s = s.trim();
    let (neg, t) = s.strip_prefix('-').map_or((false, s), |t| (true, t));
    let l = t.to_lowercase();
    let v = if let Some(h) = l.strip_prefix("0x") {
        i64::from_str_radix(h, 16).ok()?
    } else if let Some(b) = l.strip_prefix("0b") {
        i64::from_str_radix(b, 2).ok()?
    } else if let (Some('\''), Some(c), 3) = (t.chars().next(), t.chars().nth(1), t.chars().count()) {
        c as i64
    } else {
        l.parse().ok()?
    };
    Some(if neg { -v } else { v })
}

const REGS: [&str; 19] = ["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr", "pc", "xpsr", "msp", "psp"];

/// Thêm một biến và các thành phần con đang mở vào bảng.
fn add_item(s: &Session, out: &mut Vec<Line>, seen: &mut Vec<(String, String)>, open: &HashSet<String>, f: Fmt, depth: usize, path: String, name: String, ty: usize, it: Option<&Item>) {
    let regs = s.cur().map_or([0; 16], |f| f.regs);
    let mut m = |a: u32, n: usize| s.mem(a, n);
    let val = it.map_or("<optimized out>".into(), |i| s.dbg.show(i, &regs, &mut m));
    let kids = it.is_some() && s.dbg.has_kids(ty);
    let on = kids && open.contains(&path);
    let changed = !kids && s.old.get(&path).is_some_and(|o| *o != val);
    seen.push((path.clone(), val.clone()));
    let size = s.dbg.size(ty);
    let edit = it.filter(|i| i.bits.is_none() && !matches!(i.place, Place::Val(_)) && size <= 8 && val != "{...}").map(|i| (i.place.clone(), size));
    out.push(Line { depth, key: path.clone(), open: kids.then_some(on), icon: "eclipse.debug.ui/full/obj16/genericvariable_obj", cells: vec![name, s.dbg.type_name(ty), form(&val, f, size)], changed, to: edit });
    if let (true, Some(i)) = (on, it) {
        for k in s.dbg.kids(i, &regs, &mut m) {
            add_item(s, out, seen, open, f, depth + 1, format!("{path}/{}", k.name), k.name.clone(), k.ty, Some(&k));
        }
    }
}

impl App {
    pub fn debug_items(&self) -> Vec<(&'static str, &'static str, &'static str, &'static str, bool, &'static str)> {
        let run = self.ses.as_ref().is_some_and(|s| s.running);
        let halt = self.ses.is_some() && !run;
        let v = [
            ("dbg-reset", "eclipse.debug.ui/debug/rest", "eclipse.debug.ui/debugDisable/dreset", "Reset", "", halt, "0"),
            ("dbg-resume", "eclipse.debug.ui/debug/resume_co", "eclipse.debug.ui/debugDisable/resume_co", "Run", "F5", halt, ">"),
            ("dbg-suspend", "eclipse.debug.ui/debug/suspend_co", "eclipse.debug.ui/debugDisable/suspend_co", "Suspend", "F9", run, "||"),
            ("dbg-stop", "eclipse.debug.ui/debug/terminate_co", "eclipse.debug.ui/debugDisable/terminate_co", "Terminate", "Ctrl+F5", self.ses.is_some(), "x"),
            ("dbg-into", "eclipse.debug.ui/debug/stepinto_co", "eclipse.debug.ui/debugDisable/stepinto_co", "Step Into", "F11", halt, "i"),
            ("dbg-over", "eclipse.debug.ui/debug/stepover_co", "eclipse.debug.ui/debugDisable/stepover_co", "Step Over", "F10", halt, "o"),
            ("dbg-return", "eclipse.debug.ui/debug/stepreturn_co", "eclipse.debug.ui/debugDisable/stepreturn_co", "Step Return", "Ctrl+F11", halt && self.ses.as_ref().is_some_and(|s| s.frames.len() > 1), "r"),
            ("dbg-line", "eclipse.debug.ui/debug/runtoline_co", "eclipse.debug.ui/debugDisable/runtoline_co", "Run to Line", "Ctrl+R", halt && self.ed_ref().is_some(), "l"),
        ];
        v.into_iter().map(|(id, a, b, l, k, on, alt)| (id, if on { a } else { b }, l, k, on, alt)).collect()
    }
    pub fn debug_cmd(&mut self, id: &str) {
        match id {
            "dbg-stop" => return self.end_debug(),
            "dbg-inst" => return self.dv.inst ^= true,
            "dbg-watch" => {
                let w = self.ed_ref().map_or(String::new(), |e| if e.text.has_sel() { e.text.selected() } else { let (a, b) = e.text.word_at(e.text.cur); e.text.slice(a, b) });
                self.dlg = Some(Dlg::input("Expression to watch:", "Add Watch Expression", w.trim(), |a, s| {
                    a.cfg.exprs.push(s);
                    a.store();
                    a.show_view(View::Expressions);
                }));
                return;
            }
            _ => {}
        }
        let inst = self.dv.inst;
        let at = self.ed_ref().map(|e| (e.path.clone(), e.text.cur.0));
        let Some(s) = &mut self.ses else { return };
        let op = match id {
            "dbg-suspend" => return s.suspend(),
            "dbg-reset" => Op::Reset,
            "dbg-resume" => Op::Resume,
            "dbg-into" | "dbg-over" => {
                let over = id == "dbg-over";
                if inst { Op::Inst(over) } else { Op::Line(over) }
            }
            "dbg-return" if s.frames.len() > 1 => Op::Return,
            "dbg-line" => match at.and_then(|(f, l)| s.dbg.addr_of(&f.to_string_lossy(), l as u32 + 1)) {
                Some((a, _)) => Op::RunTo(a),
                None => return,
            },
            _ => return,
        };
        if !s.running {
            s.op(op);
            self.dv.pc = None;
            self.dv.edit = None;
        }
    }
    pub fn dbg_tools(&self, v: View) -> Vec<(&'static str, &'static str, &'static str, bool, bool)> {
        let halt = self.ses.as_ref().is_some_and(|s| !s.running);
        match v {
            View::Expressions => vec![
                ("ex-add", "eclipse.debug.ui/full/elcl16/monitorexpression_tsk", "Create a new watch expression", true, false),
                ("ex-del", "eclipse.debug.ui/full/elcl16/rem_co", "Remove Selected Expressions", self.dv.sel.starts_with("ex:"), false),
                ("ex-clear", "eclipse.debug.ui/full/elcl16/rem_all_co", "Remove All Expressions", !self.cfg.exprs.is_empty(), false),
            ],
            View::Memory => vec![("mem-add", "eclipse.debug.ui/full/elcl16/monitorexpression_tsk", "Add Memory Monitor", halt, false), ("mem-del", "eclipse.debug.ui/full/elcl16/rem_co", "Remove Memory Monitor", !self.dv.mons.is_empty(), false)],
            View::Peripherals | View::Registers | View::MemoryBrowser | View::Disassembly => vec![("dbg-refresh", "coocox.builder.ui/refresh", "Refresh", halt, false)],
            _ => vec![],
        }
    }

    pub fn dbg_view(&mut self, ui: &mut Ui, v: View, r: Rect, _focus: bool) {
        match v {
            View::Breakpoints => return self.breakpoints(ui, r),
            View::Semihosting => {
                let live = self.live();
                self.semi.show(ui, "semi", r, live);
                return;
            }
            _ => {}
        }
        if self.ses.is_none() {
            if v == View::Peripherals {
                skin::text(ui.painter(), r.min + vec2(5.0, 4.0), Align2::LEFT_TOP, "The peripheral view is available when debugging.", skin::ide_font(), Color32::BLACK);
            }
            return;
        }
        match v {
            View::Debug => self.stack_view(ui, r),
            View::Variables => {
                let mut out = vec![];
                let mut seen = vec![];
                if let Some((s, f)) = self.ses.as_ref().filter(|s| !s.running).and_then(|s| Some((s, s.cur()?))) {
                    let l = s.dbg.locals(f, &mut |a, n| s.mem(a, n));
                    for (n, ty, it) in l {
                        add_item(s, &mut out, &mut seen, &self.dv.open, self.dv.fmt, 0, format!("{}:{n}", f.func), n, ty, it.as_ref());
                    }
                }
                self.values(ui, "vars", r, &["Name", "Type", "Value"], out, seen);
            }
            View::Expressions => {
                let mut out = vec![];
                let mut seen = vec![];
                if let Some(s) = &self.ses {
                    for (i, e) in self.cfg.exprs.iter().enumerate() {
                        let path = format!("ex:{i}:{e}");
                        let r = if s.running { Err(String::new()) } else { s.dbg.expr(e, s.cur(), &mut |a, n| s.mem(a, n)) };
                        match r {
                            Ok(it) => add_item(s, &mut out, &mut seen, &self.dv.open, self.dv.fmt, 0, path, e.clone(), it.ty, Some(&it)),
                            Err(m) => out.push(Line { depth: 0, key: path, open: None, icon: "eclipse.debug.ui/full/obj16/expression_obj", cells: vec![e.clone(), String::new(), if m.is_empty() { m } else { format!("Error: {m}") }], changed: false, to: None }),
                        }
                    }
                }
                out.push(Line { depth: 0, key: NEW_EXPR.into(), open: None, icon: "eclipse.debug.ui/full/elcl16/monitorexpression_tsk", cells: vec!["Add new expression".into(), String::new(), String::new()], changed: false, to: None });
                self.values(ui, "exprs", r, &["Expression", "Type", "Value"], out, seen);
            }
            View::Registers => {
                let mut out = vec![];
                let mut seen = vec![];
                if let Some(s) = &self.ses {
                    let on = self.dv.open.contains("regs");
                    out.push(Line { depth: 0, key: "regs".into(), open: Some(on), icon: "eclipse.debug.ui/full/obj16/genericreggroup_obj", cells: vec!["General Registers".into(), String::new(), "General Purpose and FPU Register Group".into()], changed: false, to: None });
                    let regs = s.cur().filter(|_| s.frame > 0).map_or(s.regs, |f| {
                        let mut r = s.regs;
                        r[..16].copy_from_slice(&f.regs);
                        r
                    });
                    for (i, n) in REGS.iter().enumerate().filter(|_| on) {
                        let v = regs[i];
                        let t = match i {
                            0..=12 => (v as i32).to_string(),
                            15 => format!("0x{v:x}{}", s.dbg.sym_at(v).map_or(String::new(), |(n, o)| if o == 0 { format!(" <{n}>") } else { format!(" <{n}+{o}>") })),
                            _ => format!("0x{v:x}"),
                        };
                        let key = format!("reg:{n}");
                        let ch = s.old.get(&key).is_some_and(|o| *o != t);
                        seen.push((key.clone(), t.clone()));
                        out.push(Line { depth: 1, key, open: None, icon: "eclipse.debug.ui/full/obj16/genericregister_obj", cells: vec![n.to_string(), if s.running { String::new() } else { form(&t, self.dv.fmt, 4) }, String::new()], changed: ch, to: (s.frame == 0 && !s.running).then_some((Place::Reg(i as u8), 4)) });
                    }
                }
                self.values(ui, "regs", r, &["Name", "Value", "Description"], out, seen);
            }
            View::Peripherals => self.peripherals(ui, r),
            View::Disassembly => self.disasm(ui, r),
            View::Memory => self.memory(ui, r, 0),
            View::MemoryBrowser => self.memory(ui, r, 1),
            _ => {}
        }
    }

    /// Bảng giá trị có thể sửa: Variables, Expressions, Registers.
    fn values(&mut self, ui: &mut Ui, key: &'static str, r: Rect, heads: &[&str; 3], rows: Vec<Line>, seen: Vec<(String, String)>) {
        let vcol = heads.iter().position(|h| *h == "Value").unwrap();
        let hits = self.table(ui, key, r, heads, &[0.38, 0.27], vcol, rows);
        if let Some(s) = self.ses.as_mut().filter(|s| !s.running) {
            for (k, v) in seen {
                s.now.insert(k, v);
            }
        }
        for h in hits {
            match h {
                Hit::Toggle(k) => {
                    if !self.dv.open.remove(&k) {
                        self.dv.open.insert(k);
                    }
                }
                Hit::Edit(p, n, t) => self.poke(p, n, &t),
                Hit::Double => {}
                Hit::New(e) => {
                    self.cfg.exprs.push(e);
                    self.store();
                }
                Hit::Context(at) => {
                    let f = self.dv.fmt;
                    let i = |id: &str, l: &str, k: Fmt| MenuItem::new(id, l).check(f == k);
                    self.context(at, vec![MenuItem::sub("Number Format", vec![i("fmt-bin", "Binary", Fmt::Binary), i("fmt-nat", "Default", Fmt::Natural), i("fmt-dec", "Decimal", Fmt::Decimal), i("fmt-hex", "Hex", Fmt::Hex)])]);
                }
            }
        }
    }
    pub fn dbg_cmd2(&mut self, id: &str) -> bool {
        match id {
            "fmt-bin" => self.dv.fmt = Fmt::Binary,
            "fmt-nat" => self.dv.fmt = Fmt::Natural,
            "fmt-dec" => self.dv.fmt = Fmt::Decimal,
            "fmt-hex" => self.dv.fmt = Fmt::Hex,
            "ex-add" => {
                self.dlg = Some(Dlg::input("Expression to watch:", "Add Watch Expression", "", |a, s| {
                    a.cfg.exprs.push(s);
                    a.store();
                }))
            }
            "ex-del" => {
                if let Some(i) = self.dv.sel.strip_prefix("ex:").and_then(|s| s.split(':').next()?.parse::<usize>().ok()).filter(|i| *i < self.cfg.exprs.len()) {
                    self.cfg.exprs.remove(i);
                    self.dv.sel.clear();
                    self.store();
                }
            }
            "ex-clear" => {
                self.cfg.exprs.clear();
                self.store();
            }
            "mem-add" => {
                self.dlg = Some(Dlg::input("Enter address or expression:", "Monitor Memory", "", |a, s| match a.address(&s) {
                    Some(x) => {
                        a.dv.mons.push((s, x));
                        a.dv.base[0] = Some(x);
                    }
                    None => a.error("Monitor Memory", format!("Unable to evaluate the expression '{s}'.")),
                }))
            }
            "mem-del" => {
                if let Some(i) = self.dv.mons.iter().position(|m| Some(m.1) == self.dv.base[0]) {
                    self.dv.mons.remove(i);
                    self.dv.base[0] = self.dv.mons.last().map(|m| m.1);
                }
            }
            "dbg-refresh" => {
                if let Some(s) = &self.ses {
                    s.refresh();
                }
            }
            _ => return false,
        }
        true
    }
    /// Địa chỉ từ số, tên hàm, tên biến hay biểu thức.
    fn address(&self, t: &str) -> Option<u32> {
        if let Some(n) = number(t) {
            return Some(n as u32);
        }
        let s = self.ses.as_ref()?;
        if let Some(a) = s.dbg.sym(t.trim().trim_start_matches('&')) {
            return Some(a & !1);
        }
        let mut m = |a: u32, n: usize| s.mem(a, n);
        let it = s.dbg.expr(t, s.cur(), &mut m).ok()?;
        match it.place {
            Place::Val(v) => Some(v as u32),
            _ => {
                let v = s.dbg.show(&it, &s.cur()?.regs, &mut m);
                match number(v.split(' ').next()?) {
                    Some(n) => Some(n as u32),
                    None => if let Place::Mem(a) = it.place { Some(a) } else { None },
                }
            }
        }
    }
    fn poke(&mut self, p: Place, n: u32, t: &str) {
        let v = number(t);
        let Some(s) = self.ses.as_mut().filter(|s| !s.running) else { return };
        let r = match (p, v) {
            (_, None) => Err(anyhow::anyhow!("Invalid number: {t}")),
            (Place::Mem(a), Some(v)) => s.write(a, &v.to_le_bytes()[..n.min(8) as usize]),
            (Place::Reg(r), Some(v)) => s.write_reg(r, v as u32),
            _ => Ok(()),
        };
        if let Err(e) = r {
            self.error("Target request failed", format!("{e:#}"));
        }
    }

    /// Bảng cây nhiều cột. Cột "sửa" nhận bấm đúp để nhập giá trị mới.
    fn table(&mut self, ui: &mut Ui, key: &'static str, r: Rect, heads: &[&str; 3], w: &[f32; 2], vcol: usize, rows: Vec<Line>) -> Vec<Hit> {
        const H: f32 = 17.0;
        let live = self.live();
        let mut hits = vec![];
        let font = skin::ide_font();
        let mut xs = [r.left(), r.left() + (r.width() * w[0]).round(), r.left() + (r.width() * (w[0] + w[1])).round(), r.right()];
        if rows.len() as f32 * H + 4.0 > r.height() - 20.0 {
            xs[3] -= winkit::scroll::BAR;
        }
        let hd = Rect::from_min_size(r.min, vec2(r.width(), 20.0));
        ui.painter().rect_filled(hd, 0.0, Color32::WHITE);
        ui.painter().hline(r.x_range(), hd.bottom() - 0.5, Stroke::new(1.0, hex(0xe0e0e0)));
        for (i, h) in heads.iter().enumerate() {
            skin::text(ui.painter(), pos2(xs[i] + 6.0, hd.center().y), Align2::LEFT_CENTER, h, font.clone(), Color32::BLACK);
            if i > 0 {
                ui.painter().vline(xs[i] - 0.5, hd.y_range(), Stroke::new(1.0, hex(0xe0e0e0)));
            }
        }
        let b = Rect::from_min_max(pos2(r.left(), hd.bottom()), r.max);
        let y0 = self.list_scroll(ui, key, b, rows.len() as f32 * H + 4.0);
        let clip0 = ui.clip_rect();
        ui.set_clip_rect(clip0.intersect(b));
        for (i, l) in rows.into_iter().enumerate() {
            let row = Rect::from_min_size(pos2(b.left(), y0 + i as f32 * H), vec2(b.width(), H));
            if row.bottom() < b.top() || row.top() > b.bottom() {
                continue;
            }
            let sel = self.dv.sel == l.key;
            if l.changed {
                ui.painter().rect_filled(row, 0.0, hex(0xffff80));
            }
            if sel {
                ui.painter().rect_filled(row, 0.0, hex(0xcce8ff));
            }
            let q = ui.interact(row, Id::unique((key, "row", &l.key)), Sense::click());
            let name = clip(ui.painter(), &l.cells[0], &font, xs[1] - row.left() - 45.0 - 19.0 * l.depth as f32);
            let (tog, tq) = ui::tree_row(ui, (key, &l.key), Rect::from_min_max(row.min, pos2(xs[1], row.bottom())), l.depth, l.open, l.icon, &name, false, font.clone());
            for c in 0..3 {
                // dòng "Add new expression" sửa ở cột đầu, các dòng khác sửa ở cột giá trị
                let new = l.key == NEW_EXPR;
                let x0 = if c == 0 { xs[0] + 36.0 } else { xs[c] };
                let cell = Rect::from_min_max(pos2(x0, row.top()), pos2(xs[c + 1], row.bottom()));
                if c == (if new { 0 } else { vcol }) && self.dv.edit.as_ref().is_some_and(|e| e.0 == l.key) {
                    let mut t = self.dv.edit.take().unwrap().1;
                    let id = Id::unique((key, "edit"));
                    let e = ui.put(cell, egui::TextEdit::singleline(&mut t).id(id).font(font.clone()).margin(vec2(5.0, 1.0)));
                    if !e.has_focus() && !e.lost_focus() {
                        e.request_focus();
                    }
                    if e.lost_focus() && new {
                        if !t.trim().is_empty() && !ui.input(|i| i.key_pressed(Key::Escape)) {
                            hits.push(Hit::New(t.trim().into()));
                        }
                    } else if e.lost_focus() {
                        if let (true, Some((p, n))) = (ui.input(|i| i.key_pressed(Key::Enter)), l.to.clone()) {
                            hits.push(Hit::Edit(p, n, t));
                        }
                    } else {
                        self.dv.edit = Some((l.key.clone(), t));
                    }
                    continue;
                }
                if c == 0 {
                    continue;
                }
                let t = clip(ui.painter(), &l.cells[c], &font, cell.width() - 8.0);
                skin::text(ui.painter(), pos2(cell.left() + 6.0, cell.center().y), Align2::LEFT_CENTER, &t, font.clone(), Color32::BLACK);
            }
            if !live {
                continue;
            }
            if tog {
                hits.push(Hit::Toggle(l.key.clone()));
            }
            if q.clicked() || tq.clicked() {
                self.dv.sel = l.key.clone();
                if l.key == NEW_EXPR {
                    self.dv.edit = Some((l.key.clone(), String::new()));
                }
            }
            if q.secondary_clicked() || tq.secondary_clicked() {
                hits.push(Hit::Context(ui.input(|i| i.pointer.interact_pos()).unwrap_or(row.min)));
            }
            if q.double_clicked() && l.to.is_some() {
                self.dv.edit = Some((l.key.clone(), l.cells[vcol].split(' ').next().unwrap_or("").into()));
            } else if q.double_clicked() || tq.double_clicked() {
                hits.push(if l.open.is_some() { Hit::Toggle(l.key.clone()) } else { Hit::Double });
            }
        }
        ui.set_clip_rect(clip0);
        hits
    }

    // ------------------------------------------------------------ Debug
    fn stack_view(&mut self, ui: &mut Ui, r: Rect) {
        let (Some(p), Some(s)) = (&self.proj, &self.ses) else { return };
        let frame = |f: &Frame| match &f.file {
            Some(x) => format!("{}() at {}:{} 0x{:x}", f.func, x.rsplit('/').next().unwrap_or(x), f.line, f.pc),
            None => format!("{}() 0x{:x}", if f.func == "??" { "<symbol is not available>" } else { &f.func }, f.pc),
        };
        let st = if s.running { "Running".to_string() } else { format!("Suspended : {}", match s.why {
            Why::Breakpoint => "Breakpoint",
            Why::Step => "Step",
            Why::Signal => "Signal : SIGINT:Interrupt",
        }) };
        let mut rows: Vec<(usize, Option<bool>, &str, String, Option<usize>)> = vec![(0, Some(!self.dv.root_closed), "coocox.codebugger.configuration/debug", format!("{}.configuration [Cortex-M Application]", p.name()), None)];
        if !self.dv.root_closed {
            rows.push((1, Some(true), "eclipse.debug.ui/full/obj16/debugt_obj", s.elf.file_name().unwrap_or_default().to_string_lossy().to_string(), None));
            rows.push((2, Some(true), if s.running { "eclipse.debug.ui/full/obj16/thread_obj" } else { "eclipse.debug.ui/full/obj16/threads_obj" }, format!("Thread [1] ({st})"), None));
            if !s.running {
                rows.extend(s.frames.iter().enumerate().map(|(i, f)| (3, None, "eclipse.debug.ui/full/obj16/stckframe_obj", format!("{} {}", s.frames.len() - i, frame(f)), Some(i))));
            }
        }
        let cur = s.frame;
        let y = self.list_scroll(ui, "stack", r, rows.len() as f32 * 16.0 + 4.0);
        let mut go = None;
        for (i, (d, o, ic, t, f)) in rows.into_iter().enumerate() {
            let row = Rect::from_min_size(pos2(r.left(), y + 16.0 * i as f32), vec2(r.width(), 16.0));
            let (tog, q) = ui::tree_row(ui, ("stack", i), row, d, o, ic, &t, f == Some(cur), skin::ide_font());
            if tog && i == 0 {
                self.dv.root_closed ^= true;
            }
            if q.clicked() && f.is_some() {
                go = f;
            }
        }
        if let (Some(i), Some(s), true) = (go, &mut self.ses, self.dlg.is_none()) {
            s.frame = i;
            self.dv.follow = true;
            self.show_frame();
        }
    }

    // ------------------------------------------------------------ Breakpoints
    fn breakpoints(&mut self, ui: &mut Ui, r: Rect) {
        let v = self.cfg.bps.clone();
        let y = self.list_scroll(ui, "bps", r, v.len() as f32 * 17.0 + 4.0);
        let live = self.live();
        let mut act = None;
        for (i, b) in v.iter().enumerate() {
            let row = Rect::from_min_size(pos2(r.left(), y + 17.0 * i as f32), vec2(r.width(), 17.0));
            let q = ui.interact(row, Id::unique(("bp", i)), Sense::click());
            if self.dv.bp_sel == i || q.hovered() {
                ui.painter().rect_filled(row, 0.0, if self.dv.bp_sel == i { hex(0xcce8ff) } else { hex(0xe5f3ff) });
            }
            let c = Rect::from_min_size(row.min + vec2(5.0, 2.0), vec2(13.0, 13.0));
            let cq = ui.interact(c, Id::unique(("bpc", i)), Sense::click());
            skin::Skin::Win10.check(ui.painter(), c, b.on, skin::Look { hover: cq.hovered(), ..Default::default() });
            ui::icon(ui, Rect::from_min_size(row.min + vec2(22.0, 0.5), vec2(16.0, 16.0)), if b.on && !self.cfg.skip_bps { "eclipse.debug.ui/full/obj16/brkp_obj" } else { "eclipse.debug.ui/full/obj16/brkpd_obj" }, true);
            skin::text(ui.painter(), pos2(row.left() + 42.0, row.center().y), Align2::LEFT_CENTER, &format!("{} [line: {}]", b.file.file_name().unwrap_or_default().to_string_lossy(), b.line + 1), skin::ide_font(), Color32::BLACK);
            if live && cq.clicked() {
                act = Some((i, true));
            } else if live && q.clicked() {
                self.dv.bp_sel = i;
            }
            if live && q.double_clicked() {
                act = Some((i, false));
            }
        }
        match act {
            Some((i, true)) => {
                self.cfg.bps[i].on ^= true;
                self.push_bps();
            }
            Some((i, false)) => self.open_file(&v[i].file, Some(v[i].line)),
            None => {}
        }
    }

    // ------------------------------------------------------------ Disassembly
    fn disasm(&mut self, ui: &mut Ui, r: Rect) {
        const H: f32 = 15.0;
        let live = self.live();
        let bar = Rect::from_min_size(r.min, vec2(r.width(), 22.0));
        ui.painter().rect_filled(bar, 0.0, hex(0xf0f0f0));
        let e = ui.put(Rect::from_min_size(bar.min + vec2(4.0, 1.0), vec2((r.width() - 8.0).min(180.0), 19.0)), egui::TextEdit::singleline(&mut self.dv.dis).hint_text("Enter location here").font(skin::ide_font()).margin(vec2(4.0, 2.0)).interactive(live));
        let mut to = None;
        if e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            to = self.address(&self.dv.dis.clone());
        }
        let b = Rect::from_min_max(pos2(r.left(), bar.bottom()), r.max);
        let Some(s) = &self.ses else { return };
        let pc = s.cur().filter(|_| !s.running).map(|f| f.pc);
        let find = |a: u32| s.disasm.iter().rposition(|x| matches!(x, Asm::Ins(p, _) if *p <= a));
        if std::mem::take(&mut self.dv.follow) {
            to = to.or(pc);
        }
        let want = to.and_then(find).map(|i| i as f32 * H);
        let total = s.disasm.len() as f32 * H + 4.0;
        if s.disasm.is_empty() {
            skin::text(ui.painter(), b.min + vec2(5.0, 4.0), Align2::LEFT_TOP, "No disassembly available.", skin::ide_font(), Color32::BLACK);
            return;
        }
        if let Some(w) = want {
            let y = self.scroll("disasm");
            if w < *y + H || w > *y + b.height() - 2.0 * H {
                *y = (w - b.height() / 3.0).max(0.0);
            }
        }
        let y0 = self.list_scroll(ui, "disasm", b, total);
        let s = self.ses.as_ref().unwrap();
        let p = ui.painter().with_clip_rect(b.intersect(ui.clip_rect()));
        let f = skin::mono(12.0);
        let first = ((b.top() - y0) / H).max(0.0) as usize;
        for (i, a) in s.disasm.iter().enumerate().skip(first).take((b.height() / H) as usize + 2) {
            let row = Rect::from_min_size(pos2(b.left(), y0 + i as f32 * H), vec2(b.width(), H));
            let x = row.left() + 18.0;
            match a {
                Asm::Func(n) => {
                    skin::text(&p, pos2(x + 72.0, row.center().y), Align2::LEFT_CENTER, &format!("{n}:"), f.clone(), hex(0x000080));
                }
                Asm::Src(l, t) => {
                    skin::text(&p, pos2(x, row.center().y), Align2::LEFT_CENTER, &format!("{l:<8}{t}"), f.clone(), hex(0x7f0055));
                }
                Asm::Ins(a, t) => {
                    if pc == Some(*a) {
                        p.rect_filled(row, 0.0, hex(0xc6dbae));
                        ui::icon(ui, Rect::from_center_size(pos2(row.left() + 9.0, row.center().y), vec2(16.0, 16.0)), "eclipse.debug.ui/full/obj16/inst_ptr_top", true);
                    }
                    skin::text(&p, pos2(x, row.center().y), Align2::LEFT_CENTER, &format!("{a:08x}:   {t}"), f.clone(), Color32::BLACK);
                }
            }
        }
    }

    // ------------------------------------------------------------ Memory
    fn memory(&mut self, ui: &mut Ui, r: Rect, k: usize) {
        const H: f32 = 16.0;
        let live = self.live();
        let mut r = r;
        if k == 0 {
            // danh sách Monitors bên trái
            let l = Rect::from_min_size(r.min, vec2(110.0, r.height()));
            skin::text(ui.painter(), l.min + vec2(5.0, 9.0), Align2::LEFT_CENTER, "Monitors", skin::bold(12.0), Color32::BLACK);
            for (i, (n, a)) in self.dv.mons.clone().iter().enumerate() {
                let row = Rect::from_min_size(l.min + vec2(0.0, 20.0 + 16.0 * i as f32), vec2(l.width(), 16.0));
                if ui::tree_row(ui, ("mon", i), row, 0, None, "eclipse.debug.ui/full/obj16/memory_obj", n, self.dv.base[0] == Some(*a), skin::ide_font()).1.clicked() {
                    self.dv.base[0] = Some(*a);
                }
            }
            ui.painter().vline(l.right() + 1.5, l.y_range(), Stroke::new(1.0, hex(0xc0c0c0)));
            r.min.x = l.right() + 4.0;
        } else {
            let bar = Rect::from_min_size(r.min, vec2(r.width(), 24.0));
            ui.painter().rect_filled(bar, 0.0, hex(0xf0f0f0));
            let e = ui.put(Rect::from_min_size(bar.min + vec2(4.0, 2.0), vec2((bar.width() - 70.0).max(60.0), 19.0)), egui::TextEdit::singleline(&mut self.dv.addr[1]).hint_text("<Enter address or expression>").font(skin::ide_font()).margin(vec2(4.0, 2.0)).interactive(live));
            let go = crate::dialogs::button(ui, "mem-go", Rect::from_min_size(pos2(bar.right() - 60.0, bar.top() + 1.0), vec2(56.0, 21.0)), "Go", live);
            if go || e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                let t = self.dv.addr[1].clone();
                match self.address(&t) {
                    Some(a) => {
                        self.dv.base[1] = Some(a);
                        *self.scroll("mem1") = 0.0;
                    }
                    None => self.error("Memory Browser", format!("Unable to evaluate the expression '{t}'.")),
                }
            }
            r.min.y = bar.bottom();
        }
        let Some(base) = self.dv.base[k] else { return };
        let f = skin::mono(12.0);
        let hd = Rect::from_min_size(r.min, vec2(r.width(), H));
        let cw = ui.painter().layout_no_wrap("0".into(), f.clone(), Color32::BLACK).size().x;
        let xs = |i: usize| r.left() + 6.0 + cw * (10.0 + 9.5 * i as f32);
        ui.painter().rect_filled(hd, 0.0, hex(0xf0f0f0));
        skin::text(ui.painter(), pos2(r.left() + 6.0, hd.center().y), Align2::LEFT_CENTER, "Address", f.clone(), Color32::BLACK);
        for i in 0..4 {
            skin::text(ui.painter(), pos2(xs(i), hd.center().y), Align2::LEFT_CENTER, &format!("{:X} - {:X}", 4 * i, 4 * i + 3), f.clone(), Color32::BLACK);
        }
        let b = Rect::from_min_max(pos2(r.left(), hd.bottom()), r.max);
        let base = base & !15;
        let y0 = self.list_scroll(ui, if k == 0 { "mem0" } else { "mem1" }, b, 256.0 * H);
        let clip0 = ui.clip_rect();
        ui.set_clip_rect(clip0.intersect(b));
        let mut wr = None;
        let first = ((b.top() - y0) / H).max(0.0) as u32;
        for i in first..(first + (b.height() / H) as u32 + 2).min(256) {
            let a = base.wrapping_add(16 * i);
            let y = y0 + i as f32 * H + H / 2.0;
            let d = self.ses.as_ref().and_then(|s| s.mem(a, 16));
            skin::text(ui.painter(), pos2(r.left() + 6.0, y), Align2::LEFT_CENTER, &format!("{a:08X}"), f.clone(), hex(0x000080));
            for c in 0..4 {
                let key = format!("m:{:08x}", a + 4 * c as u32);
                let cell = Rect::from_min_size(pos2(xs(c) - 2.0, y - H / 2.0), vec2(cw * 8.0 + 5.0, H));
                if self.dv.edit.as_ref().is_some_and(|e| e.0 == key) {
                    let mut t = self.dv.edit.take().unwrap().1;
                    let e = ui.put(cell, egui::TextEdit::singleline(&mut t).id(Id::unique(("mem-edit", k))).font(f.clone()).margin(vec2(1.0, 0.0)));
                    if !e.has_focus() && !e.lost_focus() {
                        e.request_focus();
                    }
                    if !e.lost_focus() {
                        self.dv.edit = Some((key, t));
                    } else if ui.input(|i| i.key_pressed(Key::Enter)) {
                        wr = Some((a + 4 * c as u32, t));
                    }
                    continue;
                }
                let t = d.as_ref().map_or("????????".into(), |d| d[4 * c..4 * c + 4].iter().map(|b| format!("{b:02X}")).collect::<String>());
                let old = self.ses.as_ref().and_then(|s| s.old.get(&key).cloned());
                let col = if old.is_some_and(|o| o != t) { Color32::RED } else { Color32::BLACK };
                skin::text(ui.painter(), pos2(xs(c), y), Align2::LEFT_CENTER, &t, f.clone(), col);
                if ui.interact(cell, Id::unique(("mem", k, i, c)), Sense::click()).double_clicked() && live && d.is_some() {
                    self.dv.edit = Some((key.clone(), t.clone()));
                }
                if let (Some(s), true) = (&mut self.ses, d.is_some()) {
                    s.now.insert(key, t);
                }
            }
            if let Some(d) = d {
                let t: String = d.iter().map(|&c| if (32..127).contains(&c) { c as char } else { '.' }).collect();
                skin::text(ui.painter(), pos2(xs(4), y), Align2::LEFT_CENTER, &t, f.clone(), Color32::BLACK);
            }
        }
        ui.set_clip_rect(clip0);
        if let Some((a, t)) = wr {
            let h: Vec<u8> = (0..t.len() / 2).filter_map(|i| u8::from_str_radix(t.get(2 * i..2 * i + 2)?, 16).ok()).collect();
            if h.len() == 4 {
                let v = u32::from_le_bytes(h.try_into().unwrap());
                self.poke(Place::Mem(a), 4, &v.to_string());
            }
        }
    }

    // ------------------------------------------------------------ Peripherals
    fn peripherals(&mut self, ui: &mut Ui, r: Rect) {
        if self.dv.per.is_empty() {
            skin::text(ui.painter(), r.min + vec2(5.0, 4.0), Align2::LEFT_TOP, "The peripheral view for selected chip is not available now.", skin::ide_font(), Color32::BLACK);
            return;
        }
        let s = self.ses.as_ref().unwrap();
        let mut out = vec![];
        let mut seen = vec![];
        for p in &self.dv.per {
            let k = format!("per:{}", p.name);
            let on = self.dv.open.contains(&k);
            out.push(Line { depth: 0, key: k, open: Some(on), icon: "", cells: vec![p.name.clone(), format!("0x{:08X}", p.base), p.desc.clone()], changed: false, to: None });
            for g in p.regs.iter().filter(|_| on) {
                let n = (g.size / 8).clamp(1, 4);
                let v = if s.running || g.access == "write-only" { None } else { s.mem(g.addr, n as usize).map(|b| b.iter().rev().fold(0u32, |a, &x| a << 8 | x as u32)) };
                let k = format!("per:{}.{}", p.name, g.name);
                let t = v.map_or(String::new(), |v| format!("0x{v:0w$X}", w = 2 * n as usize));
                let ch = s.old.get(&k).is_some_and(|o| *o != t);
                if v.is_some() {
                    seen.push((k.clone(), t.clone()));
                }
                let on = self.dv.open.contains(&k);
                out.push(Line { depth: 1, key: k.clone(), open: (!g.fields.is_empty()).then_some(on), icon: "", cells: vec![g.name.clone(), t, g.desc.clone()], changed: ch, to: (g.access != "read-only" && !s.running).then_some((Place::Mem(g.addr), n)) });
                for f in g.fields.iter().filter(|_| on) {
                    let m = if f.width >= 32 { u32::MAX } else { (1 << f.width) - 1 };
                    let bits = if f.width == 1 { format!("[{}]", f.lsb) } else { format!("[{}:{}]", f.lsb + f.width - 1, f.lsb) };
                    let t = v.map_or(String::new(), |v| format!("0x{:X}", v >> f.lsb & m));
                    // sửa một trường: mã hóa vị trí bit vào chỗ ghi qua khóa "f:"
                    out.push(Line { depth: 2, key: format!("{k}#{}:{}", f.lsb, f.width), open: None, icon: "", cells: vec![format!("{} {bits}", f.name), t, f.desc.clone()], changed: false, to: v.filter(|_| g.access != "read-only").map(|v| (Place::Val((g.addr as u64) << 32 | v as u64), f.lsb << 8 | f.width)) });
                }
            }
        }
        let hits = self.table(ui, "per", r, &["Name", "Value", "Description"], &[0.36, 0.26], 1, out);
        if let Some(s) = self.ses.as_mut().filter(|s| !s.running) {
            s.now.extend(seen);
        }
        for h in hits {
            match h {
                Hit::Toggle(k) => {
                    if !self.dv.open.remove(&k) {
                        self.dv.open.insert(k);
                    }
                }
                Hit::Edit(Place::Val(x), b, t) => {
                    let (addr, old, lsb, w) = ((x >> 32) as u32, x as u32, b >> 8, b & 0xff);
                    let m = if w >= 32 { u32::MAX } else { (1 << w) - 1 };
                    if let Some(n) = number(&t) {
                        self.poke(Place::Mem(addr), 4, &(old & !(m << lsb) | (n as u32 & m) << lsb).to_string());
                    }
                }
                Hit::New(_) => {}
                Hit::Edit(p, n, t) => self.poke(p, n, &t),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers() {
        assert_eq!([number("0x1F"), number("-3"), number("'a'"), number("0b101"), number("x")], [Some(31), Some(-3), Some(97), Some(5), None]);
        assert_eq!(form("-1", Fmt::Hex, 1), "0xff");
        assert_eq!(form("65 'A'", Fmt::Hex, 1), "0x41");
        assert_eq!(form("{...}", Fmt::Hex, 4), "{...}");
    }
}
