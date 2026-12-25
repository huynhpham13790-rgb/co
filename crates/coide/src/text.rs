//! Bộ đệm văn bản của editor: sửa, hoàn tác, tìm kiếm, thụt dòng.
pub type Pos = (usize, usize);
pub const TAB: usize = 4;

#[derive(Clone)]
struct Op {
    at: Pos,
    old: String,
    new: String,
    cur: Pos,
    group: u32,
}

pub struct Text {
    pub lines: Vec<Vec<char>>,
    pub cur: Pos,
    pub sel: Pos,
    undo: Vec<Op>,
    redo: Vec<Op>,
    group: u32,
    /// Số lệnh undo lúc lưu lần cuối; None nghĩa là trạng thái đã lưu không quay lại được nữa.
    saved: Option<usize>,
    /// Tăng mỗi lần sửa để nơi khác biết mà tính lại.
    pub rev: u64,
    crlf: bool,
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Text {
    pub fn new(s: &str) -> Self {
        let crlf = s.contains("\r\n");
        let lines = s.split('\n').map(|l| l.trim_end_matches('\r').chars().collect()).collect();
        Text { lines, cur: (0, 0), sel: (0, 0), undo: vec![], redo: vec![], group: 0, saved: Some(0), rev: 0, crlf }
    }
    pub fn all(&self) -> String {
        self.lines.iter().map(|l| l.iter().collect::<String>()).collect::<Vec<_>>().join("\n")
    }
    /// Nội dung để ghi file, giữ kiểu xuống dòng cũ.
    pub fn to_file(&self) -> String {
        let s = self.all();
        if self.crlf { s.replace('\n', "\r\n") } else { s }
    }
    pub fn dirty(&self) -> bool {
        self.saved != Some(self.undo.len())
    }
    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
        self.group += 1;
    }
    pub fn range(&self) -> (Pos, Pos) {
        (self.cur.min(self.sel), self.cur.max(self.sel))
    }
    pub fn has_sel(&self) -> bool {
        self.cur != self.sel
    }
    pub fn slice(&self, a: Pos, b: Pos) -> String {
        if a.0 == b.0 {
            return self.lines[a.0][a.1..b.1].iter().collect();
        }
        let mut s: String = self.lines[a.0][a.1..].iter().collect();
        for l in &self.lines[a.0 + 1..b.0] {
            s.push('\n');
            s.extend(l);
        }
        s.push('\n');
        s.extend(&self.lines[b.0][..b.1]);
        s
    }
    pub fn selected(&self) -> String {
        let (a, b) = self.range();
        self.slice(a, b)
    }
    pub fn clamp(&self, p: Pos) -> Pos {
        let l = p.0.min(self.lines.len() - 1);
        (l, p.1.min(self.lines[l].len()))
    }
    fn raw(&mut self, a: Pos, b: Pos, s: &str) -> Pos {
        let tail = self.lines[b.0][b.1..].to_vec();
        self.lines[a.0].truncate(a.1);
        let mut new: Vec<Vec<char>> = s.split('\n').map(|l| l.chars().collect()).collect();
        let n = new.len() - 1;
        self.lines[a.0].append(&mut new[0]);
        if n == 0 {
            let c = self.lines[a.0].len();
            self.lines[a.0].extend(tail);
            self.lines.drain(a.0 + 1..=b.0);
            self.rev += 1;
            return (a.0, c);
        }
        let c = new[n].len();
        new[n].extend(tail);
        self.lines.splice(a.0 + 1..=b.0, new.into_iter().skip(1));
        self.rev += 1;
        (a.0 + n, c)
    }
    /// Thay đoạn a..b bằng s, con trỏ đứng cuối phần mới.
    pub fn replace(&mut self, a: Pos, b: Pos, s: &str) -> Pos {
        let s = s.replace("\r\n", "\n");
        let old = self.slice(a, b);
        if self.saved.is_some_and(|n| n > self.undo.len()) {
            self.saved = None;
        }
        self.redo.clear();
        // gõ liền từng chữ thì gộp thành một lần hoàn tác
        let glue = s.chars().count() == 1 && s != "\n" && old.is_empty() && self.saved != Some(self.undo.len()) && self.undo.last().is_some_and(|u| u.group == self.group && u.old.is_empty() && end(u.at, &u.new) == a && !u.new.contains('\n') && !u.new.ends_with(' '));
        if glue {
            self.undo.last_mut().unwrap().new += &s;
        } else {
            self.undo.push(Op { at: a, old, new: s.clone(), cur: self.cur, group: self.group });
        }
        let e = self.raw(a, b, &s);
        self.cur = e;
        self.sel = e;
        e
    }
    pub fn insert(&mut self, s: &str) {
        let (a, b) = self.range();
        self.replace(a, b, s);
    }
    /// Kết thúc một thao tác, để lần gõ sau tách khỏi lần hoàn tác này.
    pub fn end_group(&mut self) {
        self.group += 1;
    }
    /// Gom nhiều phép thay thành một lần hoàn tác.
    pub fn grouped(&mut self, f: impl FnOnce(&mut Self)) {
        self.group += 1;
        let n = self.undo.len();
        f(self);
        let g = u32::MAX - self.group;
        self.undo[n..].iter_mut().for_each(|o| o.group = g);
        self.group += 1;
    }
    pub fn undo(&mut self) {
        let mut g = None;
        while let Some(o) = self.undo.last() {
            if g.is_some_and(|g| g != o.group || g < u32::MAX / 2) {
                break;
            }
            g = Some(o.group);
            let o = self.undo.pop().unwrap();
            self.raw(o.at, end(o.at, &o.new), &o.old);
            self.cur = o.cur;
            self.sel = o.cur;
            self.redo.push(o);
        }
        self.group += 1;
    }
    pub fn redo(&mut self) {
        let mut g = None;
        while let Some(o) = self.redo.last() {
            if g.is_some_and(|g| g != o.group || g < u32::MAX / 2) {
                break;
            }
            g = Some(o.group);
            let o = self.redo.pop().unwrap();
            self.cur = self.raw(o.at, end(o.at, &o.old), &o.new);
            self.sel = self.cur;
            self.undo.push(o);
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Cột hiển thị của một ký tự, tính cả tab.
    pub fn vis(&self, p: Pos) -> usize {
        self.lines[p.0][..p.1].iter().fold(0, |c, &ch| if ch == '\t' { (c / TAB + 1) * TAB } else { c + 1 })
    }
    /// Ký tự gần cột hiển thị nhất.
    pub fn from_vis(&self, line: usize, x: f32) -> Pos {
        let mut c = 0;
        for (i, &ch) in self.lines[line].iter().enumerate() {
            let n = if ch == '\t' { (c / TAB + 1) * TAB } else { c + 1 };
            if x < (c + n) as f32 / 2.0 {
                return (line, i);
            }
            c = n;
        }
        (line, self.lines[line].len())
    }
    pub fn left(&self, p: Pos) -> Pos {
        match p {
            (l, c) if c > 0 => (l, c - 1),
            (l, _) if l > 0 => (l - 1, self.lines[l - 1].len()),
            p => p,
        }
    }
    pub fn right(&self, p: Pos) -> Pos {
        if p.1 < self.lines[p.0].len() {
            (p.0, p.1 + 1)
        } else if p.0 + 1 < self.lines.len() {
            (p.0 + 1, 0)
        } else {
            p
        }
    }
    pub fn word_left(&self, mut p: Pos) -> Pos {
        p = self.left(p);
        let l = &self.lines[p.0];
        while p.1 > 0 && l.get(p.1).is_some_and(|c| c.is_whitespace()) {
            p.1 -= 1;
        }
        if l.get(p.1).is_some_and(|&c| word(c)) {
            while p.1 > 0 && word(l[p.1 - 1]) {
                p.1 -= 1;
            }
        }
        p
    }
    pub fn word_right(&self, p: Pos) -> Pos {
        let l = &self.lines[p.0];
        if p.1 >= l.len() {
            return self.right(p);
        }
        let mut c = p.1;
        if word(l[c]) {
            while c < l.len() && word(l[c]) {
                c += 1;
            }
        } else {
            c += 1;
        }
        while c < l.len() && l[c].is_whitespace() {
            c += 1;
        }
        (p.0, c)
    }
    /// Từ nằm dưới con trỏ.
    pub fn word_at(&self, p: Pos) -> (Pos, Pos) {
        let l = &self.lines[p.0];
        let (mut a, mut b) = (p.1.min(l.len()), p.1.min(l.len()));
        while a > 0 && word(l[a - 1]) {
            a -= 1;
        }
        while b < l.len() && word(l[b]) {
            b += 1;
        }
        ((p.0, a), (p.0, b))
    }

    fn indent_of(&self, l: usize) -> String {
        self.lines[l].iter().take_while(|c| **c == ' ' || **c == '\t').collect()
    }
    /// Gõ một ký tự, tự đóng ngoặc như Eclipse.
    pub fn type_char(&mut self, c: char) {
        let next = self.lines[self.cur.0].get(self.cur.1).copied();
        let prev = self.cur.1.checked_sub(1).map(|i| self.lines[self.cur.0][i]);
        if !self.has_sel() {
            if matches!(c, ')' | ']' | '"' | '\'') && next == Some(c) {
                self.cur.1 += 1;
                self.sel = self.cur;
                return;
            }
            let free = next.is_none_or(|n| n.is_whitespace() || matches!(n, ')' | ';' | ',' | ']' | '}'));
            let pair = match c {
                '(' if free => "()",
                '[' if free => "[]",
                '"' if free && !prev.is_some_and(word) => "\"\"",
                '\'' if free && !prev.is_some_and(word) => "''",
                _ => "",
            };
            if !pair.is_empty() {
                self.insert(pair);
                self.cur.1 -= 1;
                self.sel = self.cur;
                self.end_group();
                return;
            }
            // gõ } trên dòng trống thì lùi về đúng cột của {
            if c == '}' && self.lines[self.cur.0].iter().all(|c| c.is_whitespace()) {
                let ind = self.open_brace(self.cur).map_or(String::new(), |l| self.indent_of(l));
                let n = self.lines[self.cur.0].len();
                self.replace((self.cur.0, 0), (self.cur.0, n), &(ind + "}"));
                return;
            }
        }
        self.insert(c.encode_utf8(&mut [0; 4]));
    }
    /// Dòng chứa dấu { đang mở tại p.
    fn open_brace(&self, p: Pos) -> Option<usize> {
        let mut n = 0;
        for l in (0..=p.0).rev() {
            let e = if l == p.0 { p.1 } else { self.lines[l].len() };
            for &c in self.lines[l][..e].iter().rev() {
                match c {
                    '}' => n += 1,
                    '{' if n == 0 => return Some(l),
                    '{' => n -= 1,
                    _ => {}
                }
            }
        }
        None
    }
    pub fn enter(&mut self) {
        let (a, _) = self.range();
        let mut ind = self.indent_of(a.0);
        ind = ind.chars().take(a.1).collect();
        let before: String = self.lines[a.0][..a.1].iter().collect();
        if before.trim_end().ends_with('{') && !self.has_sel() {
            let bal: i32 = self.lines.iter().flatten().map(|c| i32::from(*c == '{') - i32::from(*c == '}')).sum();
            let step = if ind.contains(' ') && !ind.contains('\t') || self.spaces() { " ".repeat(TAB) } else { "\t".into() };
            let rest: String = self.lines[a.0][a.1..].iter().collect();
            if bal > 0 && rest.trim().is_empty() {
                self.grouped(|t| {
                    t.insert(&format!("\n{ind}{step}\n{ind}}}"));
                    t.cur = (a.0 + 1, (ind + &step).chars().count());
                    t.sel = t.cur;
                });
            } else {
                self.insert(&format!("\n{ind}{step}"));
            }
            return;
        }
        self.insert(&format!("\n{ind}"));
    }
    /// File thụt bằng dấu cách hay tab.
    fn spaces(&self) -> bool {
        let n = |p: &str| self.lines.iter().filter(|l| l.iter().collect::<String>().starts_with(p)).count();
        n("    ") > n("\t")
    }
    pub fn tab(&mut self, back: bool) {
        let (a, b) = self.range();
        if a.0 == b.0 && !back {
            return self.insert("\t");
        }
        let last = if b.1 == 0 && b.0 > a.0 { b.0 - 1 } else { b.0 };
        self.grouped(|t| {
            for l in a.0..=last {
                if !back {
                    t.replace((l, 0), (l, 0), "\t");
                } else {
                    let n = if t.lines[l].first() == Some(&'\t') { 1 } else { t.lines[l].iter().take(TAB).take_while(|c| **c == ' ').count() };
                    t.replace((l, 0), (l, n), "");
                }
            }
        });
        if a.0 != b.0 {
            self.sel = (a.0, 0);
            self.cur = if last < b.0 { (b.0, 0) } else { (b.0, self.lines[b.0].len()) };
        }
    }
    /// Ctrl+/ : thêm hoặc bỏ // ở các dòng đang chọn.
    pub fn comment(&mut self) {
        let (a, b) = self.range();
        let last = if b.1 == 0 && b.0 > a.0 { b.0 - 1 } else { b.0 };
        let on = (a.0..=last).all(|l| self.lines[l].iter().collect::<String>().trim_start().starts_with("//"));
        let (cur, sel) = (self.cur, self.sel);
        self.grouped(|t| {
            for l in a.0..=last {
                if on {
                    let i = t.lines[l].iter().position(|c| *c == '/').unwrap();
                    t.replace((l, i), (l, i + 2), "");
                } else {
                    t.replace((l, 0), (l, 0), "//");
                }
            }
        });
        self.cur = self.clamp(cur);
        self.sel = self.clamp(sel);
    }
    pub fn delete_line(&mut self) {
        let (a, b) = self.range();
        let (s, e) = if b.0 + 1 < self.lines.len() { ((a.0, 0), (b.0 + 1, 0)) } else { ((a.0, 0), (b.0, self.lines[b.0].len())) };
        self.replace(s, e, "");
        self.end_group();
    }
    /// Alt+Up / Alt+Down.
    pub fn move_lines(&mut self, down: bool) {
        let (a, b) = self.range();
        let (cur, sel) = (self.cur, self.sel);
        if (down && b.0 + 1 >= self.lines.len()) || (!down && a.0 == 0) {
            return;
        }
        let (s, e) = if down { (a.0, b.0 + 1) } else { (a.0 - 1, b.0) };
        let mut v: Vec<String> = (s..=e).map(|l| self.lines[l].iter().collect()).collect();
        if down { v.rotate_right(1) } else { v.rotate_left(1) }
        self.end_group();
        self.replace((s, 0), (e, self.lines[e].len()), &v.join("\n"));
        let mv = |p: Pos| (if down { p.0 + 1 } else { p.0 - 1 }, p.1);
        (self.cur, self.sel) = (mv(cur), mv(sel));
        self.end_group();
    }
    /// Ctrl+Shift+F / Ctrl+I: thụt lại dòng theo ngoặc nhọn.
    pub fn reindent(&mut self) {
        let (a, b) = if self.has_sel() { self.range() } else { ((0, 0), (self.lines.len() - 1, 0)) };
        let step = if self.spaces() { " ".repeat(TAB) } else { "\t".into() };
        let (mut depth, mut open, mut hang) = (0i32, false, false);
        let mut todo = vec![];
        for l in 0..self.lines.len() {
            let was = open;
            let (t, o) = crate::lex::line(&self.lines[l], open);
            open = o;
            let code: String = t.iter().filter(|t| t.0 != crate::lex::Tok::Comment && t.0 != crate::lex::Tok::Str).map(|t| self.lines[l][t.1..t.2].iter().collect::<String>()).collect();
            let c = code.trim();
            let closing = c.chars().take_while(|c| *c == '}').count() as i32;
            let label = (c.starts_with("case ") || c.starts_with("default")) && c.contains(':');
            if (a.0..=b.0).contains(&l) && !was {
                let text: String = self.lines[l].iter().collect();
                let n = (depth - closing - i32::from(label) + i32::from(hang && !c.starts_with('{'))).max(0) as usize;
                let want = if c.starts_with('#') || text.trim().is_empty() { text.trim().to_string() } else { step.repeat(n) + text.trim_start() };
                if want != text {
                    todo.push((l, want));
                }
            }
            depth += c.chars().map(|c| i32::from(c == '{') - i32::from(c == '}')).sum::<i32>();
            // switch: thân thụt thêm một cấp so với case
            hang = ["if", "for", "while", "else"].iter().any(|k| c.starts_with(k)) && !c.ends_with(['{', ';', '}']) && !c.is_empty();
        }
        let cur = self.cur;
        self.grouped(|t| {
            for (l, s) in todo {
                let n = t.lines[l].len();
                t.replace((l, 0), (l, n), &s);
            }
        });
        self.cur = self.clamp(cur);
        self.sel = self.cur;
    }

    /// Tìm từ vị trí con trỏ. Trả về đoạn tìm thấy.
    pub fn find(&self, q: &Find, from: Pos) -> Option<(Pos, Pos)> {
        let n = self.lines.len();
        let all = |l: usize| q.hits(&self.lines[l]);
        if q.back {
            for k in 0..=n {
                let Some(l) = from.0.checked_sub(k).or(if q.wrap { (n + from.0).checked_sub(k) } else { None }) else { break };
                if let Some(h) = all(l).into_iter().rev().find(|h| k > 0 || h.1 <= from.1) {
                    return Some(((l, h.0), (l, h.1)));
                }
            }
        } else {
            for k in 0..=n {
                let l = from.0 + k;
                if l >= n && !q.wrap {
                    break;
                }
                if let Some(h) = all(l % n).into_iter().find(|h| k > 0 || h.0 >= from.1) {
                    return Some(((l % n, h.0), (l % n, h.1)));
                }
            }
        }
        None
    }
}

/// Vị trí sau khi chèn s tại at.
fn end(at: Pos, s: &str) -> Pos {
    match s.rsplit_once('\n') {
        Some((h, t)) => (at.0 + h.matches('\n').count() + 1, t.chars().count()),
        None => (at.0, at.1 + s.chars().count()),
    }
}

#[derive(Clone, Default)]
pub struct Find {
    pub what: String,
    pub back: bool,
    pub case: bool,
    pub whole: bool,
    pub wrap: bool,
}
impl Find {
    pub fn hits(&self, l: &[char]) -> Vec<(usize, usize)> {
        let f = |c: char| if self.case { c } else { c.to_lowercase().next().unwrap_or(c) };
        let w: Vec<char> = self.what.chars().map(f).collect();
        let mut v = vec![];
        let mut i = 0;
        while !w.is_empty() && i + w.len() <= l.len() {
            let e = i + w.len();
            let edge = !self.whole || (i == 0 || !word(l[i - 1])) && (e == l.len() || !word(l[e]));
            if edge && l[i..e].iter().zip(&w).all(|(a, b)| f(*a) == *b) {
                v.push((i, e));
                i = e;
            } else {
                i += 1;
            }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) -> Text {
        let mut t = Text::new("");
        for c in s.chars() {
            if c == '\n' { t.enter() } else { t.type_char(c) }
        }
        t
    }

    #[test]
    fn typing_braces_and_undo() {
        let mut t = typed("int main(void)\n{\nif(a)");
        assert_eq!(t.all(), "int main(void)\n{\n\tif(a)\n}");
        while t.can_undo() {
            t.undo();
        }
        assert_eq!(t.all(), "");
        assert!(!t.dirty());
        while t.can_redo() {
            t.redo();
        }
        assert_eq!(t.all(), "int main(void)\n{\n\tif(a)\n}");
    }

    #[test]
    fn dirty_follows_saved_state() {
        let mut t = Text::new("a");
        t.insert("b");
        assert!(t.dirty());
        t.mark_saved();
        t.insert("c");
        t.undo();
        assert!(!t.dirty());
        t.undo();
        assert!(t.dirty());
        t.insert("x");
        assert!(t.dirty());
    }

    #[test]
    fn multi_line_edits() {
        let mut t = Text::new("a\r\nb\r\nc");
        assert_eq!(t.to_file(), "a\r\nb\r\nc");
        (t.sel, t.cur) = ((0, 0), (2, 0));
        t.tab(false);
        assert_eq!(t.all(), "\ta\n\tb\nc");
        t.tab(true);
        assert_eq!(t.all(), "a\nb\nc");
        t.comment();
        assert_eq!(t.all(), "//a\n//b\nc");
        t.undo();
        assert_eq!(t.all(), "a\nb\nc");
        (t.sel, t.cur) = ((0, 0), (0, 0));
        t.move_lines(true);
        assert_eq!(t.all(), "b\na\nc");
        t.delete_line();
        assert_eq!(t.all(), "b\nc");
    }

    #[test]
    fn search_and_indent() {
        let mut t = Text::new("led LED Led1\nled");
        let q = Find { what: "led".into(), whole: true, wrap: true, ..Default::default() };
        assert_eq!(t.find(&q, (0, 1)), Some(((0, 4), (0, 7))));
        assert_eq!(t.find(&q, (0, 7)), Some(((1, 0), (1, 3))));
        assert_eq!(t.find(&q, (1, 1)), Some(((0, 0), (0, 3))));
        assert_eq!(t.find(&Find { back: true, case: true, ..q.clone() }, (1, 0)), Some(((0, 0), (0, 3))));
        t = Text::new("void f(void)\n{\nif (a)\nb();\n  while (1) {\nc();\n}\n}");
        t.reindent();
        assert_eq!(t.all(), "void f(void)\n{\n\tif (a)\n\t\tb();\n\twhile (1) {\n\t\tc();\n\t}\n}");
        assert_eq!(t.vis((3, 2)), 8);
        assert_eq!(t.from_vis(3, 8.4), (3, 2));
    }
}
