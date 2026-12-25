//! File chương trình: .bin, .hex, .s19/.srec và .elf.
use anyhow::{bail, Context, Result};
use std::path::Path;

/// Các đoạn dữ liệu, xếp theo địa chỉ, không chồng nhau và không dính nhau.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Image {
    pub segs: Vec<(u32, Vec<u8>)>,
}

impl Image {
    pub fn from_segs(mut v: Vec<(u32, Vec<u8>)>) -> Result<Self> {
        v.retain(|s| !s.1.is_empty());
        v.sort_by_key(|s| s.0);
        let mut segs: Vec<(u32, Vec<u8>)> = vec![];
        for (a, d) in v {
            if let Some((pa, pd)) = segs.last_mut() {
                let end = *pa as u64 + pd.len() as u64;
                if (a as u64) < end {
                    bail!("File corrupted. Two or more segments defines the same memory zone.");
                }
                if a as u64 == end {
                    pd.extend(d);
                    continue;
                }
            }
            segs.push((a, d));
        }
        Ok(Image { segs })
    }

    pub fn load(path: &Path, bin_addr: u32) -> Result<Self> {
        let d = std::fs::read(path).context("Can not open the selected file for reading!")?;
        if d.is_empty() {
            bail!("Selected file is empty!");
        }
        let img = match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
            "bin" => Self::from_segs(vec![(bin_addr, d)])?,
            "hex" => Self::from_hex(&String::from_utf8_lossy(&d))?,
            "s19" | "srec" => Self::from_srec(&String::from_utf8_lossy(&d))?,
            "elf" | "axf" | "out" => Self::from_elf(&d)?,
            _ => bail!("This file type is not supported!\n Supported file type are bin, hex, s19 and srec."),
        };
        if img.segs.is_empty() {
            bail!("This file is empty or corrupted!");
        }
        Ok(img)
    }

    pub fn from_hex(s: &str) -> Result<Self> {
        let mut base = 0u32;
        let mut v = vec![];
        for r in ihex::Reader::new(s) {
            match r.context("This file is empty or corrupted!")? {
                ihex::Record::Data { offset, value } => v.push((base.wrapping_add(offset as u32), value)),
                ihex::Record::ExtendedLinearAddress(a) => base = (a as u32) << 16,
                ihex::Record::ExtendedSegmentAddress(a) => base = (a as u32) << 4,
                ihex::Record::EndOfFile => break,
                _ => {}
            }
        }
        Self::from_segs(v)
    }

    pub fn from_srec(s: &str) -> Result<Self> {
        let mut v = vec![];
        for l in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let bad = || anyhow::anyhow!("This file is empty or corrupted!");
            let b = l.strip_prefix('S').ok_or_else(bad)?;
            let kind = b.chars().next().ok_or_else(bad)?;
            let hex = b.get(1..).ok_or_else(bad)?;
            let raw = (0..hex.len() / 2).map(|i| hex.get(2 * i..2 * i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect::<Option<Vec<u8>>>().ok_or_else(bad)?;
            let n = *raw.first().ok_or_else(bad)? as usize;
            if raw.len() < n + 1 || n < 3 || raw[..=n].iter().fold(0u8, |a, &x| a.wrapping_add(x)) != 0xff {
                return Err(bad());
            }
            let alen = match kind {
                '1' => 2,
                '2' => 3,
                '3' => 4,
                _ => continue,
            };
            let body = raw.get(1..n).filter(|b| b.len() >= alen).ok_or_else(bad)?;
            let addr = body[..alen].iter().fold(0u32, |a, &x| a << 8 | x as u32);
            v.push((addr, body[alen..].to_vec()));
        }
        Self::from_segs(v)
    }

    pub fn from_elf(d: &[u8]) -> Result<Self> {
        use object::{Object, ObjectSegment};
        let f = object::File::parse(d)?;
        let mut v = vec![];
        if let object::File::Elf32(e) = &f {
            use object::read::elf::ProgramHeader;
            let en = e.endian();
            for p in e.elf_program_headers() {
                if p.p_type(en) == object::elf::PT_LOAD && p.p_filesz(en) > 0 {
                    // địa chỉ nạp (LMA), không phải địa chỉ chạy
                    v.push((p.p_paddr(en), p.data(en, d).map_err(|_| anyhow::anyhow!("elf hỏng"))?.to_vec()));
                }
            }
        } else {
            for s in f.segments() {
                v.push((s.address() as u32, s.data()?.to_vec()));
            }
        }
        Self::from_segs(v)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let out = match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase().as_str() {
            "hex" => self.to_hex().into_bytes(),
            "s19" | "srec" => self.to_srec().into_bytes(),
            _ => self.flat(0xff),
        };
        std::fs::write(path, out)?;
        Ok(())
    }

    pub fn to_hex(&self) -> String {
        let mut r = vec![];
        let mut hi = 0u32;
        for (a, d) in &self.segs {
            let mut at = *a;
            let mut rest = &d[..];
            while !rest.is_empty() {
                if at >> 16 != hi {
                    hi = at >> 16;
                    r.push(ihex::Record::ExtendedLinearAddress(hi as u16));
                }
                // không vượt ranh giới 64K, mỗi dòng 16 byte
                let n = rest.len().min(16).min(0x1_0000 - (at as usize & 0xffff));
                r.push(ihex::Record::Data { offset: at as u16, value: rest[..n].to_vec() });
                at = at.wrapping_add(n as u32);
                rest = &rest[n..];
            }
        }
        r.push(ihex::Record::EndOfFile);
        ihex::create_object_file_representation(&r).unwrap_or_default()
    }

    pub fn to_srec(&self) -> String {
        let line = |k: char, body: &[u8]| {
            let n = body.len() as u8 + 1;
            let sum = !body.iter().fold(n, |a, &x| a.wrapping_add(x));
            let hex: String = body.iter().map(|b| format!("{b:02X}")).collect();
            format!("S{k}{n:02X}{hex}{sum:02X}\r\n")
        };
        let mut o = line('0', &[0, 0]);
        for (a, d) in &self.segs {
            for (i, c) in d.chunks(16).enumerate() {
                let mut b = (a + 16 * i as u32).to_be_bytes().to_vec();
                b.extend(c);
                o += &line('3', &b);
            }
        }
        o + &line('7', &self.start().to_be_bytes())
    }

    pub fn start(&self) -> u32 {
        self.segs.first().map(|s| s.0).unwrap_or(0)
    }
    pub fn end(&self) -> u32 {
        self.segs.last().map(|s| s.0 + s.1.len() as u32).unwrap_or(0)
    }
    /// Số byte dữ liệu thật.
    pub fn len(&self) -> usize {
        self.segs.iter().map(|s| s.1.len()).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.segs.is_empty()
    }
    /// Trải thành một khối liền, chỗ trống điền fill.
    pub fn flat(&self, fill: u8) -> Vec<u8> {
        let mut v = vec![fill; (self.end() - self.start()) as usize];
        for (a, d) in &self.segs {
            let o = (a - self.start()) as usize;
            v[o..o + d.len()].copy_from_slice(d);
        }
        v
    }
    /// Tổng các byte, đúng cách ST-LINK Utility tính checksum.
    pub fn checksum(&self) -> u32 {
        self.segs.iter().flat_map(|s| &s.1).fold(0u32, |a, &b| a.wrapping_add(b as u32))
    }
    pub fn get(&self, addr: u32) -> Option<u8> {
        self.segs.iter().find(|s| addr >= s.0 && addr < s.0 + s.1.len() as u32).map(|s| s.1[(addr - s.0) as usize])
    }
    pub fn set(&mut self, addr: u32, v: u8) {
        if let Some(s) = self.segs.iter_mut().find(|s| addr >= s.0 && addr < s.0 + s.1.len() as u32) {
            s.1[(addr - s.0) as usize] = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Image {
        Image::from_segs(vec![(0x0800_fff8, (0..40).collect()), (0x0800_0000, vec![1, 2, 3])]).unwrap()
    }
    #[test]
    fn hex_roundtrip() {
        assert_eq!(Image::from_hex(&sample().to_hex()).unwrap(), sample());
    }
    #[test]
    fn srec_roundtrip() {
        assert_eq!(Image::from_srec(&sample().to_srec()).unwrap(), sample());
        assert!(Image::from_srec("S1130000FF").is_err());
    }
    #[test]
    fn overlap_is_error() {
        assert!(Image::from_segs(vec![(0, vec![0; 4]), (2, vec![0; 4])]).is_err());
    }
    #[test]
    fn checksum_is_byte_sum() {
        assert_eq!(Image::from_segs(vec![(0, vec![0xff, 0xff, 1])]).unwrap().checksum(), 0x1ff);
    }
}
