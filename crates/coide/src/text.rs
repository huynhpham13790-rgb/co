//! Bộ đệm văn bản của editor: sửa, hoàn tác, tìm kiếm, thụt dòng.
pub type Pos = (usize, usize);

/// Một lần sửa làm đổi số dòng hoặc đổi chỗ dòng, để breakpoint và dấu lỗi chạy theo code.
#[derive(Clone, Copy, Debug)]
pub struct Edit {
    a: Pos,
    b: Pos,
    end: Pos,
    /// Trước a chỉ có khoảng trắng còn sau b có chữ: phần chữ của dòng đi theo b.
    lead: bool,
    /// Các dòng a..=b xoay xuống (1) hay lên (-1) một dòng.
    rot: i8,
}
impl Edit {
    /// Dòng l nay nằm ở đâu; None nếu nó đã bị xóa.
    pub fn line(&self, l: usize) -> Option<usize> {
        let (a, b, e) = (self.a, self.b, self.end);
        if l < a.0 {
            return Some(l);
        }
        if l > b.0 {
            return Some(l - b.0 + e.0);
        }
        match self.rot {
            1 => return Some(if l == b.0 { a.0 } else { l + 1 }),
            -1 => return Some(if l == a.0 { b.0 } else { l - 1 }),
            _ => {}
        }
        let gone = e == a && a.1 == 0;
        match () {
            _ if e.0 == b.0 => Some(l),
            _ if a.0 == b.0 => Some(if self.lead { e.0 } else { a.0 }),
            _ if l == b.0 && (self.lead || !gone) => Some(e.0),
            _ if gone => None,
            _ => (l <= e.0).then_some(l),
        }
    }
}

#[derive(Clone)]
struct Op {
    at: Pos,
    old: String,
    new: String,
    cur: Pos,
    group: u32,
    rot: i8,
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
    /// Các lần sửa chưa ai lấy đi bằng take_edits.
    edits: Vec<Edit>,
    /// Độ rộng tab và "Insert spaces for tabs" trong Preferences.
    pub tab: usize,
    pub soft: bool,
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Text {
    pub fn new(s: &str) -> Self {
        let crlf = s.contains("\r\n");
        let lines = s.split('\n').map(|l| l.trim_end_matches('\r').chars().collect()).collect();
        Text { lines, cur: (0, 0), sel: (0, 0), undo: vec![], redo: vec![], group: 0, saved: Some(0), rev: 0, crlf, edits: vec![], tab: 4, soft: false }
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
    pub fn take_edits(&mut self) -> Vec<Edit> {
        std::mem::take(&mut self.edits)
    }
    /// Nạp nội dung mới từ đĩa thành một lần sửa, Undo quay lại được.
    pub fn reload(&mut self, s: &str) {
        let new = Text::new(s);
        let same = |x: &mut dyn Iterator<Item = (&Vec<char>, &Vec<char>)>| x.take_while(|(a, b)| a == b).count();
        let (n, m) = (self.lines.len(), new.lines.len());
        let a = same(&mut self.lines.iter().zip(&new.lines));
        let z = same(&mut self.lines[a..].iter().rev().zip(new.lines[a..].iter().rev()));
        let cur = self.cur;
        // chỉ thêm hoặc chỉ bớt dòng thì sửa đúng ranh giới dòng, để breakpoint ở dòng cũ đi theo dòng đó
        let (p, q, r) = if n - z > a && m - z > a {
            ((a, 0), (n - z - 1, self.lines[n - z - 1].len()), (m - z - 1, new.lines[m - z - 1].len()))
        } else if z > 0 {
            ((a, 0), (n - z, 0), (m - z, 0))
        } else {
            ((a - 1, self.lines[a - 1].len()), (n - 1, self.lines[n - 1].len()), (m - 1, new.lines[m - 1].len()))
        };
        self.end_group();
        self.replace(p, q, &new.slice(p, r));
        self.cur = self.clamp(cur);
        self.sel = self.cur;
        self.crlf = new.crlf;
        self.mark_saved();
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
    fn raw(&mut self, a: Pos, b: Pos, s: &str, rot: i8) -> Pos {
        let e = end(a, s);
        if a.0 != b.0 || e.0 != a.0 {
            let blank = |v: &[char]| v.iter().all(|c| c.is_whitespace());
            let lead = blank(&self.lines[a.0][..a.1]) && !blank(&self.lines[b.0][b.1..]);
            self.edits.push(Edit { a, b, end: e, lead, rot });
        }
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
        self.replace_rot(a, b, s, 0)
    }
    fn replace_rot(&mut self, a: Pos, b: Pos, s: &str, rot: i8) -> Pos {
        if a == b && s.is_empty() {
            (self.cur, self.sel) = (a, a);
            return a;
        }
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
            self.undo.push(Op { at: a, old, new: s.clone(), cur: self.cur, group: self.group, rot });
        }
        let e = self.raw(a, b, &s, rot);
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
            self.raw(o.at, end(o.at, &o.new), &o.old, -o.rot);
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
            self.cur = self.raw(o.at, end(o.at, &o.old), &o.new, o.rot);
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
        self.lines[p.0][..p.1].iter().fold(0, |c, &ch| if ch == '\t' { (c / self.tab + 1) * self.tab } else { c + 1 })
    }
    /// Ký tự gần cột hiển thị nhất.
    pub fn from_vis(&self, line: usize, x: f32) -> Pos {
        let mut c = 0;
        for (i, &ch) in self.lines[line].iter().enumerate() {
            let n = if ch == '\t' { (c / self.tab + 1) * self.tab } else { c + 1 };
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
            let step = if ind.contains(' ') && !ind.contains('\t') { " ".repeat(self.tab) } else { self.step() };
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
    /// Một cấp thụt: theo Preferences, không thì theo kiểu file đang dùng.
    fn step(&self) -> String {
        let n = |p: &str| self.lines.iter().filter(|l| l.iter().take(p.len()).copied().eq(p.chars())).count();
        if self.soft || n("    ") > n("\t") { " ".repeat(self.tab) } else { "\t".into() }
    }
    /// Dòng cuối của vùng chọn; vùng dừng ở đầu dòng thì không tính dòng đó.
    fn last(&self) -> usize {
        let (a, b) = self.range();
        if b.1 == 0 && b.0 > a.0 { b.0 - 1 } else { b.0 }
    }
    pub fn tab(&mut self, back: bool) {
        let (a, b) = self.range();
        if a.0 == b.0 && !back {
            let n = self.tab - self.vis(a) % self.tab;
            return self.insert(&if self.soft { " ".repeat(n) } else { "\t".into() });
        }
        let (last, was) = (self.last(), (self.cur, self.sel));
        let step = if self.soft { " ".repeat(self.tab) } else { "\t".into() };
        let mut cut = 0;
        self.grouped(|t| {
            for l in a.0..=last {
                if !back {
                    t.replace((l, 0), (l, 0), &step);
                } else {
                    let n = if t.lines[l].first() == Some(&'\t') { 1 } else { t.lines[l].iter().take(t.tab).take_while(|c| **c == ' ').count() };
                    t.replace((l, 0), (l, n), "");
                    cut = n;
                }
            }
        });
        if a.0 != b.0 {
            self.sel = (a.0, 0);
            self.cur = if last < b.0 { (b.0, 0) } else { (b.0, self.lines[b.0].len()) };
        } else {
            let mv = |p: Pos| (p.0, p.1.saturating_sub(cut));
            (self.cur, self.sel) = (mv(was.0), mv(was.1));
        }
    }
    /// Ctrl+/ : thêm hoặc bỏ // ở các dòng đang chọn.
    pub fn comment(&mut self) {
        let (a, last, some) = (self.range().0, self.last(), self.has_sel());
        let on = (a.0..=last).all(|l| self.lines[l].iter().collect::<String>().trim_start().starts_with("//"));
        let mv = |t: &Self, p: Pos| match () {
            _ if !(a.0..=last).contains(&p.0) => p,
            _ if !on => (p.0, if p.1 > 0 || !some { p.1 + 2 } else { 0 }),
            _ => {
                let i = t.lines[p.0].iter().position(|c| *c == '/').unwrap_or(0);
                (p.0, if p.1 > i { (p.1 - 1).max(i + 1) - 1 } else { p.1 })
            }
        };
        let (cur, sel) = (mv(self, self.cur), mv(self, self.sel));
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
        self.replace_rot((s, 0), (e, self.lines[e].len()), &v.join("\n"), if down { 1 } else { -1 });
        let mv = |p: Pos| (if down { p.0 + 1 } else { p.0 - 1 }, p.1);
        (self.cur, self.sel) = (mv(cur), mv(sel));
        self.end_group();
    }
    /// Ctrl+Alt+Up / Ctrl+Alt+Down: chép các dòng đang chọn, con trỏ ở bản trên hoặc bản dưới.
    pub fn copy_lines(&mut self, down: bool) {
        let (a, l) = (self.range().0.0, self.last());
        let (cur, sel, e) = (self.cur, self.sel, (l, self.lines[l].len()));
        let s = self.slice((a, 0), e);
        self.end_group();
        self.replace(e, e, &("\n".to_string() + &s));
        let mv = |p: Pos| (if down { p.0 + l + 1 - a } else { p.0 }, p.1);
        (self.cur, self.sel) = (self.clamp(mv(cur)), self.clamp(mv(sel)));
        self.end_group();
    }
    /// Ctrl+Shift+Enter: thêm dòng trống phía trên.
    pub fn line_above(&mut self) {
        let l = self.cur.0;
        let ind = self.indent_of(l);
        self.end_group();
        self.replace((l, 0), (l, 0), &(ind.clone() + "\n"));
        self.cur = (l, ind.chars().count());
        self.sel = self.cur;
        self.end_group();
    }
    /// Ctrl+Shift+X / Ctrl+Shift+Y.
    pub fn change_case(&mut self, up: bool) {
        let (a, b) = self.range();
        let s = self.slice(a, b);
        let new = if up { s.to_uppercase() } else { s.to_lowercase() };
        if new != s {
            self.end_group();
            self.replace(a, b, &new);
            self.sel = a;
            self.end_group();
        }
    }
    /// Ctrl+Shift+/ : bọc vùng chọn trong chú thích khối.
    pub fn block_comment(&mut self) {
        if self.has_sel() {
            let (a, _) = self.range();
            let s = self.selected();
            self.end_group();
            self.insert(&format!("/*{s}*/"));
            self.sel = a;
            self.end_group();
        }
    }
    /// Ctrl+Shift+\ : bỏ chú thích khối bao quanh con trỏ.
    pub fn uncomment_block(&mut self) {
        let q = |s: &str, back| Find { what: s.into(), back, case: true, ..Default::default() };
        let (a, b) = self.range();
        let from = self.clamp((a.0, a.1 + 2));
        let Some((o, _)) = self.find(&q("/*", true), from) else { return };
        let Some((c, _)) = self.find(&q("*/", false), (o.0, o.1 + 2)) else { return };
        if (c.0, c.1 + 2) < b {
            return;
        }
        let del = |p: Pos| {
            let n = |q: Pos, k: usize| if q.0 == p.0 && p.1 > q.1 { k.min(p.1 - q.1) } else { 0 };
            (p.0, p.1 - n(o, 2) - n(c, 2))
        };
        let (cur, sel) = (del(self.cur), del(self.sel));
        self.grouped(|t| {
            t.replace(c, (c.0, c.1 + 2), "");
            t.replace(o, (o.0, o.1 + 2), "");
        });
        (self.cur, self.sel) = (cur, sel);
    }
    /// Ctrl+Shift+P: chỗ của dấu ngoặc đi cặp với dấu đứng sát con trỏ.
    pub fn bracket(&self) -> Option<Pos> {
        let (mut open, mut stack, mut pairs) = (false, vec![], vec![]);
        for (l, s) in self.lines.iter().enumerate() {
            let (t, o) = crate::lex::line(s, open);
            open = o;
            for i in t.iter().filter(|t| t.0 == crate::lex::Tok::Plain).flat_map(|t| t.1..t.2) {
                match s[i] {
                    c @ ('(' | '[' | '{') => stack.push((c, (l, i))),
                    c @ (')' | ']' | '}') => {
                        let want = match c {
                            ')' => '(',
                            ']' => '[',
                            _ => '{',
                        };
                        if let Some(k) = stack.iter().rposition(|x| x.0 == want) {
                            pairs.push((stack[k].1, (l, i)));
                            stack.truncate(k);
                        }
                    }
                    _ => {}
                }
            }
        }
        let peer = |p: Pos| pairs.iter().find_map(|&(a, b)| if a == p { Some(b) } else { (b == p).then_some(a) });
        let (l, c) = self.cur;
        c.checked_sub(1).and_then(|c| peer((l, c))).map(|p| (p.0, p.1 + 1)).or_else(|| peer((l, c)))
    }
    /// Alt+/ : những từ khác trong file có cùng phần đầu, gần con trỏ trước.
    pub fn words_like(&self, a: Pos) -> Vec<String> {
        let head = &self.lines[a.0][a.1..self.cur.1];
        let mut v: Vec<(bool, usize, String)> = vec![];
        for (l, s) in self.lines.iter().enumerate() {
            for w in s.split(|c| !word(*c)).filter(|w| w.len() > head.len() && w.starts_with(head)) {
                v.push((l > a.0, l.abs_diff(a.0), w.iter().collect()));
            }
        }
        v.sort_by_key(|x| (x.0, x.1));
        let mut seen = std::collections::HashSet::new();
        v.into_iter().map(|x| x.2).filter(|w| seen.insert(w.clone())).collect()
    }
    /// Thụt lại dòng theo ngoặc nhọn. all = false (Ctrl+I): dòng đang đứng hoặc vùng chọn;
    /// true (Ctrl+Shift+F): vùng chọn, không chọn thì cả file.
    pub fn reindent(&mut self, all: bool) {
        let whole = all && !self.has_sel();
        let (a, b) = if whole { (0, self.lines.len() - 1) } else { (self.range().0.0, self.last()) };
        let step = self.step();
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
            if (a..=b).contains(&l) && !was {
                let text: String = self.lines[l].iter().collect();
                let n = (depth - closing - i32::from(label) + i32::from(hang && !c.starts_with('{'))).max(0) as usize;
                let empty = text.trim().is_empty() && (whole || a != b);
                let want = if c.starts_with('#') || empty { text.trim().to_string() } else { step.repeat(n) + text.trim_start() };
                if want != text {
                    todo.push((l, want));
                }
            }
            depth += c.chars().map(|c| i32::from(c == '{') - i32::from(c == '}')).sum::<i32>();
            // switch: thân thụt thêm một cấp so với case
            hang = ["if", "for", "while", "else"].iter().any(|k| c.starts_with(k)) && !c.ends_with(['{', ';', '}']) && !c.is_empty();
        }
        // con trỏ đứng yên so với chữ, không so với lề
        let mv = |p: Pos| {
            let Some((_, s)) = todo.iter().find(|t| t.0 == p.0) else { return p };
            let (old, new) = (self.indent_of(p.0).chars().count(), s.chars().take_while(|c| *c == ' ' || *c == '\t').count());
            (p.0, if p.1 <= old { if a == b { new } else { p.1.min(new) } } else { p.1 - old + new })
        };
        let (cur, sel) = (mv(self.cur), mv(self.sel));
        self.grouped(|t| {
            for (l, s) in todo {
                let n = t.lines[l].len();
                t.replace((l, 0), (l, n), &s);
            }
        });
        self.cur = self.clamp(cur);
        self.sel = if whole { self.cur } else { self.clamp(sel) };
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
        t.reindent(true);
        assert_eq!(t.all(), "void f(void)\n{\n\tif (a)\n\t\tb();\n\twhile (1) {\n\t\tc();\n\t}\n}");
        assert_eq!(t.vis((3, 2)), 8);
        assert_eq!(t.from_vis(3, 8.4), (3, 2));
    }

    #[test]
    fn indent_one_line_or_all() {
        let src = "void f(void)\n{\nif (a)\n{\nb();\n}\n\n}";
        let mut t = Text::new(src);
        (t.cur, t.sel) = ((4, 2), (4, 2));
        t.reindent(false);
        assert_eq!(t.all(), src.replace("b();", "\t\tb();"));
        assert_eq!(t.cur, (4, 4));
        (t.cur, t.sel) = ((6, 0), (6, 0));
        t.reindent(false);
        assert_eq!(t.cur, (6, 1));
        (t.tab, t.soft) = (2, true);
        t.reindent(true);
        assert_eq!(t.all(), "void f(void)\n{\n  if (a)\n  {\n    b();\n  }\n\n}");
        (t.cur, t.sel) = ((4, 5), (4, 5));
        t.tab(true);
        assert_eq!((t.all().lines().nth(4), t.cur), (Some("  b();"), (4, 3)));
        t.comment();
        assert_eq!(t.cur, (4, 5));
        t.comment();
        assert_eq!((t.all().lines().nth(4), t.cur), (Some("  b();"), (4, 3)));
        (t.cur, t.sel) = ((4, 3), (4, 3));
        t.tab(false);
        assert_eq!(t.all().lines().nth(4), Some("  b ();"));
    }

    #[test]
    fn empty_edit_is_not_a_change() {
        let mut t = Text::new("abc");
        t.insert("");
        t.replace((0, 1), (0, 1), "");
        assert!(!t.dirty() && !t.can_undo() && t.rev == 0);
        t.type_char('x');
        t.undo();
        t.insert("");
        assert!(t.can_redo());
    }

    #[test]
    fn edits_carry_line_marks() {
        let mut t = Text::new("a\nb\n  c\nd\ne");
        let at = |t: &mut Text, l: usize| t.take_edits().iter().try_fold(l, |l, e| e.line(l));
        (t.cur, t.sel) = ((0, 1), (0, 1));
        t.enter();
        assert_eq!(at(&mut t, 2), Some(3));
        t.undo();
        assert_eq!(at(&mut t, 3), Some(2));
        // Enter ở cuối dòng thì dấu ở lại, ở đầu chữ thì dấu đi theo chữ
        (t.cur, t.sel) = ((2, 3), (2, 3));
        t.enter();
        assert_eq!(at(&mut t, 2), Some(2));
        t.undo();
        t.take_edits();
        (t.cur, t.sel) = ((2, 2), (2, 2));
        t.enter();
        assert_eq!(at(&mut t, 2), Some(3));
        t.undo();
        assert_eq!(at(&mut t, 3), Some(2));
        t.delete_line();
        assert_eq!(t.edits[0].line(2), None);
        assert_eq!(at(&mut t, 3), Some(2));
        t.undo();
        t.take_edits();
        t.move_lines(true);
        assert_eq!((t.edits[0].line(2), at(&mut t, 3)), (Some(3), Some(2)));
        t.undo();
        assert_eq!((t.edits[0].line(3), at(&mut t, 2)), (Some(2), Some(3)));
        t.type_char('x');
        assert_eq!(at(&mut t, 2), Some(2));
    }

    #[test]
    fn reload_can_be_undone() {
        let mut t = Text::new("a\nb\nc");
        t.insert("x");
        t.reload("xa\r\nnew\r\nb\r\nc");
        assert_eq!((t.to_file().as_str(), t.dirty()), ("xa\r\nnew\r\nb\r\nc", false));
        assert_eq!(t.take_edits().iter().try_fold(1, |l, e| e.line(l)), Some(2));
        t.undo();
        assert_eq!(t.all(), "xa\nb\nc");
        assert!(t.dirty());
        for s in ["", "\n", "xa\nb", "b\nc", "xa\nb\nc\nd", "q"] {
            t.reload(s);
            assert_eq!(t.all(), s);
        }
    }

    #[test]
    fn eclipse_line_keys() {
        let mut t = Text::new("a(b[1]) /* ) */\nx");
        (t.cur, t.sel) = ((0, 2), (0, 2));
        assert_eq!(t.bracket(), Some((0, 7)));
        (t.cur, t.sel) = ((0, 7), (0, 7));
        assert_eq!(t.bracket(), Some((0, 2)));
        t.copy_lines(true);
        assert_eq!((t.all().as_str(), t.cur), ("a(b[1]) /* ) */\na(b[1]) /* ) */\nx", (1, 7)));
        t.undo();
        t.copy_lines(false);
        assert_eq!(t.cur, (0, 7));
        t.undo();
        (t.cur, t.sel) = ((0, 11), (0, 11));
        t.uncomment_block();
        assert_eq!((t.all().as_str(), t.cur), ("a(b[1])  ) \nx", (0, 9)));
        (t.sel, t.cur) = ((0, 0), (1, 1));
        t.block_comment();
        assert_eq!(t.all(), "/*a(b[1])  ) \nx*/");
        t.change_case(true);
        assert_eq!(t.all(), "/*A(B[1])  ) \nX*/");
        t.change_case(false);
        (t.cur, t.sel) = ((1, 0), (1, 0));
        t.line_above();
        assert_eq!((t.all().as_str(), t.cur), ("/*a(b[1])  ) \n\nx*/", (1, 0)));
        let mut t = Text::new("delay_ms dem\nde\ndelay_us dem");
        (t.cur, t.sel) = ((1, 2), (1, 2));
        assert_eq!(t.words_like((1, 0)), ["delay_ms", "dem", "delay_us"]);
    }
}
