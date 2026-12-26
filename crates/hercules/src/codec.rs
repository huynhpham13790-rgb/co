//! Cú pháp chuỗi gửi (macro/HEX) và cách hiện dữ liệu của cửa sổ terminal. Hành vi đo từ bản 3.2.8.

const NAMES: [&str; 32] = [
    "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "HT", "LF", "VT", "FF", "CR", "SO", "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN",
    "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US",
];

pub const MACRO_HELP: &str = "Use ASCII directly, to transmit chars \"#\",\"$\" and \"<\" you have to double them (to transmit \"T#B\" insert \"T##B\" e.g.) With checked \"HEX\" you can insert \"48 65 79 20 59 6F 75\" or without spaces \"48657920596F75\" to transmit \"Hey You\". You can also send HEXa characters with \"$\" prefix (\"Hey Y$6Fu\" e.g.) or DECIMAL numbers with \"#\" prefix (\"Hey Y#111u\" e.g.) Special ASCII sequences you can send as <LF>, <NUL>, <Xon>, and that's continue...";

/// (tiêu đề, nội dung) của hộp báo lỗi.
#[derive(Debug, PartialEq)]
pub struct Bad(pub &'static str, pub String);

pub fn parse_macro(s: &str) -> Result<Vec<u8>, Bad> {
    let bad = || Bad("Macro string format error", MACRO_HELP.into());
    let c: Vec<char> = s.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            m @ ('#' | '$' | '<') if c.get(i + 1) == Some(&m) => {
                out.push(m as u8);
                i += 2;
            }
            '#' => {
                let d: String = c[i + 1..].iter().take(3).collect();
                if d.len() != 3 || !d.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(bad());
                }
                let v: u32 = d.parse().unwrap();
                out.push(u8::try_from(v).map_err(|_| Bad("Send", format!("Decimal number {v} not valid value ASCII char!")))?);
                i += 4;
            }
            '$' => {
                let d: String = c[i + 1..].iter().take(2).collect();
                if d.len() != 2 || !d.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(bad());
                }
                out.push(u8::from_str_radix(&d, 16).unwrap());
                i += 3;
            }
            '<' => {
                let end = c[i..].iter().position(|&x| x == '>').ok_or_else(bad)?;
                let name: String = c[i + 1..i + end].iter().collect();
                let up = name.to_uppercase();
                let v = match up.as_str() {
                    "XON" => 0x11,
                    "XOFF" => 0x13,
                    n => NAMES.iter().position(|x| *x == n).ok_or_else(|| Bad("Send", format!("ASCII name <{name}> not exists!")))? as u8,
                };
                out.push(v);
                i += end + 1;
            }
            ch => {
                out.push(to_ansi(ch));
                i += 1;
            }
        }
    }
    Ok(out)
}

pub fn parse_hex(s: &str) -> Result<Vec<u8>, Bad> {
    let bad = || Bad("Hexadecimal data format error", MACRO_HELP.into());
    let d: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if d.len() % 2 != 0 || !d.iter().all(u8::is_ascii_hexdigit) {
        return Err(bad());
    }
    Ok(d.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap()).collect())
}

/// Một ký tự thành byte ANSI (Windows-1252); ngoài bảng mã thì thành '?'.
pub fn to_ansi(ch: char) -> u8 {
    match ch as u32 {
        v @ 0..=0x7f | v @ 0xa0..=0xff => v as u8,
        v => C1.iter().position(|&x| x as u32 == v).map(|i| 0x80 + i as u8).unwrap_or(b'?'),
    }
}
const C1: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š',
    '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];
fn from_ansi(b: u8) -> char {
    if (0x80..0xa0).contains(&b) { C1[b as usize - 0x80] } else { b as char }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Special {
    Names,
    Dots,
    Hex,
    Dec,
    Text,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Eol {
    CrLf,
    Lf,
    Cr,
}
impl Eol {
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Eol::CrLf => b"\r\n",
            Eol::Lf => b"\n",
            Eol::Cr => b"\r",
        }
    }
}

/// Tùy chọn của một cửa sổ terminal (menu chuột phải).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Opt {
    pub hex: bool,
    pub crlf: bool,
    pub echo: bool,
    pub nvt: bool,
    pub wrap: bool,
    pub special: Special,
    pub eol: Eol,
    pub double_ff: bool,
    pub log_over: bool,
}
impl Default for Opt {
    fn default() -> Self {
        Opt { hex: false, crlf: true, echo: false, nvt: true, wrap: true, special: Special::Text, eol: Eol::CrLf, double_ff: false, log_over: true }
    }
}

/// Mẩu chữ để hiện: Text in màu thường, Ctrl in màu xám, Back là xóa lùi một ký tự.
#[derive(Debug, PartialEq, Clone)]
pub enum Piece {
    Text(String),
    Ctrl(String),
    Back,
}

fn put(out: &mut Vec<Piece>, s: &str, ctrl: bool) {
    match (out.last_mut(), ctrl) {
        (Some(Piece::Text(p)), false) | (Some(Piece::Ctrl(p)), true) => p.push_str(s),
        _ => out.push(if ctrl { Piece::Ctrl(s.into()) } else { Piece::Text(s.into()) }),
    }
}

pub fn render(data: &[u8], o: &Opt) -> Vec<Piece> {
    let mut out = vec![];
    for &b in data {
        let ctrl = b < 32;
        if o.special == Special::Text {
            match b {
                b'\n' if o.crlf => put(&mut out, "\n", false),
                b'\r' if !o.crlf => put(&mut out, "\n", false),
                8 => out.push(Piece::Back),
                0..=31 | 127 => {}
                b => put(&mut out, &from_ansi(b).to_string(), false),
            }
        } else if o.hex && !ctrl {
            put(&mut out, &format!("{{{b:02X}}}"), false);
        } else if !ctrl {
            put(&mut out, &from_ansi(b).to_string(), false);
        } else {
            match o.special {
                Special::Names => put(&mut out, &format!("#{}", NAMES[b as usize]), true),
                Special::Dots => put(&mut out, ".", false),
                Special::Dec => put(&mut out, &format!("{{{b}}}"), true),
                _ => put(&mut out, &format!("{{{b:02X}}}"), true),
            }
        }
    }
    out
}

/// Chữ dán từ clipboard thành byte gửi đi: xuống dòng là CR LF, tối đa 1024 byte.
pub fn pasted(t: &str) -> Vec<u8> {
    t.replace("\r\n", "\n").replace('\n', "\r\n").chars().map(to_ansi).take(1024).collect()
}

/// Nhân đôi byte FF khi bật Double "FF".
pub fn double_ff(d: &[u8], on: bool) -> Vec<u8> {
    d.iter().flat_map(|&b| std::iter::repeat_n(b, 1 + (on && b == 0xff) as usize)).collect()
}

/// Cắt phần cũ khi cửa sổ dài quá kb x 1000 ký tự: bỏ nửa đầu và ghi một dòng báo lên trên cùng.
pub fn trim<C: Copy>(runs: &mut Vec<(String, C)>, kb: usize) {
    // bản gốc đếm mỗi lần xuống dòng là hai ký tự
    let w = |c: char| 1 + (c == '\n') as usize;
    let total: usize = runs.iter().flat_map(|r| r.0.chars()).map(w).sum();
    if total <= kb * 1000 {
        return;
    }
    let step = (kb / 2 * 1000).max(500);
    let mut cut = step * (total - kb * 1000).div_ceil(step);
    while cut > 0 && !runs.is_empty() {
        let t = &mut runs[0].0;
        let mut at = 0;
        for c in t.chars() {
            if cut == 0 {
                break;
            }
            cut = cut.saturating_sub(w(c));
            at += c.len_utf8();
        }
        t.drain(..at);
        if t.is_empty() {
            runs.remove(0);
        }
    }
    if let Some(&(_, col)) = runs.first() {
        runs.insert(0, ("The oldest data was removed. Continue...\n".into(), col));
    }
}

/// Khung Cursor decode: ký tự ngay trước con trỏ, dạng hex và thập phân.
pub fn decode_before(text: &str, caret: usize) -> Option<(String, String)> {
    let b = to_ansi(text.chars().nth(caret.checked_sub(1)?)?);
    Some((format!("{b:02X}"), b.to_string()))
}

fn crc16(d: &[u8]) -> u16 {
    d.iter().fold(0, |c, &b| (0..8).fold(c ^ ((b as u16) << 8), |c, _| if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 }))
}

/// Cỡ file thử của Test File Generator.
pub const TEST_SIZE: usize = 0x418000;

/// File thử: các mẫu 16 byte gồm dấu #, 13 byte ngẫu nhiên và CRC-16.
pub fn test_file(mut seed: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(TEST_SIZE);
    while out.len() < TEST_SIZE {
        let at = out.len();
        out.push(b'#');
        for _ in 0..13 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            out.push((seed >> 40) as u8);
        }
        let crc = crc16(&out[at..]);
        out.extend(crc.to_be_bytes());
    }
    out
}

/// Đếm mẫu của file thử trong luồng nhận (nút Received test data).
#[derive(Default)]
pub struct TestData {
    pub bytes: usize,
    pub good: usize,
    pub bad_crc: usize,
    /// Số byte phải bỏ qua khi tìm đầu mẫu.
    pub lost: usize,
    buf: Vec<u8>,
    ff: bool,
}
impl TestData {
    /// raw: không coi FF FF là một byte FF.
    pub fn feed(&mut self, d: &[u8], raw: bool) {
        for &b in d {
            if b == 0xff && !raw && !self.buf.is_empty() && !std::mem::replace(&mut self.ff, true) {
                continue;
            }
            self.ff = false;
            self.bytes += 1;
            if self.buf.is_empty() && b != b'#' {
                self.lost += 1;
                continue;
            }
            self.buf.push(b);
            if self.buf.len() == 16 {
                let ok = crc16(&self.buf[..14]).to_be_bytes() == self.buf[14..];
                *(if ok { &mut self.good } else { &mut self.bad_crc }) += 1;
                self.buf.clear();
            }
        }
    }
}

/// Lọc lệnh NVT (IAC = FF ...) khỏi luồng nhận khi bật NVT; FF FF là byte FF thật.
#[derive(Default)]
pub struct Nvt {
    state: u8,
}
impl Nvt {
    pub fn feed(&mut self, data: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        for &b in data {
            self.state = match (self.state, b) {
                (0, 0xff) => 1,
                (0, _) => {
                    out.push(b);
                    0
                }
                (1, 0xff) => {
                    out.push(b);
                    0
                }
                (1, 0xfa) => 3,
                (1, 0xfb..=0xfe) => 2,
                (1 | 2, _) => 0,
                (3, 0xff) => 4,
                (4, 0xf0) => 0,
                (4, _) => 3,
                (s, _) => s,
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Các byte dưới đây là byte thật bản gốc 3.2.8 gửi ra khi gõ cùng chuỗi.
    #[test]
    fn macros_match_original() {
        assert_eq!(parse_macro("abc$0D$0A").unwrap(), b"abc\r\n");
        assert_eq!(parse_macro("x#013#010y").unwrap(), b"x\r\ny");
        assert_eq!(parse_macro("a<CR><LF>b").unwrap(), b"a\r\nb");
        assert_eq!(parse_macro("sv\\$41").unwrap(), b"sv\\A");
        assert_eq!(parse_macro("T##B<<$$").unwrap(), b"T#B<$");
        assert_eq!(parse_macro("z%0A#0D$$1").unwrap_err().0, "Macro string format error");
        assert_eq!(parse_macro("#300").unwrap_err().1, "Decimal number 300 not valid value ASCII char!");
        assert_eq!(parse_macro("<foo>").unwrap_err().1, "ASCII name <foo> not exists!");
        assert_eq!(parse_macro("<Xon>").unwrap(), [0x11]);
    }
    #[test]
    fn hex() {
        assert_eq!(parse_hex("48 65 7920").unwrap(), b"Hey ");
        assert!(parse_hex("41 4").is_err());
    }
    fn txt(d: &[u8], o: &Opt) -> String {
        let mut s = String::new();
        for p in render(d, o) {
            match p {
                Piece::Text(t) | Piece::Ctrl(t) => s.push_str(&t),
                Piece::Back => {
                    s.pop();
                }
            }
        }
        s
    }
    #[test]
    fn terminal_matches_original() {
        let d = b"A\rB\nC\r\nD\n\rE\tF\x08G|\r\n";
        let mut o = Opt::default();
        assert_eq!(txt(d, &o), "AB\nC\nD\nEG|\n");
        o.crlf = false;
        assert_eq!(txt(d, &o), "A\nBC\nD\nEG|\n");
        let t = b"T5\r\n\x01\x00A\n";
        o.special = Special::Names;
        assert_eq!(txt(t, &o), "T5#CR#LF#SOH#NULA#LF");
        o.special = Special::Hex;
        assert_eq!(txt(t, &o), "T5{0D}{0A}{01}{00}A{0A}");
        o.special = Special::Dec;
        assert_eq!(txt(t, &o), "T5{13}{10}{1}{0}A{10}");
        o.hex = true;
        assert_eq!(txt(b"A\n", &o), "{41}{10}");
    }
    #[test]
    fn nvt_filter() {
        let mut n = Nvt::default();
        assert_eq!(n.feed(b"a\xff\xf1b\xff\xfa\x2c\x32\xff\xf0c\xff\xfd"), b"abc");
        assert_eq!(n.feed(b"\x01d\xff\xff"), b"d\xff");
    }

    #[test]
    fn paste_is_crlf_and_1024_bytes() {
        assert_eq!(pasted("a\nb\r\nc€"), b"a\r\nb\r\nc\x80");
        let v = pasted(&"\n".repeat(2000));
        assert_eq!((v.len(), &v[..4]), (1024, &b"\r\n\r\n"[..]));
        assert_eq!((double_ff(&[1, 255], true), double_ff(&[255], false)), (vec![1, 255, 255], vec![255]));
    }

    #[test]
    fn trim_drops_oldest_half() {
        let mut v = vec![("a".repeat(1500), 1), ("b".repeat(3500), 2)];
        trim(&mut v, 5);
        assert_eq!(v.len(), 2, "đúng 5000 ký tự thì chưa cắt");
        v[1].0.push('c');
        trim(&mut v, 5);
        // 5 kB: bỏ 5/2 = 2 nghìn ký tự đầu, phần còn lại giữ màu
        assert_eq!(v[0], ("The oldest data was removed. Continue...\n".into(), 2));
        assert_eq!((v.len(), v[1].0.len(), v[1].1), (2, 3001, 2));

        let mut v = vec![("é\n".repeat(100_000), 0)];
        trim(&mut v, 1);
        assert!(v[1].0.chars().count() < 1000);
    }

    #[test]
    fn cursor_decode() {
        assert_eq!(decode_before("aé€", 0), None);
        assert_eq!(decode_before("aé€", 1), Some(("61".into(), "97".into())));
        assert_eq!(decode_before("aé€", 3), Some(("80".into(), "128".into())));
        assert_eq!(decode_before("a", 2), None);
    }

    #[test]
    fn test_data_patterns() {
        assert_eq!(crc16(b"123456789"), 0x31c3);
        let f = test_file(7);
        assert_eq!(f.len(), TEST_SIZE);
        let mut t = TestData::default();
        f.chunks(1000).for_each(|c| t.feed(c, true));
        assert_eq!((t.bytes, t.good, t.bad_crc, t.lost), (TEST_SIZE, TEST_SIZE / 16, 0, 0));
        // đường truyền có NVT: FF gửi thành FF FF
        let mut t = TestData::default();
        t.feed(b"xy", false);
        double_ff(&f[..4096], true).chunks(7).for_each(|c| t.feed(c, false));
        let mut bad = f[..16].to_vec();
        bad[3] ^= 1;
        t.feed(&double_ff(&bad, true), false);
        assert_eq!((t.good, t.bad_crc, t.lost), (256, 1, 2));
    }
}
