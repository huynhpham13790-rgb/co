//! Lấy icon, thư viện ngoại vi và danh sách chip từ bộ cài gốc của chính người dùng.
//! Mọi thứ nằm lại trên máy, không có gì được đưa vào repo.
mod db;
mod pe;

use anyhow::{bail, Context, Result};
use pe::Name;
use std::{
    fs::{self, File},
    io::{Cursor, Read, Seek},
    path::{Path, PathBuf},
};

const RELEASE: &str = "https://github.com/huynhpham13790-rgb/co/releases/download/v1/caidat2.zip";
const HELP: &str = "Cách dùng:
  stm32-setup <caidat2.zip | thư mục đã giải nén>
  stm32-setup --tai            tải bộ cài từ trang release rồi cài (khoảng 600 MB)

Dữ liệu được đặt ở ~/.local/share/stm32-tools (đổi bằng biến STM32_TOOLS_DATA).";

fn data_dir() -> PathBuf {
    std::env::var_os("STM32_TOOLS_DATA").map(PathBuf::from).unwrap_or_else(|| {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")).join("stm32-tools")
    })
}

/// Ghép đường dẫn lấy từ file nén, không cho thoát ra ngoài thư mục đích.
fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    let mut p = base.to_path_buf();
    for c in rel.split(['/', '\\']) {
        match c {
            "" | "." => {}
            ".." => return None,
            c if c.contains('\0') => return None,
            c => p.push(c),
        }
    }
    Some(p)
}

fn put(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(path, data).with_context(|| format!("không ghi được {}", path.display()))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Coide,
    Hercules,
    Stlink,
}
fn kind_of(name: &str) -> Option<Kind> {
    let n = name.rsplit(['/', '\\']).next()?.to_lowercase();
    if !n.ends_with(".exe") {
        return None;
    }
    [("coide", Kind::Coide), ("hercules", Kind::Hercules), ("stlink", Kind::Stlink), ("st-link", Kind::Stlink)].iter().find(|(k, _)| n.contains(k)).map(|x| x.1)
}

fn main() {
    if let Err(e) = run() {
        eprintln!("Lỗi: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let arg = std::env::args().nth(1);
    let out = data_dir();
    let tmp = out.join("tmp");
    let src = match arg.as_deref() {
        None | Some("-h" | "--help") => {
            println!("{HELP}");
            return Ok(());
        }
        Some("--tai") => {
            fs::create_dir_all(&tmp)?;
            let z = tmp.join("caidat2.zip");
            println!("Đang tải {RELEASE}");
            let st = std::process::Command::new("curl").args(["-fL", "--progress-bar", "-C", "-", "-o"]).arg(&z).arg(RELEASE).status().context("cần có lệnh curl")?;
            if !st.success() {
                bail!("tải không thành công");
            }
            z
        }
        Some(p) => PathBuf::from(p),
    };
    fs::create_dir_all(&tmp)?;
    let mut found: Vec<(Kind, PathBuf)> = vec![];
    if src.is_dir() {
        for e in fs::read_dir(&src)?.flatten() {
            if let Some(k) = kind_of(&e.file_name().to_string_lossy()) {
                found.push((k, e.path()));
            }
        }
    } else {
        let mut z = zip::ZipArchive::new(File::open(&src).with_context(|| format!("không mở được {}", src.display()))?).context("file zip hỏng")?;
        for i in 0..z.len() {
            let mut f = z.by_index(i)?;
            let name = f.name()?.into_owned();
            let Some(k) = kind_of(&name) else { continue };
            let p = tmp.join(format!("{k:?}.exe"));
            println!("Giải nén {name}");
            std::io::copy(&mut f, &mut File::create(&p)?)?;
            found.push((k, p));
        }
    }
    if found.is_empty() {
        bail!("không thấy CoIDE, Hercules hay ST-LINK trong {}", src.display());
    }
    let mut bad = 0;
    for (k, p) in &found {
        println!("== {k:?}");
        let r = match k {
            Kind::Hercules => hercules(&fs::read(p)?, &out),
            Kind::Stlink => stlink(&fs::read(p)?, &out),
            Kind::Coide => coide(p, &out),
        };
        if let Err(e) = r {
            bad += 1;
            eprintln!("   không xử lý được: {e:#}");
        }
    }
    fs::remove_dir_all(&tmp)?;
    if bad > 0 {
        bail!("{bad} bộ cài không xử lý được");
    }
    println!("Xong. Dữ liệu ở {}", out.display());
    Ok(())
}

/// Lưu ảnh nút bấm: màu ở góc dưới trái là trong suốt; ảnh đôi gồm bản thường và bản mờ.
fn save_glyph(dir: &Path, name: &str, bmp: &[u8], key: bool) -> Result<()> {
    let mut i = image::load_from_memory_with_format(bmp, image::ImageFormat::Bmp)?.to_rgba8();
    if key {
        let k = *i.get_pixel(0, i.height() - 1);
        for p in i.pixels_mut().filter(|p| **p == k) {
            *p = image::Rgba([0; 4]);
        }
    }
    fs::create_dir_all(dir)?;
    let (w, h) = i.dimensions();
    if key && w == 2 * h {
        image::imageops::crop_imm(&i, h, 0, h, h).to_image().save(dir.join(format!("{name}_off.png")))?;
        i = image::imageops::crop_imm(&i, 0, 0, h, h).to_image();
    }
    i.save(dir.join(format!("{name}.png")))?;
    Ok(())
}

fn save_icon(dir: &Path, name: &str, ico: &[u8]) -> Result<()> {
    fs::create_dir_all(dir)?;
    image::load_from_memory_with_format(ico, image::ImageFormat::Ico)?.to_rgba8().save(dir.join(format!("{name}.png")))?;
    Ok(())
}

fn hercules(exe: &[u8], out: &Path) -> Result<()> {
    let res = pe::resources(exe)?;
    let dir = out.join("icons/hercules");
    let mut n = 0;
    for r in &res {
        match (&r.kind, &r.name) {
            (Name::Id(10), Name::Str(f)) if f == "TFORM1" || f == "TPROPERTIESFORM" => {
                let d = if f == "TFORM1" { dir.clone() } else { dir.join("props") };
                for (name, bmp) in pe::dfm_glyphs(&r.data) {
                    save_glyph(&d, &name, &bmp, true)?;
                    n += 1;
                }
            }
            (Name::Id(2), Name::Str(b)) if b == "USER_LOGO" => save_glyph(&dir, "logo", &pe::dib_to_bmp(&r.data)?, false)?,
            (Name::Id(2), Name::Str(b)) if b == "USER_CLOSE" => save_glyph(&dir, "close", &pe::dib_to_bmp(&r.data)?, true)?,
            (Name::Str(k), Name::Str(t)) if k == "RTF" => {
                let f = if t.contains("LICENSE") { "hercules_license.txt" } else { "hercules_help.txt" };
                put(&out.join("text").join(f), pe::rtf_text(&r.data).as_bytes())?;
            }
            _ => {}
        }
    }
    let ic = pe::icons(&res, &Name::Str("MAINICON".into()))?;
    save_icon(&dir, "app", &ic.last().context("không có icon")?.1)?;
    println!("   {n} ảnh nút bấm");
    Ok(())
}

/// File exe của InstallShield: sau phần PE là danh sách file đã xáo trộn bằng tên của chính nó.
fn installshield(exe: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let mut o = exe.windows(14).rposition(|w| w == b"InstallShield\0").context("không phải bộ cài InstallShield")?;
    let u32at = |o: usize| exe.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).context("bộ cài cụt");
    let count = u32at(o + 14)? & 0xffff;
    o += 46;
    let mut out = vec![];
    for _ in 0..count {
        let raw = exe.get(o..o + 260).context("bộ cài cụt")?;
        let name: Vec<u8> = raw.iter().copied().take_while(|&c| c != 0).collect();
        let (flags, len) = (u32at(o + 260)?, u32at(o + 268)?);
        o += 312;
        let mut d = exe.get(o..o + len).context("bộ cài cụt")?.to_vec();
        o += len;
        let key: Vec<u8> = name.iter().enumerate().map(|(i, c)| c ^ [0x13, 0x35, 0x86, 0x07][i % 4]).collect();
        let un = |b: &mut [u8]| b.iter_mut().enumerate().for_each(|(i, v)| *v = !(key[i % key.len()] ^ v.rotate_left(4)));
        if flags & 4 != 0 {
            d.chunks_mut(1024).for_each(un);
        } else if flags & 2 != 0 {
            un(&mut d);
        }
        out.push((String::from_utf8_lossy(&name).into_owned(), d));
    }
    Ok(out)
}

fn cab_file<R: Read + Seek>(mut c: cab::Cabinet<R>, name: &str) -> Result<Vec<u8>> {
    let mut v = vec![];
    c.read_file(name)?.read_to_end(&mut v)?;
    Ok(v)
}

fn stlink(exe: &[u8], out: &Path) -> Result<()> {
    let files = installshield(exe)?;
    let (_, m) = files.iter().filter(|f| f.0.to_lowercase().ends_with(".msi")).max_by_key(|f| f.1.len()).context("không thấy file msi")?;
    let mut db = msi::Package::open(Cursor::new(m))?;
    let id = db
        .select_rows(msi::Select::table("File"))?
        .find(|r| r["FileName"].as_str().is_some_and(|n| n.ends_with("STM32 ST-LINK Utility.exe")))
        .and_then(|r| r["File"].as_str().map(String::from))
        .context("không thấy ST-LINK Utility trong msi")?;
    let cabs: Vec<String> = db.select_rows(msi::Select::table("Media"))?.filter_map(|r| r["Cabinet"].as_str().map(String::from)).collect();
    let mut app = None;
    for c in cabs {
        let data = match c.strip_prefix('#') {
            Some(s) => {
                let mut v = vec![];
                db.read_stream(s)?.read_to_end(&mut v)?;
                v
            }
            None => match files.iter().find(|f| f.0.eq_ignore_ascii_case(&c)) {
                Some(f) => f.1.clone(),
                None => continue,
            },
        };
        if let Ok(v) = cab::Cabinet::new(Cursor::new(data)).map_err(Into::into).and_then(|c| cab_file(c, &id)) {
            app = Some(v);
            break;
        }
    }
    let res = pe::resources(&app.context("không lấy được ST-LINK Utility.exe")?)?;
    let dir = out.join("icons/stlink-utility");
    let mut n = 0;
    for r in res.iter().filter(|r| r.kind == Name::Id(14)) {
        let Name::Id(id) = r.name else { continue };
        for (w, ico) in pe::icons(&res, &r.name)? {
            save_icon(&dir, &format!("{id}_{w}"), &ico)?;
            save_icon(&dir, &if id == 128 { "app".into() } else { id.to_string() }, &ico)?;
            n += 1;
        }
    }
    for r in res.iter().filter(|r| r.kind == Name::Id(2)) {
        if let Name::Id(id) = r.name {
            save_glyph(&dir, &format!("bmp{id}"), &pe::dib_to_bmp(&r.data)?, false)?;
        }
    }
    println!("   {n} icon");
    Ok(())
}

/// Plugin Eclipse/CooCox có icon dùng trên giao diện.
fn icon_plugin(jar: &str) -> Option<String> {
    let id = jar.split('_').next()?;
    let ok = id.starts_with("org.coocox.")
        || ["ui", "ui.ide", "ui.editors", "ui.workbench", "ui.workbench.texteditor", "ui.console", "ui.views", "ui.forms", "ui.navigator", "cdt.ui", "cdt.debug.ui", "cdt.dsf.ui", "debug.ui", "search", "jface", "jface.text"]
            .iter()
            .any(|p| id.strip_prefix("org.eclipse.") == Some(p));
    ok.then(|| id.trim_start_matches("org.").to_string())
}

fn coide(exe: &Path, out: &Path) -> Result<()> {
    let mut inno = inno::Inno::open(exe).map_err(|e| anyhow::anyhow!("{e}"))?;
    let dst = out.join("coide");
    let want = |d: &str| {
        let d = d.replace('\\', "/").to_lowercase();
        let d = d.trim_start_matches("{app}/");
        ["repo/components/", "repo/boards/", "repo/examples/"].iter().any(|p| d.starts_with(p))
            || (d.starts_with("data") && (d.ends_with(".svd") || d == "data.zip"))
            || d == "bin/icoodat.dll"
            || (d.starts_with("plugins/") && d.ends_with(".jar") && d.matches('/').count() == 1)
            || d.ends_with("coide.exe")
    };
    let mut it = inno.streaming_files(|f| f.file().destination().is_some_and(want));
    let (mut n, mut icons) = (0usize, 0usize);
    let mut dbfile = None;
    while let Some(r) = it.next() {
        let (e, mut rd) = r.map_err(|e| anyhow::anyhow!("{e}"))?;
        let rel = e.file().destination().unwrap_or_default().replace('\\', "/");
        let rel = rel.strip_prefix("{app}/").unwrap_or(&rel).to_string();
        let mut data = vec![];
        rd.read_to_end(&mut data).with_context(|| format!("giải nén {rel}"))?;
        let low = rel.to_lowercase();
        if low == "bin/icoodat.dll" {
            let p = out.join("tmp/db.sqlite");
            put(&p, &data)?;
            dbfile = Some(p);
        } else if low == "data.zip" {
            let mut z = zip::ZipArchive::new(Cursor::new(data))?;
            for i in 0..z.len() {
                let mut f = z.by_index(i)?;
                let (name, mut v) = (f.name()?.into_owned(), vec![]);
                if name.ends_with(".svd") {
                    f.read_to_end(&mut v)?;
                    put(&safe_join(&dst.join("svd"), name.rsplit('/').next().unwrap()).context("tên file lạ")?, &v)?;
                }
            }
        } else if low.ends_with(".svd") {
            put(&dst.join("svd").join(rel.rsplit('/').next().unwrap()), &data)?;
        } else if low.starts_with("plugins/") {
            let Some(id) = icon_plugin(rel.rsplit('/').next().unwrap()) else { continue };
            let mut z = zip::ZipArchive::new(Cursor::new(data))?;
            for i in 0..z.len() {
                let mut f = z.by_index(i)?;
                let name = f.name()?.into_owned();
                if [".gif", ".png", ".ico", ".bmp"].iter().any(|x| name.to_lowercase().ends_with(x)) {
                    let mut v = vec![];
                    f.read_to_end(&mut v)?;
                    put(&safe_join(&out.join("icons/coide").join(&id), name.trim_start_matches("icons/")).context("tên file lạ")?, &v)?;
                    icons += 1;
                }
            }
        } else if low.ends_with("coide.exe") {
            let res = pe::resources(&data)?;
            if let Some(g) = res.iter().find(|r| r.kind == Name::Id(14)) {
                if let Some((_, ico)) = pe::icons(&res, &g.name)?.iter().rfind(|i| i.0 <= 64) {
                    save_icon(&out.join("icons/coide"), "app", ico)?;
                }
            }
        } else if let Some(p) = safe_join(&dst, &rel) {
            put(&p, &data)?;
            n += 1;
            if n % 5000 == 0 {
                println!("   {n} file thư viện...");
            }
        }
    }
    let idx = db::export(&dbfile.context("không thấy cơ sở dữ liệu linh kiện")?)?;
    println!("   {n} file thư viện, {icons} icon, {} chip, {} thư viện ngoại vi", idx.mcus.len(), idx.components.len());
    put(&dst.join("index.json"), &serde_json::to_vec(&idx)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside() {
        let b = Path::new("/a");
        assert_eq!(safe_join(b, "x\\y/z").unwrap(), Path::new("/a/x/y/z"));
        assert!(safe_join(b, "../etc/passwd").is_none());
        assert_eq!(safe_join(b, "/etc/passwd").unwrap(), Path::new("/a/etc/passwd"));
    }
    #[test]
    fn detects_installers() {
        assert_eq!(kind_of("caidat/CoIDE-1.7.8.exe"), Some(Kind::Coide));
        assert_eq!(kind_of("hercules.exe"), Some(Kind::Hercules));
        assert_eq!(kind_of("stlink.exe"), Some(Kind::Stlink));
        assert_eq!(kind_of("gcc.exe"), None);
    }
    #[test]
    fn installshield_roundtrip() {
        let (name, body) = (b"a.ini", b"hello");
        let mut f = b"MZ..InstallShield\0".to_vec();
        f.extend(1u16.to_le_bytes());
        f.resize(4 + 46, 0);
        let mut e = vec![0u8; 312];
        e[..5].copy_from_slice(name);
        e[260] = 2;
        e[268] = 5;
        f.extend(e);
        f.extend(body.iter().enumerate().map(|(i, b)| (!b ^ name[i % 5] ^ [0x13, 0x35, 0x86, 0x07][i % 4]).rotate_left(4)));
        // khóa lặp theo tên file: 'a.ini' dài 5 nên ký tự thứ 5 dùng lại magic[0]
        assert_eq!(installshield(&f).unwrap(), vec![("a.ini".to_string(), b"hello".to_vec())]);
    }
}
