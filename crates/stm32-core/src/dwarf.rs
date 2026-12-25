//! Thông tin debug trong file .elf: dòng lệnh, hàm, biến, kiểu, và dựng lại chồng hàm gọi.
use anyhow::{Context, Result};
use gimli::{constants as dw, AttributeValue as Av, EndianArcSlice, LittleEndian, Reader, UnwindSection};
use object::{Object, ObjectSection, ObjectSymbol};
use std::{collections::HashMap, path::Path, sync::Arc};

type R = EndianArcSlice<LittleEndian>;
/// Hàm đọc bộ nhớ chip.
pub type Mem<'a> = &'a mut dyn FnMut(u32, usize) -> Option<Vec<u8>>;

#[derive(Clone, Debug)]
pub struct Row {
    pub addr: u32,
    pub end: u32,
    pub file: usize,
    pub line: u32,
    pub stmt: bool,
}
#[derive(Clone, Debug)]
pub enum Loc {
    Expr(Vec<u8>),
    List(Vec<(u32, u32, Vec<u8>)>),
    Const(i64),
    None,
}
#[derive(Clone, Debug)]
pub struct Var {
    pub name: String,
    pub ty: usize,
    pub loc: Loc,
    pub param: bool,
    /// Phạm vi khối lệnh chứa biến, None = cả hàm hoặc toàn cục.
    pub scope: Option<(u32, u32)>,
}
#[derive(Clone, Debug)]
pub struct Func {
    pub name: String,
    pub lo: u32,
    pub hi: u32,
    pub file: usize,
    pub line: u32,
    pub vars: Vec<Var>,
    base: Loc,
}
#[derive(Clone, Debug)]
pub struct Member {
    pub name: String,
    pub off: u32,
    pub ty: usize,
    /// (bit bắt đầu, số bit)
    pub bits: Option<(u32, u32)>,
}
#[derive(Clone, Debug)]
pub enum Type {
    Void,
    Base { name: String, size: u32, enc: u8 },
    Ptr(usize),
    Struct { name: String, size: u32, members: Vec<Member>, union: bool },
    Array { elem: usize, count: u32 },
    Enum { name: String, size: u32, vals: Vec<(String, i64)> },
    Alias { name: String, to: usize },
    Qual { word: &'static str, to: usize },
    Func,
}
#[derive(Clone, Debug)]
pub struct Frame {
    pub pc: u32,
    /// Tên hàm, "??" nếu không biết.
    pub func: String,
    pub file: Option<String>,
    pub line: u32,
    pub regs: [u32; 16],
    pub cfa: u32,
}
/// Nơi chứa giá trị.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Mem(u32),
    Reg(u8),
    Val(u64),
}
/// Một giá trị đã biết kiểu và chỗ ở.
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub ty: usize,
    pub place: Place,
    pub bits: Option<(u32, u32)>,
}

pub struct Dbg {
    pub files: Vec<String>,
    pub rows: Vec<Row>,
    pub funcs: Vec<Func>,
    pub globals: Vec<Var>,
    pub types: Vec<Type>,
    /// Ký hiệu trong bảng symbol, xếp theo địa chỉ: (địa chỉ, kích thước, tên, là hàm).
    pub syms: Vec<(u32, u32, String, bool)>,
    frame: gimli::DebugFrame<R>,
    enc: gimli::Encoding,
}

fn bytes(r: &R) -> Vec<u8> {
    r.to_slice().map(|c| c.to_vec()).unwrap_or_default()
}
fn uint(v: Av<R>) -> Option<u64> {
    v.udata_value().or_else(|| v.sdata_value().map(|x| x as u64))
}

struct Loader<'a> {
    d: &'a gimli::Dwarf<R>,
    out: Dbg,
    ids: HashMap<(usize, usize), usize>,
    file_ids: HashMap<String, usize>,
}

impl Loader<'_> {
    fn file_id(&mut self, p: String) -> usize {
        let n = self.file_ids.len();
        let files = &mut self.out.files;
        *self.file_ids.entry(p).or_insert_with_key(|k| {
            files.push(k.clone());
            n
        })
    }
    fn s(&self, u: &gimli::Unit<R>, v: Option<Av<R>>) -> String {
        v.and_then(|v| self.d.attr_string(u, v).ok()).map(|r| String::from_utf8_lossy(&bytes(&r)).into_owned()).unwrap_or_default()
    }
    fn loc(&self, u: &gimli::Unit<R>, v: Option<Av<R>>) -> Loc {
        match v {
            Some(Av::Exprloc(e)) => Loc::Expr(bytes(&e.0)),
            Some(Av::Block(b)) => Loc::Expr(bytes(&b)),
            Some(v) => {
                let mut l = vec![];
                if let Ok(Some(mut it)) = self.d.attr_locations(u, v) {
                    while let Ok(Some(e)) = it.next() {
                        l.push((e.range.begin as u32, e.range.end as u32, bytes(&e.data.0)));
                    }
                }
                Loc::List(l)
            }
            None => Loc::None,
        }
    }
    fn range(&self, u: &gimli::Unit<R>, e: &gimli::DebuggingInformationEntry<R>) -> Option<(u32, u32)> {
        let mut it = self.d.die_ranges(u, e).ok()?;
        let mut r: Option<(u32, u32)> = None;
        while let Ok(Some(x)) = it.next() {
            let (a, b) = (x.begin as u32, x.end as u32);
            if b > a {
                r = Some(r.map_or((a, b), |r| (r.0.min(a), r.1.max(b))));
            }
        }
        r
    }

    fn type_ref(&mut self, k: usize, u: &gimli::Unit<R>, v: Option<Av<R>>) -> usize {
        match v {
            Some(Av::UnitRef(o)) => self.ty(k, u, o),
            _ => 0,
        }
    }
    fn ty(&mut self, k: usize, u: &gimli::Unit<R>, off: gimli::UnitOffset) -> usize {
        if let Some(&i) = self.ids.get(&(k, off.0)) {
            return i;
        }
        let i = self.out.types.len();
        self.out.types.push(Type::Void);
        self.ids.insert((k, off.0), i);
        let Ok(e) = u.entry(off) else { return i };
        let name = self.s(u, e.attr_value(dw::DW_AT_name));
        let size = e.attr_value(dw::DW_AT_byte_size).and_then(uint).unwrap_or(4) as u32;
        let inner = e.attr_value(dw::DW_AT_type);
        // các mục con trực tiếp
        let mut kids = vec![];
        if e.has_children() {
            if let Ok(mut c) = u.entries_at_offset(off) {
                let _ = c.next_dfs();
                let d0 = c.depth();
                while let Ok(Some(x)) = c.next_dfs() {
                    if x.depth() <= d0 {
                        break;
                    }
                    if x.depth() == d0 + 1 {
                        kids.push(x.clone());
                    }
                }
            }
        }
        let t = match e.tag() {
            dw::DW_TAG_base_type => {
                let enc = match e.attr_value(dw::DW_AT_encoding) {
                    Some(Av::Encoding(x)) => x.0,
                    _ => 5,
                };
                Type::Base { name, size, enc }
            }
            dw::DW_TAG_pointer_type => Type::Ptr(self.type_ref(k, u, inner)),
            dw::DW_TAG_typedef => Type::Alias { name, to: self.type_ref(k, u, inner) },
            dw::DW_TAG_const_type => Type::Qual { word: "const", to: self.type_ref(k, u, inner) },
            dw::DW_TAG_volatile_type => Type::Qual { word: "volatile", to: self.type_ref(k, u, inner) },
            dw::DW_TAG_restrict_type => Type::Qual { word: "restrict", to: self.type_ref(k, u, inner) },
            dw::DW_TAG_subroutine_type => Type::Func,
            dw::DW_TAG_array_type => {
                let mut dims: Vec<u32> = kids
                    .iter()
                    .filter(|c| c.tag() == dw::DW_TAG_subrange_type)
                    .map(|c| match (c.attr_value(dw::DW_AT_count).and_then(uint), c.attr_value(dw::DW_AT_upper_bound).and_then(uint)) {
                        (Some(n), _) => n as u32,
                        (_, Some(n)) => (n as u32).wrapping_add(1),
                        _ => 0,
                    })
                    .collect();
                let mut elem = self.type_ref(k, u, inner);
                while dims.len() > 1 {
                    let count = dims.pop().unwrap();
                    self.out.types.push(Type::Array { elem, count });
                    elem = self.out.types.len() - 1;
                }
                Type::Array { elem, count: dims.first().copied().unwrap_or(0) }
            }
            dw::DW_TAG_enumeration_type => {
                let vals = kids
                    .iter()
                    .filter(|c| c.tag() == dw::DW_TAG_enumerator)
                    .map(|c| {
                        let v = c.attr_value(dw::DW_AT_const_value);
                        (self.s(u, c.attr_value(dw::DW_AT_name)), v.and_then(|v| v.sdata_value().or_else(|| v.udata_value().map(|x| x as i64))).unwrap_or(0))
                    })
                    .collect();
                Type::Enum { name, size, vals }
            }
            tag @ (dw::DW_TAG_structure_type | dw::DW_TAG_union_type) => {
                let mut members = vec![];
                for c in kids.iter().filter(|c| c.tag() == dw::DW_TAG_member) {
                    let g = |a| c.attr_value(a).and_then(uint).map(|x| x as u32);
                    let ty = self.type_ref(k, u, c.attr_value(dw::DW_AT_type));
                    let mut off = match c.attr_value(dw::DW_AT_data_member_location) {
                        Some(Av::Exprloc(x)) => {
                            // DWARF 2: DW_OP_plus_uconst n
                            let mut r = x.0.clone();
                            let _ = r.read_u8();
                            r.read_uleb128().unwrap_or(0) as u32
                        }
                        v => v.and_then(uint).unwrap_or(0) as u32,
                    };
                    let bits = g(dw::DW_AT_bit_size).map(|n| {
                        let sz = self.size(ty).max(1);
                        match (g(dw::DW_AT_data_bit_offset), g(dw::DW_AT_bit_offset)) {
                            (Some(b), _) => {
                                let unit = b / (8 * sz) * sz;
                                off = unit;
                                (b - unit * 8, n)
                            }
                            // DWARF 2/3 đếm từ bit cao
                            (_, Some(b)) => ((8 * sz).wrapping_sub(b + n), n),
                            _ => (0, n),
                        }
                    });
                    members.push(Member { name: self.s(u, c.attr_value(dw::DW_AT_name)), off, ty, bits });
                }
                Type::Struct { name, size, members, union: tag == dw::DW_TAG_union_type }
            }
            _ => Type::Void,
        };
        self.out.types[i] = t;
        i
    }
    fn size(&self, t: usize) -> u32 {
        self.out.size(t)
    }

    fn unit(&mut self, k: usize, u: &gimli::Unit<R>) -> Result<()> {
        let comp = u.comp_dir.as_ref().map(|r| String::from_utf8_lossy(&bytes(r)).into_owned()).unwrap_or_default();
        let mut local: HashMap<u64, usize> = HashMap::new();
        if let Some(p) = u.line_program.clone() {
            let mut rows = p.rows();
            let mut prev: Option<Row> = None;
            while let Some((h, r)) = rows.next_row()? {
                let addr = r.address() as u32;
                if let Some(mut p) = prev.take() {
                    p.end = addr;
                    if p.end > p.addr && p.addr >= 0x0800_0000 {
                        self.out.rows.push(p);
                    }
                }
                if r.end_sequence() {
                    continue;
                }
                let fi = r.file_index();
                let file = match local.get(&fi) {
                    Some(f) => *f,
                    None => {
                        let mut path = String::new();
                        if let Some(f) = h.file(fi) {
                            let name = self.s(u, Some(f.path_name()));
                            let dir = f.directory(h).map(|d| self.s(u, Some(d))).unwrap_or_default();
                            path = join(&join(&comp, &dir), &name);
                        }
                        let f = self.file_id(path);
                        local.insert(fi, f);
                        f
                    }
                };
                prev = Some(Row { addr, end: addr, file, line: r.line().map_or(0, |l| l.get() as u32), stmt: r.is_stmt() });
            }
        }
        // hàm và biến
        let mut c = u.entries();
        let mut fun: Option<(isize, usize)> = None;
        let mut blocks: Vec<(isize, (u32, u32))> = vec![];
        while let Some(e) = c.next_dfs()? {
            let e = e.clone();
            let depth = e.depth();
            if fun.is_some_and(|f| depth <= f.0) {
                fun = None;
            }
            while blocks.last().is_some_and(|b| depth <= b.0) {
                blocks.pop();
            }
            match e.tag() {
                dw::DW_TAG_subprogram => {
                    let Some((lo, hi)) = self.range(u, &e).filter(|r| r.0 >= 0x0800_0000) else { continue };
                    let fi = e.attr_value(dw::DW_AT_decl_file).and_then(|v| match v {
                        Av::FileIndex(i) => Some(i),
                        v => v.udata_value(),
                    });
                    let mut name = self.s(u, e.attr_value(dw::DW_AT_name));
                    if name.is_empty() {
                        if let Some(Av::UnitRef(o)) = e.attr_value(dw::DW_AT_abstract_origin) {
                            if let Ok(x) = u.entry(o) {
                                name = self.s(u, x.attr_value(dw::DW_AT_name));
                            }
                        }
                    }
                    self.out.funcs.push(Func {
                        name,
                        lo,
                        hi,
                        file: fi.and_then(|i| local.get(&i).copied()).unwrap_or(0),
                        line: e.attr_value(dw::DW_AT_decl_line).and_then(uint).unwrap_or(0) as u32,
                        vars: vec![],
                        base: self.loc(u, e.attr_value(dw::DW_AT_frame_base)),
                    });
                    fun = Some((depth, self.out.funcs.len() - 1));
                }
                dw::DW_TAG_lexical_block => {
                    if let Some(r) = self.range(u, &e) {
                        blocks.push((depth, r));
                    }
                }
                t @ (dw::DW_TAG_variable | dw::DW_TAG_formal_parameter) => {
                    // định nghĩa ngoài hàm có thể trỏ về khai báo extern
                    let decl = match e.attr_value(dw::DW_AT_specification).or(e.attr_value(dw::DW_AT_abstract_origin)) {
                        Some(Av::UnitRef(o)) => u.entry(o).ok(),
                        _ => None,
                    };
                    let g = |a| e.attr_value(a).or_else(|| decl.as_ref().and_then(|d| d.attr_value(a)));
                    let name = self.s(u, g(dw::DW_AT_name));
                    let mut loc = self.loc(u, e.attr_value(dw::DW_AT_location));
                    if let (Loc::None, Some(v)) = (&loc, e.attr_value(dw::DW_AT_const_value)) {
                        loc = Loc::Const(v.sdata_value().or(v.udata_value().map(|x| x as i64)).unwrap_or(0));
                    }
                    if name.is_empty() || (fun.is_none() && matches!(loc, Loc::None)) {
                        continue;
                    }
                    let v = Var { name, ty: self.type_ref(k, u, g(dw::DW_AT_type)), loc, param: t == dw::DW_TAG_formal_parameter, scope: blocks.last().map(|b| b.1) };
                    match fun {
                        Some((_, f)) => self.out.funcs[f].vars.push(v),
                        None => self.out.globals.push(v),
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn join(a: &str, b: &str) -> String {
    let win = b.as_bytes().get(1) == Some(&b':');
    let s = if a.is_empty() || b.starts_with('/') || win { b.to_string() } else if b.is_empty() { a.to_string() } else { format!("{a}/{b}") };
    let mut out: Vec<&str> = vec![];
    for p in s.split('/') {
        match p {
            "." => {}
            ".." if out.last().is_some_and(|l| !l.is_empty() && *l != "..") => {
                out.pop();
            }
            _ => out.push(p),
        }
    }
    out.join("/")
}

impl Dbg {
    pub fn load(path: &Path) -> Result<Dbg> {
        Self::parse(&std::fs::read(path).with_context(|| format!("không mở được {}", path.display()))?)
    }
    pub fn parse(data: &[u8]) -> Result<Dbg> {
        let obj = object::File::parse(data)?;
        let sec = |name: &str| -> R {
            let d = obj.section_by_name(name).and_then(|s| s.uncompressed_data().ok()).unwrap_or_default();
            EndianArcSlice::new(Arc::from(&d[..]), LittleEndian)
        };
        let d = gimli::Dwarf::load(|id| Ok::<_, gimli::Error>(sec(id.name())))?;
        let mut frame = gimli::DebugFrame::from(sec(".debug_frame"));
        frame.set_address_size(4);
        let mut syms: Vec<_> = obj
            .symbols()
            .filter(|s| matches!(s.kind(), object::SymbolKind::Text | object::SymbolKind::Data) && s.address() > 0)
            .filter_map(|s| {
                let n = s.name().ok()?;
                (!n.is_empty() && !n.starts_with('$')).then(|| {
                    let f = s.kind() == object::SymbolKind::Text;
                    ((s.address() as u32) & if f { !1 } else { !0 }, s.size() as u32, n.to_string(), f)
                })
            })
            .collect();
        syms.sort_by_key(|s| s.0);
        let enc = gimli::Encoding { address_size: 4, format: gimli::Format::Dwarf32, version: 4 };
        let out = Dbg { files: vec![], rows: vec![], funcs: vec![], globals: vec![], types: vec![Type::Void], syms, frame, enc };
        let mut l = Loader { d: &d, out, ids: HashMap::new(), file_ids: HashMap::new() };
        let mut it = d.units();
        let mut k = 0;
        while let Some(h) = it.next()? {
            let u = d.unit(h)?;
            l.unit(k, &u)?;
            k += 1;
        }
        let mut o = l.out;
        o.rows.sort_by_key(|r| r.addr);
        o.funcs.sort_by_key(|f| f.lo);
        o.globals.sort_by(|a, b| a.name.cmp(&b.name));
        // &x cần kiểu "con trỏ tới x" dù chương trình không khai báo kiểu đó
        for i in 0..o.types.len() {
            if !o.types.iter().any(|t| matches!(t, Type::Ptr(p) if *p == i)) {
                o.types.push(Type::Ptr(i));
            }
        }
        Ok(o)
    }

    pub fn func_at(&self, pc: u32) -> Option<&Func> {
        self.funcs.iter().find(|f| (f.lo..f.hi).contains(&pc))
    }
    pub fn line_at(&self, pc: u32) -> Option<(&str, u32)> {
        let i = self.rows.partition_point(|r| r.addr <= pc);
        self.rows[..i].iter().rev().take(4).find(|r| pc < r.end).map(|r| (self.files[r.file].as_str(), r.line))
    }
    /// Địa chỉ đặt breakpoint cho một dòng: đúng dòng đó, hoặc dòng có mã gần nhất phía sau.
    pub fn addr_of(&self, file: &str, line: u32) -> Option<(u32, u32)> {
        let same = |f: &str| f == file || (!file.contains('/') && f.rsplit('/').next() == Some(file));
        let best = self.rows.iter().filter(|r| r.stmt && r.line >= line && same(&self.files[r.file])).map(|r| r.line).min()?;
        self.rows.iter().filter(|r| r.stmt && r.line == best && same(&self.files[r.file])).map(|r| (r.addr, best)).min()
    }
    /// Địa chỉ sau đoạn chuẩn bị (prologue) của hàm, chỗ gdb đặt breakpoint theo tên hàm.
    pub fn func_break(&self, name: &str) -> Option<u32> {
        let f = self.funcs.iter().find(|f| f.name == name)?;
        let mut it = self.rows.iter().filter(|r| r.stmt && (f.lo..f.hi).contains(&r.addr));
        let first = it.next()?;
        Some(it.find(|r| r.addr > first.addr).map_or(first.addr, |r| r.addr))
    }
    pub fn sym(&self, name: &str) -> Option<u32> {
        self.syms.iter().find(|s| s.2 == name).map(|s| s.0)
    }
    /// "tên" hoặc "tên+4" cho một địa chỉ mã.
    pub fn sym_at(&self, addr: u32) -> Option<(&str, u32)> {
        let i = self.syms.partition_point(|s| s.0 <= addr);
        self.syms[..i].iter().rev().take(8).find(|s| s.3 && (addr < s.0 + s.1.max(1))).map(|s| (s.2.as_str(), addr - s.0))
    }

    // ---- kiểu
    pub fn size(&self, t: usize) -> u32 {
        match &self.types[t] {
            Type::Void | Type::Func => 1,
            Type::Base { size, .. } | Type::Struct { size, .. } | Type::Enum { size, .. } => *size,
            Type::Ptr(_) => 4,
            Type::Array { elem, count } => self.size(*elem).saturating_mul(*count),
            Type::Alias { to, .. } | Type::Qual { to, .. } => self.size(*to),
        }
    }
    /// Bỏ typedef/const/volatile.
    pub fn strip(&self, mut t: usize) -> usize {
        while let Type::Alias { to, .. } | Type::Qual { to, .. } = &self.types[t] {
            t = *to;
        }
        t
    }
    pub fn type_name(&self, t: usize) -> String {
        match &self.types[t] {
            Type::Void => "void".into(),
            Type::Func => "void (void)".into(),
            Type::Base { name, .. } | Type::Alias { name, .. } => name.clone(),
            Type::Ptr(p) if matches!(self.types[self.strip(*p)], Type::Func) => "void (*)(void)".into(),
            Type::Ptr(p) => {
                let n = self.type_name(*p);
                if n.ends_with('*') { n + "*" } else { n + " *" }
            }
            Type::Struct { name, union, .. } => {
                let k = if *union { "union" } else { "struct" };
                if name.is_empty() { format!("{k} {{...}}") } else { format!("{k} {name}") }
            }
            Type::Enum { name, .. } => if name.is_empty() { "enum {...}".into() } else { format!("enum {name}") },
            Type::Array { elem, count } => {
                let (mut e, mut dims) = (*elem, format!("[{count}]"));
                while let Type::Array { elem, count } = &self.types[e] {
                    dims += &format!("[{count}]");
                    e = *elem;
                }
                format!("{} {dims}", self.type_name(e))
            }
            Type::Qual { word, to } if matches!(self.types[*to], Type::Ptr(_)) => format!("{} {word}", self.type_name(*to)),
            Type::Qual { word, to } => format!("{word} {}", self.type_name(*to)),
        }
    }

    // ---- giá trị
    fn eval(&self, code: &[u8], regs: &[u32; 16], cfa: u32, base: Option<u32>, mem: &mut dyn FnMut(u32, usize) -> Option<Vec<u8>>) -> Option<Place> {
        use gimli::{EvaluationResult as Er, Location, Value};
        let e = gimli::Expression(EndianArcSlice::new(Arc::from(code), LittleEndian));
        let mut ev = e.evaluation(self.enc);
        let mut r = ev.evaluate().ok()?;
        loop {
            r = match r {
                Er::Complete => break,
                Er::RequiresMemory { address, size, .. } => {
                    let b = mem(address as u32, size as usize)?;
                    ev.resume_with_memory(Value::Generic(b.iter().rev().fold(0, |a, &x| a << 8 | x as u64)))
                }
                Er::RequiresRegister { register, .. } => ev.resume_with_register(Value::Generic(*regs.get(register.0 as usize)? as u64)),
                Er::RequiresFrameBase => ev.resume_with_frame_base(base? as u64),
                Er::RequiresCallFrameCfa => ev.resume_with_call_frame_cfa(cfa as u64),
                Er::RequiresRelocatedAddress(a) => ev.resume_with_relocated_address(a),
                _ => return None,
            }
            .ok()?;
        }
        Some(match &ev.as_result().first()?.location {
            Location::Address { address } => Place::Mem(*address as u32),
            Location::Register { register } => Place::Reg(register.0 as u8),
            Location::Value { value } => Place::Val(value.to_u64(u64::MAX).ok()?),
            _ => return None,
        })
    }
    fn locate(&self, l: &Loc, f: &Frame, base: Option<u32>, mem: Mem) -> Option<Place> {
        match l {
            Loc::Expr(e) => self.eval(e, &f.regs, f.cfa, base, mem),
            Loc::List(v) => v.iter().find(|x| (x.0..x.1).contains(&f.pc)).and_then(|x| self.eval(&x.2, &f.regs, f.cfa, base, mem)),
            Loc::Const(c) => Some(Place::Val(*c as u64)),
            Loc::None => None,
        }
    }
    pub fn place(&self, v: &Var, f: &Frame, mem: Mem) -> Option<Item> {
        let base = self.func_at(f.pc).and_then(|x| match self.locate(&x.base, f, None, mem)? {
            Place::Mem(a) => Some(a),
            Place::Reg(r) => f.regs.get(r as usize).copied(),
            Place::Val(v) => Some(v as u32),
        });
        Some(Item { name: v.name.clone(), ty: v.ty, place: self.locate(&v.loc, f, base, mem)?, bits: None })
    }
    /// Biến cục bộ và tham số đang nhìn thấy ở khung này (None = đã bị tối ưu mất).
    pub fn locals(&self, f: &Frame, mem: Mem) -> Vec<(String, usize, Option<Item>)> {
        let Some(x) = self.func_at(f.pc) else { return vec![] };
        let mut v: Vec<(String, usize, Option<Item>)> = vec![];
        for a in x.vars.iter().filter(|a| a.scope.is_none_or(|s| (s.0..s.1).contains(&f.pc))) {
            let it = self.place(a, f, mem);
            v.retain(|o| o.0 != a.name); // khối trong che khối ngoài
            v.push((a.name.clone(), a.ty, it));
        }
        v
    }

    pub fn raw(&self, it: &Item, regs: &[u32; 16], mem: Mem) -> Option<Vec<u8>> {
        let n = (self.size(it.ty) as usize).min(4096);
        let mut b = match it.place {
            Place::Mem(a) => mem(a, n)?,
            Place::Reg(r) => {
                let mut b = regs.get(r as usize)?.to_le_bytes().to_vec();
                if n > 4 {
                    b.extend(regs.get(r as usize + 1)?.to_le_bytes());
                }
                b
            }
            Place::Val(v) => v.to_le_bytes().to_vec(),
        };
        b.truncate(n);
        if let Some((o, w)) = it.bits {
            let v = b.iter().rev().fold(0u64, |a, &x| a << 8 | x as u64) >> o & ((1u64 << w) - 1);
            b = v.to_le_bytes()[..n.min(8)].to_vec();
        }
        Some(b)
    }

    /// Giá trị dạng chữ, theo cách gdb in.
    pub fn show(&self, it: &Item, regs: &[u32; 16], mem: Mem) -> String {
        let Some(b) = self.raw(it, regs, mem) else { return "<optimized out>".into() };
        let u = b.iter().take(8).rev().fold(0u64, |a, &x| a << 8 | x as u64);
        let bits = 8 * b.len().clamp(1, 8) as u32;
        let i = ((u << (64 - bits)) as i64) >> (64 - bits);
        match &self.types[self.strip(it.ty)] {
            Type::Base { enc, size, .. } => match (*enc, *size) {
                (4, 4) => fnum(f32::from_bits(u as u32) as f64, 9),
                (4, _) => fnum(f64::from_bits(u), 17),
                (2, _) => if u != 0 { "true".into() } else { "false".into() },
                (6, _) => format!("{i} {}", chr(u as u8)),
                (8, _) => format!("{u} {}", chr(u as u8)),
                (5, _) => i.to_string(),
                _ => u.to_string(),
            },
            Type::Enum { vals, .. } => vals.iter().find(|v| v.1 == i || v.1 as u64 == u).map_or(i.to_string(), |v| v.0.clone()),
            Type::Ptr(p) => {
                let a = u as u32;
                let mut s = format!("0x{a:x}");
                if matches!(self.types[self.strip(*p)], Type::Func | Type::Void) || a & 1 == 1 {
                    if let Some((n, 0)) = self.sym_at(a & !1) {
                        s += &format!(" <{n}>");
                    }
                }
                if a != 0 && matches!(&self.types[self.strip(*p)], Type::Base { enc: 6 | 8, .. }) {
                    if let Some(t) = mem(a, 64) {
                        let e = t.iter().position(|&c| c == 0).unwrap_or(t.len());
                        s += &format!(" {}", quote(&t[..e]));
                    }
                }
                s
            }
            Type::Array { elem, .. } if matches!(&self.types[self.strip(*elem)], Type::Base { enc: 6 | 8, .. }) => {
                let e = b.iter().rposition(|&c| c != 0).map_or(0, |i| i + 1);
                quote(&b[..e])
            }
            Type::Struct { .. } | Type::Array { .. } | Type::Func => "{...}".into(),
            _ => "void".into(),
        }
    }

    pub fn has_kids(&self, t: usize) -> bool {
        match &self.types[self.strip(t)] {
            Type::Struct { members, .. } => !members.is_empty(),
            Type::Array { count, .. } => *count > 0,
            Type::Ptr(p) => !matches!(self.types[self.strip(*p)], Type::Func | Type::Void),
            _ => false,
        }
    }
    pub fn kids(&self, it: &Item, regs: &[u32; 16], mem: Mem) -> Vec<Item> {
        match &self.types[self.strip(it.ty)] {
            Type::Struct { members, .. } => members.iter().filter_map(|m| self.member(it, m)).collect(),
            Type::Array { elem, count } => (0..(*count).min(256)).filter_map(|i| self.index(it, *elem, i)).collect(),
            Type::Ptr(_) => self.deref(it, regs, mem).map_or(vec![], |t| {
                if matches!(self.types[self.strip(t.ty)], Type::Struct { .. }) { self.kids(&t, regs, mem) } else { vec![t] }
            }),
            _ => vec![],
        }
    }
    fn member(&self, it: &Item, m: &Member) -> Option<Item> {
        let place = match it.place {
            Place::Mem(a) => Place::Mem(a.wrapping_add(m.off)),
            Place::Val(v) => Place::Val(v >> (8 * m.off.min(7))),
            Place::Reg(r) if m.off % 4 == 0 => Place::Reg(r + (m.off / 4) as u8),
            _ => return None,
        };
        Some(Item { name: m.name.clone(), ty: m.ty, place, bits: m.bits })
    }
    fn index(&self, it: &Item, elem: usize, i: u32) -> Option<Item> {
        let Place::Mem(a) = it.place else { return None };
        Some(Item { name: format!("[{i}]"), ty: elem, place: Place::Mem(a.wrapping_add(i.wrapping_mul(self.size(elem)))), bits: None })
    }
    fn deref(&self, it: &Item, regs: &[u32; 16], mem: Mem) -> Option<Item> {
        let Type::Ptr(p) = self.types[self.strip(it.ty)] else { return None };
        let b = self.raw(it, regs, mem)?;
        let a = u32::from_le_bytes(b.get(..4)?.try_into().ok()?);
        Some(Item { name: format!("*{}", it.name), ty: p, place: Place::Mem(a), bits: None })
    }

    /// Tính biểu thức C: phép toán hai ngôi, ngoặc, dấu -, !, ~ và mọi thứ `atom` hiểu. Không có gán, ép kiểu, gọi hàm.
    pub fn expr(&self, s: &str, f: Option<&Frame>, mem: Mem) -> Result<Item, String> {
        let s = s.trim();
        let bad = || "A syntax error in expression.".to_string();
        if let Some((a, op, b)) = split_op(s) {
            let (x, y) = (self.expr(a, f, mem)?, self.expr(b, f, mem)?);
            let mut it = self.calc(&x, op, &y, f, mem)?;
            it.name = s.into();
            return Ok(it);
        }
        if let Some(r) = s.strip_prefix('(').filter(|r| r.ends_with(')')) {
            return self.expr(&r[..r.len() - 1], f, mem);
        }
        let zero = Item { name: "0".into(), ty: self.base(4, 5), place: Place::Val(0), bits: None };
        let r = match s.chars().next() {
            Some('-') => self.expr(&s[1..], f, mem).and_then(|x| self.calc(&zero, "-", &x, f, mem)),
            Some('!') => self.expr(&s[1..], f, mem).and_then(|x| self.calc(&zero, "==", &x, f, mem)),
            Some('~') => {
                let ones = Item { place: Place::Val(u32::MAX as u64), ..zero };
                self.expr(&s[1..], f, mem).and_then(|x| self.calc(&ones, "^", &x, f, mem))
            }
            Some('0'..='9') if s.contains('.') => {
                let v: f64 = s.trim_end_matches(['f', 'F']).parse().map_err(|_| bad())?;
                Ok(Item { ty: self.base(8, 4), place: Place::Val(v.to_bits()), ..zero }).map(|i| self.narrow(i, v))
            }
            None => Err(bad()),
            _ => return self.atom(s, f, mem),
        };
        r.map(|i| Item { name: s.into(), ..i })
    }
    fn base(&self, size: u32, enc: u8) -> usize {
        self.types.iter().position(|t| matches!(t, Type::Base { size: s, enc: e, .. } if *s == size && *e == enc)).unwrap_or(0)
    }
    /// Chương trình không dùng double thì số thực chỉ còn kiểu float để hiện.
    fn narrow(&self, mut i: Item, v: f64) -> Item {
        if i.ty == 0 {
            i.ty = self.base(4, 4);
            i.place = Place::Val((v as f32).to_bits() as u64);
        }
        i
    }
    fn calc(&self, x: &Item, op: &str, y: &Item, f: Option<&Frame>, mem: Mem) -> Result<Item, String> {
        let regs = f.map_or([0; 16], |f| f.regs);
        let mut num = |it: &Item| -> Result<(i64, bool, Option<f64>), String> {
            let b = self.raw(it, &regs, mem).ok_or("<optimized out>")?;
            let u = b.iter().take(8).rev().fold(0u64, |a, &x| a << 8 | x as u64);
            let sx = 64 - 8 * b.len().clamp(1, 8) as u32;
            match &self.types[self.strip(it.ty)] {
                Type::Base { enc: 4, size: 4, .. } => Ok((0, false, Some(f32::from_bits(u as u32) as f64))),
                Type::Base { enc: 4, .. } => Ok((0, false, Some(f64::from_bits(u)))),
                Type::Base { enc: 5 | 6, .. } if it.bits.is_none() => Ok(((u << sx) as i64 >> sx, false, None)),
                Type::Base { size, .. } => Ok((u as i64, *size >= 4, None)),
                Type::Enum { .. } => Ok((u as i64, false, None)),
                Type::Ptr(_) => Ok((u as i64, true, None)),
                _ => Err("Argument to arithmetic operation not a number or boolean.".into()),
            }
        };
        let ((a, ua, fa), (b, ub, fb)) = (num(x)?, num(y)?);
        let int = |v: i64, uns: bool| Item { name: String::new(), ty: self.base(4, if uns { 7 } else { 5 }), place: Place::Val(v as u32 as u64), bits: None };
        if fa.is_some() || fb.is_some() {
            let (a, b) = (fa.unwrap_or(a as f64), fb.unwrap_or(b as f64));
            let v = match op {
                "+" => a + b,
                "-" => a - b,
                "*" => a * b,
                "/" => a / b,
                "==" => return Ok(int((a == b) as i64, false)),
                "!=" => return Ok(int((a != b) as i64, false)),
                "<" => return Ok(int((a < b) as i64, false)),
                ">" => return Ok(int((a > b) as i64, false)),
                "<=" => return Ok(int((a <= b) as i64, false)),
                ">=" => return Ok(int((a >= b) as i64, false)),
                "&&" => return Ok(int((a != 0.0 && b != 0.0) as i64, false)),
                "||" => return Ok(int((a != 0.0 || b != 0.0) as i64, false)),
                _ => return Err("Integer only operation.".into()),
            };
            let i = Item { name: String::new(), ty: self.base(8, 4), place: Place::Val(v.to_bits()), bits: None };
            return Ok(self.narrow(i, v));
        }
        // con trỏ cộng trừ theo cỡ phần tử
        if let (Type::Ptr(p), "+" | "-") = (&self.types[self.strip(x.ty)], op) {
            if !matches!(self.types[self.strip(y.ty)], Type::Ptr(_)) {
                let d = b * self.size(*p).max(1) as i64;
                return Ok(Item { name: String::new(), ty: x.ty, place: Place::Val((if op == "+" { a + d } else { a - d }) as u32 as u64), bits: None });
            }
        }
        let uns = ua || ub;
        let (a, b) = if uns { (a as u32 as i64, b as u32 as i64) } else { (a, b) };
        let truth = |v: bool| Ok(int(v as i64, false));
        match op {
            "+" => Ok(int(a.wrapping_add(b), uns)),
            "-" => Ok(int(a.wrapping_sub(b), uns)),
            "*" => Ok(int(a.wrapping_mul(b), uns)),
            "/" | "%" if b == 0 => Err("Division by zero".into()),
            "/" => Ok(int(a.wrapping_div(b), uns)),
            "%" => Ok(int(a.wrapping_rem(b), uns)),
            "&" => Ok(int(a & b, uns)),
            "|" => Ok(int(a | b, uns)),
            "^" => Ok(int(a ^ b, uns)),
            "<<" => Ok(int(if (0..32).contains(&b) { a << b } else { 0 }, ua)),
            ">>" => Ok(int(if (0..32).contains(&b) { a >> b } else { 0 }, ua)),
            "==" => truth(a == b),
            "!=" => truth(a != b),
            "<" => truth(a < b),
            ">" => truth(a > b),
            "<=" => truth(a <= b),
            ">=" => truth(a >= b),
            "&&" => truth(a != 0 && b != 0),
            _ => truth(a != 0 || b != 0),
        }
    }

    /// Một toán hạng: tên, ., ->, [số], *, &.
    fn atom(&self, s: &str, f: Option<&Frame>, mem: Mem) -> Result<Item, String> {
        let s = s.trim();
        let regs = f.map_or([0; 16], |f| f.regs);
        if let Some(r) = s.strip_prefix('*') {
            let it = self.expr(r, f, mem)?;
            if let Type::Array { elem, .. } = self.types[self.strip(it.ty)] {
                return self.index(&it, elem, 0).ok_or("Attempt to take contents of a non-pointer value.".into());
            }
            return self.deref(&it, &regs, mem).ok_or("Attempt to take contents of a non-pointer value.".into());
        }
        if let Some(r) = s.strip_prefix('&') {
            let it = self.expr(r, f, mem)?;
            let Place::Mem(a) = it.place else { return Err("Attempt to take address of value not located in memory.".into()) };
            let ty = self.types.iter().position(|t| matches!(t, Type::Ptr(p) if *p == it.ty)).unwrap_or(0);
            return Ok(Item { name: s.into(), ty, place: Place::Val(a as u64), bits: None });
        }
        let end = s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len());
        let (name, mut rest) = s.split_at(end);
        if name.is_empty() {
            return Err("A syntax error in expression.".into());
        }
        let int = || self.base(4, 5);
        let num = |t: &str| t.strip_prefix("0x").map_or_else(|| t.parse::<u64>().ok(), |h| u64::from_str_radix(h, 16).ok());
        let mut it = if let Some(v) = num(name) {
            Item { name: name.into(), ty: int(), place: Place::Val(v), bits: None }
        } else {
            let local = f.and_then(|f| self.locals(f, mem).into_iter().rev().find(|v| v.0 == name));
            match local {
                Some((_, _, Some(i))) => i,
                Some(_) => return Err("<optimized out>".into()),
                None => {
                    let z = Frame { pc: 0, func: String::new(), file: None, line: 0, regs, cfa: 0 };
                    self.globals.iter().find(|g| g.name == name).and_then(|g| self.place(g, &z, mem)).ok_or_else(|| format!("No symbol \"{name}\" in current context."))?
                }
            }
        };
        loop {
            rest = rest.trim_start();
            if rest.is_empty() {
                it.name = s.into();
                return Ok(it);
            }
            if let Some(r) = rest.strip_prefix('[') {
                let (i, r) = r.split_once(']').ok_or("A syntax error in expression.")?;
                let ix = self.expr(i, f, mem)?;
                let n = self.raw(&ix, &regs, mem).ok_or("<optimized out>")?.iter().take(4).rev().fold(0u32, |a, &x| a << 8 | x as u32);
                let (base, elem) = match self.types[self.strip(it.ty)] {
                    Type::Array { elem, .. } => (it.clone(), elem),
                    Type::Ptr(p) => (self.deref(&it, &regs, mem).ok_or("<optimized out>")?, p),
                    _ => return Err("cannot subscript something of type " .to_string() + &self.type_name(it.ty)),
                };
                it = self.index(&base, elem, n).ok_or("<optimized out>")?;
                rest = r;
                continue;
            }
            let r = rest.strip_prefix("->").or_else(|| rest.strip_prefix('.')).ok_or("A syntax error in expression.")?.trim_start();
            if matches!(self.types[self.strip(it.ty)], Type::Ptr(_)) {
                it = self.deref(&it, &regs, mem).ok_or("<optimized out>")?;
            }
            let end = r.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(r.len());
            let Type::Struct { members, .. } = &self.types[self.strip(it.ty)] else { return Err("Attempt to extract a component of a value that is not a structure.".into()) };
            let m = members.iter().find(|m| m.name == r[..end]).ok_or_else(|| format!("There is no member named {}.", &r[..end]))?;
            it = self.member(&it, m).ok_or("<optimized out>")?;
            rest = &r[end..];
        }
    }

    // ---- chồng hàm gọi
    fn cfi(&self, pc: u32, regs: &[u32; 16], mem: Mem) -> Option<(u32, [u32; 16])> {
        let bases = gimli::BaseAddresses::default();
        let mut ctx = gimli::UnwindContext::new();
        let row = self.frame.unwind_info_for_address(&bases, &mut ctx, pc as u64, gimli::DebugFrame::cie_from_offset).ok()?;
        let cfa = match row.cfa() {
            gimli::CfaRule::RegisterAndOffset { register, offset } => regs.get(register.0 as usize)?.wrapping_add(*offset as u32),
            _ => return None,
        };
        let mut out = *regs;
        out[13] = cfa;
        for i in [4, 5, 6, 7, 8, 9, 10, 11, 14] {
            if let Some(gimli::RegisterRule::Offset(o)) = row.register(gimli::Register(i as u16)) {
                let b = mem(cfa.wrapping_add(o as u32), 4)?;
                out[i] = u32::from_le_bytes(b.try_into().ok()?);
            }
        }
        Some((cfa, out))
    }
    pub fn unwind(&self, regs: [u32; 16], mem: Mem) -> Vec<Frame> {
        let mut v = vec![];
        let mut r = regs;
        let mut exact = true;
        for _ in 0..32 {
            let pc = r[15] & !1;
            // địa chỉ quay về nằm sau lệnh gọi, lùi một lệnh để lấy đúng dòng
            let look = if exact { pc } else { pc.wrapping_sub(2) };
            let known = self.func_at(look);
            let name = known.map(|f| f.name.clone()).or_else(|| self.sym_at(look).map(|s| s.0.to_string())).unwrap_or("??".into());
            let line = self.line_at(look);
            let next = self.cfi(look, &r, mem);
            v.push(Frame { pc: if exact { pc } else { look }, func: name.clone(), file: line.map(|l| l.0.to_string()), line: line.map_or(0, |l| l.1), regs: r, cfa: next.map_or(r[13], |n| n.0) });
            let Some((_, mut n)) = next else { break };
            if name == "main" {
                break;
            }
            let lr = n[14];
            if lr >= 0xffff_fff0 {
                // khung ngắt: thanh ghi cũ do phần cứng cất
                let sp = n[13];
                let Some(b) = mem(sp, 32) else { break };
                let g = |i: usize| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
                (n[0], n[1], n[2], n[3], n[12], n[14], n[15]) = (g(0), g(1), g(2), g(3), g(4), g(5), g(6));
                n[13] = sp + 32 + (g(7) >> 7 & 4);
                v.push(Frame { pc: 0, func: "<signal handler called>".into(), file: None, line: 0, regs: n, cfa: sp });
                exact = true;
            } else {
                if !(0x0800_0000..0x3000_0000).contains(&lr) {
                    break;
                }
                n[15] = lr & !1;
                exact = false;
            }
            r = n;
        }
        v
    }
}

/// Tách ở phép toán hai ngôi yếu nhất nằm ngoài ngoặc (bên phải nhất vì kết hợp trái).
fn split_op(s: &str) -> Option<(&str, &str, &str)> {
    const OPS: [(&str, u8); 18] = [("||", 1), ("&&", 2), ("==", 6), ("!=", 6), ("<=", 7), (">=", 7), ("<<", 8), (">>", 8), ("|", 3), ("^", 4), ("&", 5), ("<", 7), (">", 7), ("+", 9), ("-", 9), ("*", 10), ("/", 10), ("%", 10)];
    let (mut depth, mut i, mut operand) = (0, 0, false);
    let mut best: Option<(usize, &str, u8)> = None;
    while i < s.len() {
        let r = &s[i..];
        let c = r.chars().next()?;
        let op = OPS.iter().find(|o| r.starts_with(o.0)).filter(|_| operand && depth == 0 && !r.starts_with("->"));
        if let Some(&(o, p)) = op {
            if best.is_none_or(|b| p <= b.2) {
                best = Some((i, o, p));
            }
            (operand, i) = (false, i + o.len());
            continue;
        }
        if r.starts_with("->") {
            i += 2;
            continue;
        }
        match c {
            '(' | '[' => (depth, operand) = (depth + 1, false),
            ')' | ']' => (depth, operand) = (depth - 1, true),
            c if c.is_alphanumeric() || c == '_' => operand = true,
            _ => {}
        }
        i += c.len_utf8();
    }
    best.map(|(i, o, _)| (&s[..i], o, &s[i + o.len()..]))
}

fn chr(c: u8) -> String {
    match c {
        b'\'' => "'\\''".into(),
        b'\\' => "'\\\\'".into(),
        0x20..=0x7e => format!("'{}'", c as char),
        b'\n' => "'\\n'".into(),
        b'\r' => "'\\r'".into(),
        b'\t' => "'\\t'".into(),
        _ => format!("'\\{c:03o}'"),
    }
}
fn quote(b: &[u8]) -> String {
    let s: String = b
        .iter()
        .map(|&c| match c {
            b'"' => "\\\"".into(),
            0x20..=0x7e => (c as char).to_string(),
            _ => chr(c).trim_matches('\'').to_string(),
        })
        .collect();
    format!("\"{s}\"")
}
/// Giống %.{n}g của C.
fn fnum(v: f64, n: usize) -> String {
    if !v.is_finite() {
        return if v.is_nan() { "nan(0x400000)".into() } else if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    if v == 0.0 {
        return "0".into();
    }
    let e = format!("{:.*e}", n - 1, v);
    let (m, x) = e.split_once('e').unwrap();
    let x: i32 = x.parse().unwrap();
    let cut = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() };
    if x < -4 || x >= n as i32 {
        return format!("{}e{}{:02}", cut(m), if x < 0 { '-' } else { '+' }, x.abs());
    }
    cut(&format!("{:.*}", (n as i32 - 1 - x).max(0) as usize, v))
}
