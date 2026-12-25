//! Đọc resource của file PE 32-bit: icon, bitmap, RTF, form Delphi.
use anyhow::{bail, Context, Result};

fn u16at(b: &[u8], o: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(b.get(o..o + 2).context("PE cụt")?.try_into()?) as usize)
}
fn u32at(b: &[u8], o: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(b.get(o..o + 4).context("PE cụt")?.try_into()?) as usize)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Name {
    Id(usize),
    Str(String),
}
pub struct Res {
    pub kind: Name,
    pub name: Name,
    pub data: Vec<u8>,
}

struct Dir<'a> {
    b: &'a [u8],
    base: usize,
}
impl Dir<'_> {
    fn list(&self, off: usize) -> Result<Vec<(Name, usize)>> {
        let o = self.base + off;
        let n = u16at(self.b, o + 12)? + u16at(self.b, o + 14)?;
        (0..n)
            .map(|i| {
                let e = o + 16 + 8 * i;
                let (id, to) = (u32at(self.b, e)?, u32at(self.b, e + 4)?);
                let name = if id >> 31 == 1 {
                    let s = self.base + (id & 0x7fff_ffff);
                    let len = u16at(self.b, s)?;
                    let w: Vec<u16> = (0..len).map(|k| u16at(self.b, s + 2 + 2 * k).map(|v| v as u16)).collect::<Result<_>>()?;
                    Name::Str(String::from_utf16_lossy(&w))
                } else {
                    Name::Id(id)
                };
                Ok((name, to))
            })
            .collect()
    }
}

pub fn resources(b: &[u8]) -> Result<Vec<Res>> {
    let pe = u32at(b, 0x3c)?;
    if b.get(pe..pe + 4) != Some(b"PE\0\0") {
        bail!("không phải file exe");
    }
    let (nsec, optsz) = (u16at(b, pe + 6)?, u16at(b, pe + 20)?);
    let opt = pe + 24;
    let dirs = if u16at(b, opt)? == 0x20b { opt + 112 } else { opt + 96 };
    let rva = u32at(b, dirs + 16)?;
    let mut secs = vec![];
    for i in 0..nsec {
        let s = opt + optsz + 40 * i;
        secs.push((u32at(b, s + 12)?, u32at(b, s + 8)?.max(u32at(b, s + 16)?), u32at(b, s + 20)?));
    }
    let off = |r: usize| secs.iter().find(|s| r >= s.0 && r < s.0 + s.1).map(|s| r - s.0 + s.2).context("RVA ngoài file");
    let d = Dir { b, base: off(rva)? };
    let mut out = vec![];
    for (kind, t) in d.list(0)? {
        for (name, n) in d.list(t & 0x7fff_ffff)? {
            for (_, l) in d.list(n & 0x7fff_ffff)? {
                let e = d.base + l;
                let (at, size) = (off(u32at(b, e)?)?, u32at(b, e + 4)?);
                out.push(Res { kind: kind.clone(), name: name.clone(), data: b.get(at..at + size).context("resource cụt")?.to_vec() });
            }
        }
    }
    Ok(out)
}

/// Bitmap trong resource thiếu 14 byte đầu file .bmp.
pub fn dib_to_bmp(d: &[u8]) -> Result<Vec<u8>> {
    let (hdr, bpp, used) = (u32at(d, 0)?, u16at(d, 14)?, u32at(d, 32)?);
    let colors = if bpp > 8 { 0 } else if used == 0 { 1 << bpp } else { used };
    let mut o = b"BM".to_vec();
    o.extend((d.len() as u32 + 14).to_le_bytes());
    o.extend([0; 4]);
    o.extend((14 + hdr as u32 + 4 * colors as u32).to_le_bytes());
    o.extend(d);
    Ok(o)
}

/// Mỗi kích thước trong nhóm icon thành một file .ico một ảnh, lấy bản nhiều màu nhất.
pub fn icons(res: &[Res], group: &Name) -> Result<Vec<(u32, Vec<u8>)>> {
    let g = res.iter().find(|r| r.kind == Name::Id(14) && r.name == *group).context("không có nhóm icon")?;
    let mut best: std::collections::BTreeMap<u32, (usize, Vec<u8>)> = Default::default();
    for i in 0..u16at(&g.data, 4)? {
        let e = g.data.get(6 + 14 * i..20 + 14 * i).context("nhóm icon cụt")?;
        let w = if e[0] == 0 { 256 } else { e[0] as u32 };
        let bpp = u16at(e, 6)?;
        let Some(img) = res.iter().find(|r| r.kind == Name::Id(3) && r.name == Name::Id(u16::from_le_bytes([e[12], e[13]]) as usize)) else { continue };
        if best.get(&w).is_some_and(|b| b.0 >= bpp) {
            continue;
        }
        let mut f = vec![0, 0, 1, 0, 1, 0];
        f.extend(&e[..8]);
        f.extend((img.data.len() as u32).to_le_bytes());
        f.extend(22u32.to_le_bytes());
        f.extend(&img.data);
        best.insert(w, (bpp, f));
    }
    Ok(best.into_iter().map(|(w, (_, f))| (w, f)).collect())
}

/// Tìm Glyph.Data / Picture.Data trong form Delphi nhị phân: trả về (tên control, dữ liệu BMP).
pub fn dfm_glyphs(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut p = Dfm { b, o: 4, out: vec![] };
    let _ = p.object();
    p.out
}

struct Dfm<'a> {
    b: &'a [u8],
    o: usize,
    out: Vec<(String, Vec<u8>)>,
}
impl<'a> Dfm<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let r = self.b.get(self.o..self.o + n).context("DFM cụt")?;
        self.o += n;
        Ok(r)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn len32(&mut self) -> Result<usize> {
        let v = u32at(self.b, self.o)?;
        self.o += 4;
        Ok(v)
    }
    fn str(&mut self) -> Result<String> {
        let n = self.byte()? as usize;
        Ok(self.take(n)?.iter().map(|&c| c as char).collect())
    }
    fn peek(&self) -> Result<u8> {
        self.b.get(self.o).copied().context("DFM cụt")
    }
    fn props(&mut self, owner: Option<&str>) -> Result<()> {
        while self.peek()? != 0 {
            let k = self.str()?;
            let v = self.value()?;
            if let (Some(n), Some(v), true) = (owner, v, k == "Glyph.Data" || k == "Picture.Data") {
                if let Some(i) = v.windows(2).take(16).position(|w| w == b"BM") {
                    self.out.push((n.into(), v[i..].to_vec()));
                }
            }
        }
        self.o += 1;
        Ok(())
    }
    fn value(&mut self) -> Result<Option<&'a [u8]>> {
        let n = match self.byte()? {
            0 | 8 | 9 | 13 => 0,
            1 => {
                while self.peek()? != 0 {
                    self.value()?;
                }
                1
            }
            2 => 1,
            3 => 2,
            4 => 4,
            5 => 10,
            6 | 7 => self.byte()? as usize,
            10 => {
                let n = self.len32()?;
                return self.take(n).map(Some);
            }
            11 => {
                while !self.str()?.is_empty() {}
                0
            }
            12 => self.len32()?,
            14 => {
                while self.peek()? != 0 {
                    if matches!(self.peek()?, 2..=4) {
                        self.value()?;
                    }
                    self.o += 1;
                    self.props(None)?;
                }
                1
            }
            18 => 2 * self.len32()?,
            t => bail!("DFM kiểu {t}"),
        };
        self.take(n)?;
        Ok(None)
    }
    fn object(&mut self) -> Result<()> {
        if self.peek()? & 0xf0 == 0xf0 && self.byte()? & 2 != 0 {
            self.value()?;
        }
        self.str()?;
        let name = self.str()?;
        self.props(Some(&name))?;
        while self.peek()? != 0 {
            self.object()?;
        }
        self.o += 1;
        Ok(())
    }
}

/// RTF thành chữ thường.
pub fn rtf_text(b: &[u8]) -> String {
    let (mut out, mut i, mut skip) = (vec![], 0, 0usize);
    let mut depth = 0usize;
    while i < b.len() {
        match b[i] {
            b'{' => {
                depth += 1;
                let head = &b[i + 1..(i + 12).min(b.len())];
                if skip == 0 && [&b"\\*"[..], b"\\fonttbl", b"\\colortbl", b"\\stylesheet", b"\\info", b"\\pict"].iter().any(|k| head.starts_with(k)) {
                    skip = depth;
                }
            }
            b'}' => {
                if skip == depth {
                    skip = 0;
                }
                depth = depth.saturating_sub(1);
            }
            b'\\' => {
                let rest = &b[i + 1..];
                if rest.first() == Some(&b'\'') {
                    if let (0, Some(v)) = (skip, rest.get(1..3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())) {
                        out.push(v);
                    }
                    i += 4;
                    continue;
                }
                let w = rest.iter().take_while(|c| c.is_ascii_alphabetic()).count();
                if w == 0 {
                    if skip == 0 && matches!(rest.first(), Some(b'\\' | b'{' | b'}')) {
                        out.push(rest[0]);
                    }
                    i += 2;
                    continue;
                }
                let n = rest[w..].iter().take_while(|c| c.is_ascii_digit() || **c == b'-').count();
                if skip == 0 {
                    match &rest[..w] {
                        b"par" | b"line" => out.push(b'\n'),
                        b"tab" => out.push(b' '),
                        _ => {}
                    }
                }
                i += 1 + w + n + usize::from(rest.get(w + n) == Some(&b' '));
                continue;
            }
            b'\r' | b'\n' | 0 => {}
            c if skip == 0 => out.push(c),
            _ => {}
        }
        i += 1;
    }
    out.iter().map(|&c| match c {
        0x91 | 0x92 => '\'',
        0x93 | 0x94 => '"',
        0x96 | 0x97 => '-',
        0xb7 => '•',
        c => c as char,
    }).collect::<String>().trim_start().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rtf() {
        assert_eq!(rtf_text(br"{\rtf1{\fonttbl{\f0 Arial;}}\b Hello\par x\'e9\{\par}"), "Hello\nxé{\n");
    }
    #[test]
    fn dib_header_offset() {
        let mut d = vec![0u8; 40];
        d[0] = 40;
        d[14] = 4;
        let b = dib_to_bmp(&d).unwrap();
        assert_eq!(&b[..2], b"BM");
        assert_eq!(u32::from_le_bytes(b[10..14].try_into().unwrap()), 14 + 40 + 64);
    }
}
