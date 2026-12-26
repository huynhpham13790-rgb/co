//! Tách từ C để tô màu, dựng Outline và gợi ý code.
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tok {
    Plain,
    Keyword,
    Comment,
    Str,
    Field,
    Ident,
}

pub const KEYWORDS: &[&str] = &[
    "auto", "break", "case", "char", "const", "continue", "default", "do", "double", "else", "enum", "extern", "float", "for", "goto", "if", "inline", "int", "long", "register", "return", "short", "signed", "sizeof", "static", "struct", "switch", "typedef", "union", "unsigned", "void", "volatile", "while", "_Bool", "restrict",
    "asm", "__asm", "__inline",
];

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Tách một dòng thành (loại, từ cột, đến cột) tính theo ký tự. "open" cho biết dòng bắt đầu trong chú thích /* */.
pub fn line(s: &[char], open: bool) -> (Vec<(Tok, usize, usize)>, bool) {
    let (mut v, mut i, mut open) = (vec![], 0, open);
    let first = s.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
    while i < s.len() {
        let st = i;
        if open {
            while i < s.len() && !(s[i] == '*' && s.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            if i < s.len() {
                i += 2;
                open = false;
            }
            v.push((Tok::Comment, st, i));
            continue;
        }
        let c = s[i];
        if c == '/' && s.get(i + 1) == Some(&'/') {
            v.push((Tok::Comment, i, s.len()));
            break;
        }
        if c == '/' && s.get(i + 1) == Some(&'*') {
            open = true;
            i += 2;
            while i < s.len() && !(s[i] == '*' && s.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            if i < s.len() {
                i += 2;
                open = false;
            }
            v.push((Tok::Comment, st, i));
        } else if c == '"' || c == '\'' {
            i += 1;
            while i < s.len() && s[i] != c {
                i += if s[i] == '\\' { 2 } else { 1 };
            }
            i = (i + 1).min(s.len());
            v.push((Tok::Str, st, i));
        } else if c == '#' && i == first {
            i += 1;
            while i < s.len() && s[i].is_whitespace() {
                i += 1;
            }
            while i < s.len() && word(s[i]) {
                i += 1;
            }
            v.push((Tok::Keyword, st, i));
            if s[st..i].iter().collect::<String>().ends_with("include") {
                while i < s.len() && s[i].is_whitespace() {
                    i += 1;
                }
                if i > v.last().unwrap().2 {
                    v.push((Tok::Plain, v.last().unwrap().2, i));
                }
                let q = i;
                if s.get(i) == Some(&'<') {
                    while i < s.len() && s[i] != '>' {
                        i += 1;
                    }
                    i = (i + 1).min(s.len());
                    v.push((Tok::Str, q, i));
                }
            }
        } else if word(c) {
            while i < s.len() && word(s[i]) {
                i += 1;
            }
            let w: String = s[st..i].iter().collect();
            let after = s[..st].iter().rev().find(|c| !c.is_whitespace());
            let arrow = after == Some(&'>') && s[..st].iter().collect::<String>().trim_end().ends_with("->");
            let k = match () {
                _ if c.is_ascii_digit() => Tok::Plain,
                _ if KEYWORDS.contains(&w.as_str()) => Tok::Keyword,
                _ if after == Some(&'.') || arrow => Tok::Field,
                _ => Tok::Ident,
            };
            v.push((k, st, i));
        } else {
            i += 1;
            v.push((Tok::Plain, st, i));
        }
    }
    (v, open)
}

/// Một mục của Outline.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: What,
    pub name: String,
    /// Phần sau tên: "(void) : void".
    pub sig: String,
    pub line: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum What {
    Include,
    Macro,
    Func,
    Proto,
    Var,
    Type,
    Enum,
}

/// (từ, dòng, có xuống dòng trước nó không) sau khi bỏ chú thích; dòng # gộp thành một từ.
fn words(src: &str) -> Vec<(String, usize)> {
    let (mut out, mut open, mut cont) = (vec![], false, false);
    for (n, l) in src.lines().enumerate() {
        let ch: Vec<char> = l.chars().collect();
        let (t, o) = line(&ch, open);
        let text = |a: usize, b: usize| ch[a..b].iter().collect::<String>();
        let bare: String = t.iter().filter(|t| t.0 != Tok::Comment).map(|t| text(t.1, t.2)).collect();
        if cont || (!open && bare.trim_start().starts_with('#')) {
            if cont {
                let last: &mut (String, usize) = out.last_mut().unwrap();
                last.0 = format!("{} {}", last.0.trim_end_matches('\\'), bare.trim());
            } else {
                out.push((bare.trim().to_string(), n));
            }
            cont = bare.trim_end().ends_with('\\');
        } else {
            out.extend(t.iter().filter(|t| t.0 != Tok::Comment).map(|t| (text(t.1, t.2), n)).filter(|t| !t.0.trim().is_empty()));
        }
        open = o;
    }
    out
}

fn join(w: &[(String, usize)]) -> String {
    let mut s = String::new();
    for (t, _) in w {
        let a = s.chars().last();
        let b = t.chars().next().unwrap_or(' ');
        if a.is_some_and(|a| (word(a) || a == '*' || a == ',') && (word(b) || (b == '*' && word(a)))) && !(a == Some('*') && word(b)) {
            s.push(' ');
        }
        s += t;
    }
    s
}

/// Struct và enum tìm thấy khi đọc file.
#[derive(Default)]
struct Parsed {
    items: Vec<Item>,
    structs: Vec<(String, Vec<(String, String)>)>,
}

fn parse(src: &str) -> Parsed {
    let w = words(src);
    let mut p = Parsed::default();
    let mut i = 0;
    let mut decl: Vec<(String, usize)> = vec![];
    let close = |mut i: usize, a: &str, b: &str| {
        let mut n = 0;
        while i < w.len() {
            if w[i].0 == a {
                n += 1;
            } else if w[i].0 == b {
                n -= 1;
                if n == 0 {
                    return i;
                }
            }
            i += 1;
        }
        w.len().saturating_sub(1)
    };
    while i < w.len() {
        let (t, ln) = (&w[i].0, w[i].1);
        if let Some(d) = t.strip_prefix('#') {
            let d = d.trim_start();
            if let Some(r) = d.strip_prefix("include") {
                p.items.push(Item { kind: What::Include, name: r.trim().trim_matches(['"', '<', '>']).into(), sig: String::new(), line: ln });
            } else if let Some(r) = d.strip_prefix("define") {
                let r = r.trim_start();
                let n = r.find(|c| !word(c)).unwrap_or(r.len());
                p.items.push(Item { kind: What::Macro, name: r[..n].into(), sig: r[n..].trim().into(), line: ln });
            }
            i += 1;
            continue;
        }
        match t.as_str() {
            "extern" if w.get(i + 1).is_some_and(|x| x.0 == "\"C\"") => i += 2 + usize::from(w.get(i + 2).is_some_and(|x| x.0 == "{")),
            "}" => {
                decl.clear();
                i += 1;
            }
            "{" => {
                let e = close(i, "{", "}");
                // đang gõ dở thì chưa có dấu đóng
                let body = w.get(i + 1..e).unwrap_or(&[]);
                let is = |k: &str| decl.iter().any(|d| d.0 == k);
                if is("enum") {
                    let mut first = true;
                    for x in body {
                        if x.0 == "," {
                            first = true;
                        } else if first && !x.0.starts_with('#') {
                            p.items.push(Item { kind: What::Enum, name: x.0.clone(), sig: String::new(), line: x.1 });
                            first = false;
                        }
                    }
                }
                if is("struct") || is("union") {
                    let mut m = vec![];
                    members(body, &mut m);
                    let tag = decl.last().filter(|d| d.0 != "struct" && d.0 != "union").map(|d| d.0.clone());
                    let alias = if is("typedef") { w[e + 1..].iter().take_while(|x| x.0 != ";").filter(|x| x.0.chars().all(word)).last().map(|x| x.0.clone()) } else { None };
                    for n in tag.into_iter().chain(alias) {
                        p.structs.push((n, m.clone()));
                    }
                }
                if let Some(f) = func(&decl) {
                    p.items.push(Item { kind: What::Func, ..f });
                    decl.clear();
                } else {
                    decl.push(("{}".into(), ln));
                }
                i = e + 1;
            }
            ";" => {
                if let Some(d) = decl.iter().position(|d| d.0 == "typedef") {
                    if let Some(n) = decl[d..].iter().rev().find(|x| x.0.chars().all(word)) {
                        p.items.push(Item { kind: What::Type, name: n.0.clone(), sig: String::new(), line: n.1 });
                    }
                } else if let Some(f) = func(&decl) {
                    p.items.push(Item { kind: What::Proto, ..f });
                } else if let Some((n, ty)) = var(&decl) {
                    let line = decl.last().unwrap().1;
                    p.items.push(Item { kind: What::Var, name: n, sig: format!(" : {ty}"), line });
                }
                decl.clear();
                i += 1;
            }
            _ => {
                decl.push(w[i].clone());
                i += 1;
            }
        }
    }
    p
}

const NOISE: &[&str] = &["static", "extern", "inline", "__INLINE", "__STATIC_INLINE", "__inline", "register", "__weak"];

/// "void Ham ( int a )" -> mục hàm.
fn func(d: &[(String, usize)]) -> Option<Item> {
    let o = d.iter().position(|x| x.0 == "(")?;
    if o < 1 || d.last()?.0 != ")" && !d.iter().any(|x| x.0 == "__attribute__") || d.iter().any(|x| x.0 == "=" || x.0 == "{}") {
        return None;
    }
    let n = &d[o - 1];
    if !n.0.chars().all(word) || o < 2 || KEYWORDS.contains(&n.0.as_str()) {
        return None;
    }
    let mut depth = 0;
    let e = d[o..].iter().position(|x| {
        depth += i32::from(x.0 == "(") - i32::from(x.0 == ")");
        depth == 0
    })? + o;
    let ret: Vec<_> = d[..o - 1].iter().filter(|x| !NOISE.contains(&x.0.as_str())).cloned().collect();
    // bỏ tên tham số, giữ kiểu, như Outline của Eclipse
    let args: Vec<String> = d[o + 1..e]
        .split(|x| x.0 == ",")
        .map(|a| {
            let cut = a.len() > 1 && a.last().is_some_and(|l| l.0.chars().all(word) && !KEYWORDS.contains(&l.0.as_str()));
            join(if cut { &a[..a.len() - 1] } else { a })
        })
        .collect();
    Some(Item { kind: What::Func, name: n.0.clone(), sig: format!("({}) : {}", args.join(", "), join(&ret)), line: n.1 })
}
/// "int a [ 5 ] = 1" -> ("a", "int[]").
fn var(d: &[(String, usize)]) -> Option<(String, String)> {
    let e = d.iter().position(|x| x.0 == "=" || x.0 == "[" || x.0 == ",").unwrap_or(d.len());
    let n = d[..e].last()?;
    if e < 2 || !n.0.chars().all(word) || d[..e].iter().any(|x| x.0 == "{}" || x.0 == "(" || x.0 == ")") {
        return None;
    }
    let ty: Vec<_> = d[..e - 1].iter().filter(|x| !NOISE.contains(&x.0.as_str())).cloned().collect();
    Some((n.0.clone(), join(&ty) + if d.get(e).is_some_and(|x| x.0 == "[") { "[]" } else { "" }))
}
fn members(w: &[(String, usize)], out: &mut Vec<(String, String)>) {
    let mut d: Vec<(String, usize)> = vec![];
    let mut depth = 0;
    for x in w.iter().filter(|x| !x.0.starts_with('#')) {
        match x.0.as_str() {
            "{" => depth += 1,
            "}" => depth -= 1,
            ";" => {
                let c = d.iter().position(|x| x.0 == ":").unwrap_or(d.len());
                if let Some((n, t)) = var(&d[..c]) {
                    out.push((n, t));
                }
                d.clear();
            }
            _ if depth == 0 || d.is_empty() || depth > 0 => d.push(x.clone()),
            _ => {}
        }
    }
}

pub fn outline(src: &str) -> Vec<Item> {
    parse(src).items
}

/// Bảng tên của cả project.
#[derive(Default)]
pub struct Syms {
    pub items: BTreeMap<String, Vec<(Item, PathBuf)>>,
    pub structs: HashMap<String, Vec<(String, String)>>,
    pub enums: HashSet<String>,
}

impl Syms {
    pub fn add(&mut self, file: &Path, src: &str) {
        let p = parse(src);
        for i in p.items {
            if i.kind == What::Include {
                continue;
            }
            if i.kind == What::Enum {
                self.enums.insert(i.name.clone());
            }
            self.items.entry(i.name.clone()).or_default().push((i, file.to_path_buf()));
        }
        self.structs.extend(p.structs);
    }
    pub fn load(files: &[PathBuf]) -> Self {
        let mut s = Self::default();
        for f in files {
            if let Ok(d) = std::fs::read(f) {
                s.add(f, &String::from_utf8_lossy(&d));
            }
        }
        s
    }
    /// Nơi định nghĩa một tên, ưu tiên thân hàm.
    pub fn find(&self, name: &str) -> Option<&(Item, PathBuf)> {
        let v = self.items.get(name)?;
        v.iter().find(|i| i.0.kind == What::Func).or(v.first())
    }
    /// Kiểu struct của biểu thức đứng trước "." hoặc "->".
    fn type_of(&self, expr: &str, local: &str) -> Option<String> {
        let parts: Vec<&str> = expr.split(['.', '>']).map(|s| s.trim_end_matches('-').split('[').next().unwrap_or("").trim_matches(['(', ')', '*', '&', ' '])).collect();
        let base = parts.first()?;
        let known = |t: &str| t.split(|c: char| !word(c)).find(|w| self.structs.contains_key(*w)).map(String::from);
        let by_items = |v: &[Item]| v.iter().find(|i| i.name == *base).and_then(|i| known(&i.sig));
        let mut t = self
            .local_var(local, base)
            .and_then(|t| known(&t))
            .or_else(|| self.items.get(*base).and_then(|v| v.iter().find_map(|i| known(&i.0.sig))))
            .or_else(|| by_items(&outline(local)))?;
        for m in &parts[1..] {
            let ty = self.structs.get(&t)?.iter().find(|x| x.0 == *m)?.1.clone();
            t = known(&ty)?;
        }
        Some(t)
    }
    /// "GPIO_InitTypeDef x;" hay tham số "GPIO_TypeDef* x" trong file đang sửa.
    fn local_var(&self, src: &str, name: &str) -> Option<String> {
        let w = words(src);
        (1..w.len()).rev().find_map(|i| {
            if w[i].0 != name {
                return None;
            }
            w[..i].iter().rev().take_while(|x| x.0 == "*" || x.0.chars().all(word)).find(|x| self.structs.contains_key(&x.0)).map(|x| x.0.clone())
        })
    }
    /// Gợi ý cho phần text trước con trỏ: (số ký tự đã gõ của từ, danh sách (chèn, mô tả, loại)).
    pub fn complete(&self, before: &str, local: &str) -> (usize, Vec<(String, String, What)>) {
        let typed: String = before.chars().rev().take_while(|&c| word(c)).collect::<Vec<_>>().into_iter().rev().collect();
        let head = before[..before.len() - typed.len()].trim_end();
        let low = typed.to_lowercase();
        let hit = |n: &str| n.to_lowercase().starts_with(&low);
        let n = typed.chars().count();
        if let Some(e) = head.strip_suffix("->").or_else(|| head.strip_suffix('.').filter(|e| !e.ends_with(|c: char| c.is_ascii_digit()) || e.ends_with(word))) {
            let st = e.char_indices().rev().take_while(|(_, c)| word(*c) || matches!(c, '.' | '-' | '>' | '[' | ']')).last().map_or(e.len(), |x| x.0);
            let v = self.type_of(&e[st..], local).and_then(|t| self.structs.get(&t));
            return (n, v.map_or(vec![], |v| v.iter().filter(|m| hit(&m.0)).map(|m| (m.0.clone(), format!(" : {}", m.1), What::Var)).collect()));
        }
        let mut v: Vec<(String, String, What)> = outline(local).into_iter().filter(|i| i.kind != What::Include && hit(&i.name)).map(|i| (i.name, if i.kind == What::Macro { String::new() } else { i.sig }, i.kind)).collect();
        for (k, i) in &self.items {
            if hit(k) {
                let i = &i[0].0;
                v.push((k.clone(), if i.kind == What::Macro { String::new() } else { i.sig.clone() }, i.kind));
            }
        }
        for k in KEYWORDS.iter().filter(|k| !k.starts_with('_') && hit(k)) {
            v.push((k.to_string(), String::new(), What::Type));
        }
        v.sort_by_key(|x| x.0.to_lowercase());
        v.dedup_by(|a, b| a.0 == b.0);
        v.truncate(400);
        (n, v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens() {
        let s: Vec<char> = "  GPIOC->ODR ^= 1; // x".chars().collect();
        let (t, o) = line(&s, false);
        assert!(!o);
        assert_eq!(t.iter().find(|t| t.0 == Tok::Field).unwrap(), &(Tok::Field, 9, 12));
        assert_eq!(t.last().unwrap().0, Tok::Comment);
        let (_, o) = line(&"int a; /* mo".chars().collect::<Vec<_>>(), false);
        assert!(o);
        let (t, o) = line(&"het */ int".chars().collect::<Vec<_>>(), true);
        assert!(!o && t.last().unwrap().0 == Tok::Keyword);
    }

    const SRC: &str = r#"
#include "stm32f0xx.h"
#define LED_ON  GPIOC->BSRR = 1
typedef enum IRQn { A_IRQn = -1, B_IRQn = 5 /* x, y */ } IRQn_Type;
typedef struct { __IO uint32_t MODER; uint16_t OTYPER; uint32_t AFR[2]; } GPIO_TypeDef;
typedef struct { GPIO_TypeDef *port; } Led_t;
#define GPIOC ((GPIO_TypeDef *) 0x48000800)
static volatile int dem = 0;
void Delay(volatile uint32_t t);
void Delay(volatile uint32_t t)
{
    if (t) { while (t--); }
}
int main(void) { Led_t l; return 0; }
"#;

    #[test]
    fn outline_like_eclipse() {
        let o = outline(SRC);
        let f: Vec<String> = o.iter().filter(|i| i.kind == What::Func).map(|i| format!("{}{}", i.name, i.sig)).collect();
        assert_eq!(f, ["Delay(volatile uint32_t) : void", "main(void) : int"]);
        assert_eq!(o[0].name, "stm32f0xx.h");
        assert_eq!(o.iter().find(|i| i.name == "Delay" && i.kind == What::Func).unwrap().line, 9);
        assert!(o.iter().any(|i| i.kind == What::Var && i.name == "dem" && i.sig == " : volatile int"));
        assert!(o.iter().any(|i| i.kind == What::Enum && i.name == "B_IRQn"));
    }

    #[test]
    fn completion() {
        let mut s = Syms::default();
        s.add(Path::new("a.h"), SRC);
        let names = |b: &str| s.complete(b, SRC).1.into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(names("GPIOC->"), ["MODER", "OTYPER", "AFR"]);
        assert_eq!(names("x = GPIOC->m"), ["MODER"]);
        assert_eq!(names("l.port->OT"), ["OTYPER"]);
        assert_eq!(names("  Del"), ["Delay"]);
        assert!(names("0x1.").is_empty());
        assert_eq!(s.find("Delay").unwrap().0.line, 9);
    }

    /// Outline, tô màu và gợi ý chạy sau mỗi phím: không được hỏng ở bất kỳ chỗ gõ dở nào.
    #[test]
    fn survives_every_prefix() {
        let more = r##"
/* chú thích tiếng Việt
   nhiều dòng */ // đèn đỏ
#define Đèn_ĐỎ (1<<8) /* đỏ */
#define LED_Đ
#define CỘNG(a, b) \
    ((a) + \
     (b))
#  include <stdio.h>
extern "C" { int c_ở_đây; }
struct Nút { union { int x; char *tên; } u; struct Nút *kế; unsigned cờ : 3; } nút[2] = { { { 1 }, 0, 2 } };
enum { TẮT, BẬT = 'Ậ', NHÁY };
char *s = "chuỗi \"dở\" \\", c = '\'';
static int (*hàm)(int, char **) = 0;
int đếm(int số[], struct Nút *p) __attribute__((weak));
void f(void) { switch (p->kế->u.x) { case 1: s = "a{b"; break; default: GPIOC->BSRR = 0x1.; } }
}}} ) ] ; struct { enum { typedef struct X { int
"##;
        let all: Vec<char> = (SRC.to_string() + more).chars().collect();
        for skip in [0, SRC.chars().count()] {
            for n in skip..=all.len() {
                let src: String = all[skip..n].iter().collect();
                let mut open = false;
                for l in src.split('\n') {
                    let l: Vec<char> = l.chars().collect();
                    let (t, o) = line(&l, open);
                    assert!(t.iter().all(|t| t.1 <= t.2 && t.2 <= l.len()));
                    open = o;
                }
                let mut s = Syms::default();
                s.add(Path::new("a.c"), &src);
                s.complete(src.rsplit('\n').next().unwrap(), &src);
            }
        }
        let o = outline("#define Đèn_ĐỎ (1<<8)\ntypedef struct {");
        assert_eq!((o[0].name.as_str(), o[0].sig.as_str()), ("Đèn_ĐỎ", "(1<<8)"));
    }
}
