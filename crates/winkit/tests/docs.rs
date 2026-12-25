//! Tài liệu phải khớp với code. Lỗi ở đây nghĩa là có thứ đã đổi mà docs/ chưa đổi theo (hoặc ngược lại).
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
fn read(p: &str) -> String {
    fs::read_to_string(root().join(p)).unwrap_or_else(|e| panic!("{p}: {e}"))
}
fn walk(d: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(d).unwrap().flatten() {
        let p = e.path();
        let n = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if n != "target" && !n.starts_with(".git") {
                walk(&p, ext, out);
            }
        } else if ext.is_empty() || n.ends_with(ext) {
            out.push(p);
        }
    }
}
fn files(d: &str, ext: &str) -> Vec<PathBuf> {
    let mut v = vec![];
    walk(&root().join(d), ext, &mut v);
    v.sort();
    v
}
/// Các đoạn nằm giữa hai dấu, ví dụ giữa hai dấu nháy ngược.
fn between<'a>(t: &'a str, mark: &str) -> Vec<&'a str> {
    t.lines().flat_map(|l| l.split(mark).skip(1).step_by(2)).collect()
}
/// Bỏ khối code ba nháy.
fn prose(t: &str) -> String {
    t.split("\n~~~").next().unwrap().split("\n\x60\x60\x60").step_by(2).collect::<Vec<_>>().join("\n")
}
fn done(bad: Vec<String>) {
    assert!(bad.is_empty(), "tài liệu lệch với code:\n  {}", bad.join("\n  "));
}

#[test]
fn module_map_is_complete() {
    let map = read("docs/module-map.md");
    let listed: BTreeSet<&str> = between(&map, "\x60").into_iter().filter(|s| s.contains('/') && s.contains('.')).collect();
    let crates = root().join("crates");
    let mut bad: Vec<String> = listed.iter().filter(|p| !crates.join(p).exists()).map(|p| format!("module-map.md nhắc tới {p} nhưng không có file này")).collect();
    for f in files("crates", ".rs") {
        let rel = f.strip_prefix(&crates).unwrap().to_string_lossy().into_owned();
        if !listed.contains(rel.as_str()) {
            bad.push(format!("{rel} chưa có trong module-map.md"));
        }
    }
    done(bad);
}

#[test]
fn requirements_are_traced() {
    let ids = |t: &str| -> Vec<String> { t.lines().filter_map(|l| l.strip_prefix("| REQ-")).map(|l| format!("REQ-{}", l.split(' ').next().unwrap())).collect() };
    let (req, rtm) = (read("docs/requirements.md"), read("docs/rtm.md"));
    let (a, b) = (ids(&req), ids(&rtm));
    let mut bad = vec![];
    if a != b {
        bad.push(format!("requirements.md có {a:?} còn rtm.md có {b:?}"));
    }
    let code: String = files("crates", ".rs").iter().map(|f| fs::read_to_string(f).unwrap()).collect();
    let adr = read("docs/decisions/README.md");
    for l in rtm.lines().filter(|l| l.starts_with("| REQ-")) {
        let c: Vec<&str> = l.split('|').map(str::trim).collect();
        for f in between(c[2], "\x60") {
            if !root().join("crates").join(f).exists() {
                bad.push(format!("{}: không có file {f}", c[1]));
            }
        }
        let tests = between(c[3], "\x60");
        if tests.is_empty() && !c[3].contains("tay") {
            bad.push(format!("{}: chưa có cách kiểm tra", c[1]));
        }
        for t in tests {
            if !code.contains(&format!("#[test]\nfn {t}()")) && !code.contains(&format!("#[test]\n    fn {t}()")) && !code.contains(&format!("#[ignore]\nfn {t}()")) && !code.contains(&format!("cần board thật\"]\nfn {t}()")) {
                bad.push(format!("{}: không có test {t}", c[1]));
            }
        }
        for a in c[4].split(", ").filter(|a| a.starts_with("ADR-") && !adr.contains(&format!("[{a}]"))) {
            bad.push(format!("{}: không có {a}", c[1]));
        }
    }
    done(bad);
}

#[test]
fn links_work() {
    let mut bad = vec![];
    for f in files("", ".md") {
        let t = prose(&fs::read_to_string(&f).unwrap());
        for l in t.split("](").skip(1).filter_map(|s| s.split(')').next()) {
            let path = l.split('#').next().unwrap();
            if !l.starts_with("http") && !path.is_empty() && !f.parent().unwrap().join(path).exists() {
                bad.push(format!("{}: liên kết gãy {l}", f.strip_prefix(root()).unwrap().display()));
            }
        }
    }
    done(bad);
}

#[test]
fn decisions_are_indexed() {
    let ix = read("docs/decisions/README.md");
    let all = files("docs/decisions", ".md");
    let bad = all.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).filter(|n| n.starts_with("ADR-") && !ix.contains(&format!("({n})"))).map(|n| format!("{n} chưa có trong decisions/README.md"));
    done(bad.collect());
}

/// Chữ đậm trong hướng dẫn là chữ trên màn hình, phải có thật trong code hoặc layout của chương trình đó.
#[test]
fn guides_match_the_ui() {
    let mut bad = vec![];
    for (doc, krate) in [("coide", "coide"), ("stlink", "stlink-utility"), ("hercules", "hercules")] {
        let name = format!("docs/huong-dan-{doc}.md");
        let t = prose(&read(&name));
        let mut src: String = files(&format!("crates/{krate}/src"), ".rs").iter().map(|f| fs::read_to_string(f).unwrap()).collect();
        if doc != "coide" {
            src += &files(&format!("crates/{krate}/layout"), ".json").iter().map(|f| fs::read_to_string(f).unwrap()).collect::<String>();
        }
        // dấu & đánh dấu phím tắt trong nhãn
        let src = src.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&&");
        let labels: BTreeSet<String> = src.split('"').map(|s| s.split("\\t").next().unwrap().trim().trim_end_matches("...").to_lowercase()).collect();
        for b in between(&t, "**") {
            for part in b.split(" > ").map(|s| s.trim().trim_end_matches("...").to_lowercase()) {
                if !labels.contains(&part) {
                    bad.push(format!("{name}: không thấy \"{part}\" trong {krate}"));
                }
            }
        }
        // phím tắt ghi trong bảng và trong ngoặc
        let keys = src.to_lowercase().replace("key::arrow", "key::");
        for k in t.split(|c: char| !(c.is_ascii_alphanumeric() || "+/".contains(c))).filter(|w| w.contains('+') && (w.starts_with("Ctrl") || w.starts_with("Alt"))) {
            let last = k.rsplit('+').next().unwrap().to_lowercase();
            let key = match last.as_str() {
                "/" => "slash".into(),
                k => k.to_string(),
            };
            if !keys.contains(&k.to_lowercase()) && !keys.contains(&format!("key::{key}")) {
                bad.push(format!("{name}: phím {k} không có trong {krate}"));
            }
        }
    }
    done(bad);
}

#[test]
fn cli_guide_is_complete() {
    let src = read("crates/stlink-utility/src/bin/ST-LINK_CLI.rs");
    let help: BTreeSet<&str> = src.lines().filter(|l| l.starts_with('-') && !l.starts_with("- ") && !l.starts_with("--")).map(|l| l.split_whitespace().next().unwrap()).collect();
    assert!(help.len() > 15, "không đọc được phần trợ giúp của ST-LINK_CLI");
    let doc = read("docs/huong-dan-stlink.md");
    let table: BTreeSet<&str> = doc.lines().filter(|l| l.starts_with("| \x60-")).flat_map(|l| between(l.split('|').nth(1).unwrap(), "\x60")).collect();
    let mut bad: Vec<String> = help.difference(&table).map(|x| format!("huong-dan-stlink.md thiếu lệnh {x}")).collect();
    bad.extend(table.difference(&help).map(|x| format!("ST-LINK_CLI không có lệnh {x}")));
    done(bad);
}

/// Repo công khai không được chứa file lấy từ bộ cài của các hãng.
#[test]
fn no_vendor_files() {
    const BAD: [&str; 14] = ["exe", "dll", "ico", "bmp", "gif", "png", "jar", "class", "java", "svd", "flm", "stldr", "chm", "zip"];
    let bad = files("", "").into_iter().filter(|f| f.extension().is_some_and(|e| BAD.contains(&e.to_string_lossy().to_lowercase().as_str())));
    done(bad.map(|f| format!("{} không được nằm trong repo", f.display())).collect());
}
