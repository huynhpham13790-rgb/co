//! Project CoIDE (.coproj) và kho component.
use crate::xml::Node;
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Default)]
pub struct Index {
    pub mcus: Vec<Mcu>,
    pub components: Vec<Component>,
    pub examples: Vec<Example>,
    pub boards: Vec<Board>,
}
#[derive(Deserialize, Clone, Default)]
pub struct Mcu {
    pub id: i64,
    pub name: String,
    pub series: String,
    pub family: String,
    pub manufacturer: String,
    pub description: String,
    pub features: Vec<String>,
    pub mem: Vec<String>,
    pub micro: String,
}
#[derive(Deserialize, Clone, Default)]
pub struct Component {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub layer: i64,
    pub kind: i64,
    pub micro: String,
    pub version: String,
    pub official: bool,
    pub category: String,
    pub subcategory: String,
    pub deps: Vec<i64>,
    pub mcus: Vec<i64>,
    pub examples: Vec<i64>,
}
#[derive(Deserialize, Clone, Default)]
pub struct Example {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub deps: Vec<i64>,
}
#[derive(Deserialize, Clone, Default)]
pub struct Board {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub manufacturer: String,
    pub mcu: i64,
    pub components: Vec<i64>,
    pub examples: Vec<i64>,
}

pub fn repo_root() -> PathBuf {
    winkit::assets::data_dir().join("coide")
}

/// Thư mục "<id>_<tên>" trong kho.
fn repo_dir(root: &Path, kind: &str, id: i64) -> Option<PathBuf> {
    let pre = format!("{id}_");
    std::fs::read_dir(root.join("repo").join(kind)).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&pre)))
}

impl Index {
    pub fn load(root: &Path) -> Result<Self> {
        let s = std::fs::read(root.join("index.json"))?;
        Ok(serde_json::from_slice(&s)?)
    }
    pub fn mcu(&self, id: i64) -> Option<&Mcu> {
        self.mcus.iter().find(|m| m.id == id)
    }
    pub fn comp(&self, id: i64) -> Option<&Component> {
        self.components.iter().find(|m| m.id == id)
    }
    /// Component của một chip chia nhóm như trang Peripherals: (nhóm, nhóm con, component).
    pub fn groups(&self, mcu: i64, layers: &[i64]) -> Vec<(String, String, Vec<&Component>)> {
        let mut out: Vec<(String, String, Vec<&Component>)> = vec![];
        for c in self.components.iter().filter(|c| c.kind == 2 && layers.contains(&c.layer) && c.mcus.contains(&mcu)) {
            let k = (c.category.to_uppercase(), c.subcategory.clone());
            match out.iter_mut().find(|g| g.0 == k.0 && g.1 == k.1) {
                Some(g) => g.2.push(c),
                None => out.push((k.0, k.1, vec![c])),
            }
        }
        let rank = |s: &str| ["COMMON", "BOOT", "PERIPHERAL"].iter().position(|x| *x == s).unwrap_or(9);
        out.sort_by_key(|g| rank(&g.0));
        out
    }
    /// Component phụ thuộc, tính cả gián tiếp, phụ thuộc sâu nhất đứng trước.
    pub fn deps(&self, id: i64) -> Vec<i64> {
        fn go(ix: &Index, id: i64, out: &mut Vec<i64>) {
            for &d in ix.comp(id).map_or(&[][..], |c| &c.deps) {
                if !out.contains(&d) {
                    out.push(d);
                    let at = out.len() - 1;
                    go(ix, d, out);
                    let d = out.remove(at);
                    out.push(d);
                }
            }
        }
        let mut v = vec![];
        go(self, id, &mut v);
        v.retain(|&x| x != id);
        v
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    for p in v {
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

pub const MAIN_C: &str = "\nint main(void)\n{\n\n    while(1)\n    {\n    }\n}\n";

pub struct Project {
    pub dir: PathBuf,
    pub root: Node,
    /// File .coproj đã mở; tên file có thể khác tên ghi bên trong.
    pub path: PathBuf,
}

/// Tìm đường dẫn không phân biệt hoa thường, vì project chép từ Windows có thể ghi khác tên thật.
pub fn any_case(p: PathBuf) -> PathBuf {
    if p.exists() {
        return p;
    }
    let mut o = PathBuf::new();
    for c in p.components() {
        let n = o.join(c);
        let same = |e: std::fs::DirEntry| e.file_name().to_string_lossy().to_lowercase() == c.as_os_str().to_string_lossy().to_lowercase();
        o = if n.exists() { n } else { std::fs::read_dir(&o).ok().and_then(|d| d.flatten().find_map(|e| Some(e.path()).filter(|_| same(e)))).unwrap_or(n) };
    }
    o
}

/// So tên file như Collator của Java: không phân biệt hoa thường, '_' đứng trước '.'.
pub fn name_key(s: &str) -> String {
    s.to_lowercase().replace('_', "\u{1}").replace('.', "\u{2}")
}

/// Một nút của cây Project.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// Đường dẫn ảo trong cây, ví dụ "stm32_lib/inc".
    pub path: String,
    pub dir: bool,
    pub kids: Vec<Entry>,
}

/// (địa chỉ, độ dài) của vùng FLASH hay RAM thứ id trong mô tả chip.
fn mem_area(mcu: &Mcu, flash: bool, id: i64) -> Option<(String, String)> {
    mcu.mem.iter().find_map(|m| {
        let v: serde_json::Value = serde_json::from_str(m).ok()?;
        (v["id"].as_i64()? == id && (v["type"].as_str()? == "FLASH") == flash).then(|| (v["start"].as_str().unwrap_or("").to_string(), v["size"].as_str().unwrap_or("").to_string()))
    })
}
/// File thuật toán nạp CoIDE chọn sẵn cho chip.
pub fn default_algo(mcu: &Mcu) -> String {
    let kb = mem_area(mcu, true, 0).and_then(|m| num(&m.1)).unwrap_or(0) / 1024;
    format!("{}xx_{kb}.elf", mcu.name.get(..8).unwrap_or(&mcu.name))
}

impl Project {
    pub fn name(&self) -> &str {
        self.root.get("name")
    }
    pub fn file(&self) -> PathBuf {
        self.path.clone()
    }
    /// Đường dẫn trên đĩa của một đường dẫn ghi trong .coproj.
    pub fn disk(&self, path: &str) -> PathBuf {
        any_case(normal(&self.dir.join(path.replace('\\', "/"))))
    }

    /// Phần tử Target mặc định cho một chip.
    fn target_node(name: &str, mcu: &Mcu, mfr_id: i64, board: Option<&Board>) -> Node {
        let o = |n: &str, v: &str| Node::new("Option", &[("name", n), ("value", v)]);
        let mem = |fl, id| mem_area(mcu, fl, id);
        let area = |n: &str, fl: bool, id: i64| {
            let (s, l) = mem(fl, id).unwrap_or_default();
            Node::new("Memory", &[("name", n), ("type", if fl { "ReadOnly" } else { "ReadWrite" }), ("size", &l), ("startValue", &s)])
        };
        let mut defs = vec![Node::new("Define", &[("name", &mcu.name)])];
        defs.extend(mcu.micro.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|m| Node::new("Define", &[("name", m)])));
        let dbg = |n: &str, v: &str| o(&format!("org.coocox.codebugger.gdbjtag.core{n}"), v);
        Node::new("Target", &[("name", name), ("isCurrent", "1")]).with(vec![
            Node::new(
                "Device",
                &[
                    ("manufacturerId", &mfr_id.to_string()),
                    ("manufacturerName", &mcu.manufacturer),
                    ("chipId", &mcu.id.to_string()),
                    ("chipName", &mcu.name),
                    ("boardId", &board.map_or(String::new(), |b| b.id.to_string())),
                    ("boardName", board.map_or("", |b| &b.name)),
                ],
            ),
            Node::new("BuildOption", &[]).with(vec![
                Node::new("Compile", &[]).with(vec![
                    o("OptimizationLevel", "0"),
                    o("UseFPU", "0"),
                    o("UserEditCompiler", ""),
                    o("SupportCPlusplus", "0"),
                    Node::new("Includepaths", &[]).with(vec![Node::new("Includepath", &[("path", ".")])]),
                    Node::new("DefinedSymbols", &[]).with(defs),
                ]),
                Node::new("Link", &[("useDefault", "0")]).with(vec![
                    o("DiscardUnusedSection", "0"),
                    o("UserEditLinkder", ""),
                    o("UseMemoryLayout", "1"),
                    o("nostartfiles", "1"),
                    o("LTO", "0"),
                    o("IsNewStartupCode", "1"),
                    o("Library", "Not use C Library"),
                    o("UserEditLinker", ""),
                    Node::new("LinkedLibraries", &[]),
                    Node::new("MemoryAreas", &[("debugInFlashNotRAM", "1")]).with(vec![area("IROM1", true, 0), area("IRAM1", false, 0), area("IROM2", true, 1), area("IRAM2", false, 1)]),
                    Node::new("LocateLinkFile", &[("path", &format!("../../configuration/programdata/{name}/arm-gcc-link.ld")), ("type", "0")]),
                ]),
                Node::new("Output", &[]).with(vec![o("OutputFileType", "0"), o("Path", "./"), o("Name", name), o("HEX", "1"), o("BIN", "1")]),
                Node::new("User", &[]).with(vec![user("Run#1", "Before"), user("Run#1", "After")]),
            ]),
            Node::new("DebugOption", &[]).with(vec![
                dbg(".adapter", "ST-Link"),
                dbg(".debugMode", "SWD"),
                dbg(".clockDiv", "1M"),
                dbg("runToMain", "1"),
                dbg(".jlinkgdbserver", ""),
                dbg(".userDefineGDBScript", ""),
                dbg(".targetEndianess", "0"),
                dbg(".jlinkResetMode", "Type 0: Normal"),
                dbg(".resetMode", "SYSRESETREQ"),
                dbg(".ifSemihost", "0"),
                dbg(".ifCacheRom", "1"),
                dbg(".ipAddress", "127.0.0.1"),
                dbg(".portNumber", "2009"),
                dbg(".autoDownload", "1"),
                dbg(".verify", "1"),
                dbg(".downloadFuction", "Erase Effected"),
                dbg(".defaultAlgorithm", &default_algo(mcu)),
            ]),
            Node::new("ExcludeFile", &[]),
        ])
    }
    /// Đổi chip của target hiện tại: thay Device, vùng nhớ, ký hiệu chip và file thuật toán nạp.
    pub fn set_device(&mut self, old: Option<&Mcu>, mcu: &Mcu, mfr_id: i64) {
        let new = Project { dir: self.dir.clone(), path: self.path.clone(), root: Node::default().with(vec![Self::target_node("x", mcu, mfr_id, None)]) };
        let gone: Vec<&str> = old.map_or(vec![], |m| std::iter::once(m.name.as_str()).chain(m.micro.split(',').map(str::trim)).collect());
        let mut defs = new.list("Compile", "DefinedSymbols");
        defs.extend(self.list("Compile", "DefinedSymbols").into_iter().filter(|d| !gone.contains(&d.as_str())));
        defs.dedup();
        self.set_list("Compile", "DefinedSymbols", &defs);
        let part = |t: &Node| t.kid("Device").cloned().unwrap_or_default();
        *self.target_mut().at("Device") = part(new.target());
        let areas = new.sect("Link").and_then(|l| l.kid("MemoryAreas")).cloned().unwrap_or_default();
        self.sect_mut("Link").at("MemoryAreas").kids = areas.kids;
        self.set_opt("Debug", "defaultAlgorithm", new.opt("Debug", "defaultAlgorithm"));
    }
    pub fn create(dir: &Path, name: &str, mcu: &Mcu, mfr_id: i64, board: Option<&Board>) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let target = Self::target_node(name, mcu, mfr_id, board);
        let mut p = Project {
            dir: dir.into(),
            path: dir.join(format!("{name}.coproj")),
            root: Node::new("Project", &[("version", "2G - 1.7.8"), ("name", name)]).with(vec![target, Node::new("Components", &[("path", "./")]), Node::new("Files", &[])]),
        };
        let main = dir.join("main.c");
        if !main.exists() {
            std::fs::write(&main, MAIN_C)?;
        }
        p.add_path("main.c", "main.c");
        p.save()?;
        Ok(p)
    }

    pub fn open(file: &Path) -> Result<Self> {
        let s = std::fs::read(file).with_context(|| file.display().to_string())?;
        let root = Node::parse(&String::from_utf8_lossy(&s))?;
        ensure!(root.tag == "Project" && root.kid("Target").is_some(), "{} is not a CoIDE project", file.display());
        // thư mục chứa file mới là gốc, kể cả khi project chép từ Windows sang
        let path = std::fs::canonicalize(file)?;
        let dir = path.parent().context("path")?.to_path_buf();
        Ok(Project { dir, root, path })
    }
    pub fn save(&self) -> Result<()> {
        std::fs::write(self.file(), self.root.to_xml()).with_context(|| self.file().display().to_string())
    }

    pub fn targets(&self) -> Vec<String> {
        self.root.all("Target").map(|t| t.get("name").to_string()).collect()
    }
    fn cur(&self) -> usize {
        let is = |n: &Node| n.tag == "Target" && n.get("isCurrent") == "1";
        self.root.kids.iter().position(is).or_else(|| self.root.kids.iter().position(|n| n.tag == "Target")).unwrap()
    }
    pub fn target(&self) -> &Node {
        &self.root.kids[self.cur()]
    }
    pub fn target_mut(&mut self) -> &mut Node {
        let i = self.cur();
        &mut self.root.kids[i]
    }
    pub fn select(&mut self, name: &str) {
        for t in self.root.kids.iter_mut().filter(|n| n.tag == "Target") {
            let on = t.get("name") == name;
            t.set("isCurrent", if on { "1" } else { "0" });
        }
    }
    pub fn device(&self) -> (i64, String, String) {
        let d = self.target().kid("Device").cloned().unwrap_or_default();
        (d.get("chipId").parse().unwrap_or(0), d.get("chipName").into(), d.get("manufacturerName").into())
    }

    fn sect(&self, s: &str) -> Option<&Node> {
        match s {
            "Debug" => self.target().kid("DebugOption"),
            _ => self.target().kid("BuildOption")?.kid(s),
        }
    }
    pub fn sect_mut(&mut self, s: &str) -> &mut Node {
        match s {
            "Debug" => self.target_mut().at("DebugOption"),
            _ => self.target_mut().at("BuildOption").at(s),
        }
    }
    /// Giá trị một Option; tùy chọn debugger chỉ cần phần đuôi tên.
    pub fn opt(&self, s: &str, name: &str) -> &str {
        self.sect(s).and_then(|n| n.all("Option").find(|o| o.get("name").trim_start_matches("org.coocox.codebugger.gdbjtag.core").trim_start_matches('.') == name)).map_or("", |o| o.get("value"))
    }
    pub fn on(&self, s: &str, name: &str) -> bool {
        self.opt(s, name) == "1"
    }
    pub fn set_opt(&mut self, s: &str, name: &str, v: &str) {
        let n = self.sect_mut(s);
        match n.kids.iter_mut().find(|o| o.tag == "Option" && o.get("name").trim_start_matches("org.coocox.codebugger.gdbjtag.core").trim_start_matches('.') == name) {
            Some(o) => o.set("value", v),
            None => {
                let full = if s == "Debug" { format!("org.coocox.codebugger.gdbjtag.core.{name}") } else { name.into() };
                n.kids.push(Node::new("Option", &[("name", &full), ("value", v)]));
            }
        }
    }
    /// Danh sách con: ("Compile","Includepaths","path"), ("Compile","DefinedSymbols","name"), ("Link","LinkedLibraries","path").
    pub fn list(&self, s: &str, l: &str) -> Vec<String> {
        let k = list_attr(l).1;
        self.sect(s).and_then(|n| n.kid(l)).map_or(vec![], |n| n.kids.iter().map(|x| x.get(k).to_string()).collect())
    }
    pub fn set_list(&mut self, s: &str, l: &str, v: &[String]) {
        let (tag, k) = list_attr(l);
        self.sect_mut(s).at(l).kids = v.iter().map(|x| Node::new(tag, &[(k, x)])).collect();
    }
    pub fn mem(&self, name: &str) -> (String, String) {
        self.sect("Link").and_then(|l| l.kid("MemoryAreas")).and_then(|m| m.kids.iter().find(|x| x.get("name") == name)).map_or_else(Default::default, |m| (m.get("startValue").into(), m.get("size").into()))
    }

    // ---------------------------------------------------------------- file
    pub fn files(&self) -> impl Iterator<Item = &Node> {
        self.root.kid("Files").into_iter().flat_map(|f| f.kids.iter())
    }
    /// Đường dẫn thật của một file trong cây.
    pub fn real(&self, vpath: &str) -> PathBuf {
        let p = self.files().find(|f| f.get("name") == vpath && f.get("type") != "2").map_or(vpath, |f| f.get("path"));
        self.disk(p)
    }
    pub fn add_group(&mut self, vpath: &str) {
        if !vpath.is_empty() && !self.files().any(|f| f.get("name") == vpath) {
            self.root.at("Files").kids.push(Node::new("File", &[("name", vpath), ("path", ""), ("type", "2")]));
        }
    }
    pub fn add_path(&mut self, vpath: &str, path: &str) {
        let mut g = vpath;
        while let Some((d, _)) = g.rsplit_once('/') {
            self.add_group(d);
            g = d;
        }
        if !self.files().any(|f| f.get("name") == vpath) {
            self.root.at("Files").kids.push(Node::new("File", &[("name", vpath), ("path", path), ("type", "1")]));
        }
    }
    /// Thêm một file có sẵn trên máy vào nhóm. Lỗi nếu nhóm đã có file khác cùng tên.
    pub fn add_file(&mut self, group: &str, f: &Path) -> Result<()> {
        let n = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let v = if group.is_empty() { n } else { format!("{group}/{n}") };
        if self.files().any(|x| x.get("name") == v) {
            ensure!(self.real(&v) == any_case(normal(f)), "'{v}' already exists in the project ({}).", self.real(&v).display());
        }
        self.add_path(&v, &relative(&self.dir, f));
        Ok(())
    }
    /// Bỏ file hoặc cả nhóm khỏi project; trả về đường dẫn thật của các file đã bỏ.
    pub fn remove(&mut self, vpath: &str) -> Vec<PathBuf> {
        let pre = format!("{vpath}/");
        let hit = |f: &Node| f.get("name") == vpath || f.get("name").starts_with(&pre);
        let out = self.files().filter(|f| hit(f) && f.get("type") != "2").map(|f| self.disk(f.get("path"))).collect();
        self.root.at("Files").kids.retain(|f| !hit(f));
        out
    }
    pub fn rename(&mut self, vpath: &str, to: &str) -> Result<()> {
        ensure!(!to.trim().is_empty() && !to.contains(['/', '\\']) && to != "." && to != "..", "'{to}' is not a valid name.");
        let new = vpath.rsplit_once('/').map_or(to.to_string(), |(d, _)| format!("{d}/{to}"));
        ensure!(!self.files().any(|f| f.get("name") == new), "{to} already exists.");
        let old = self.real(vpath);
        let is_file = self.files().any(|f| f.get("name") == vpath && f.get("type") != "2");
        if is_file {
            let dst = old.with_file_name(to);
            // rename của Linux đè lên file có sẵn mà không hỏi
            ensure!(!dst.exists(), "{} already exists.", dst.display());
            std::fs::rename(&old, &dst)?;
            let rel = relative(&self.dir, &dst);
            for f in self.root.at("Files").kids.iter_mut().filter(|f| f.get("name") == vpath) {
                f.set("name", &new);
                f.set("path", &rel);
            }
        } else {
            let pre = format!("{vpath}/");
            for f in &mut self.root.at("Files").kids {
                let n = f.get("name").to_string();
                if n == vpath {
                    f.set("name", &new);
                } else if let Some(r) = n.strip_prefix(&pre) {
                    f.set("name", &format!("{new}/{r}"));
                }
            }
        }
        Ok(())
    }
    pub fn tree(&self) -> Vec<Entry> {
        fn put(v: &mut Vec<Entry>, pre: &str, rest: &str, dir: bool) {
            let (head, tail) = rest.split_once('/').map_or((rest, None), |(a, b)| (a, Some(b)));
            let path = if pre.is_empty() { head.to_string() } else { format!("{pre}/{head}") };
            let i = v.iter().position(|e| e.name == head).unwrap_or_else(|| {
                v.push(Entry { name: head.into(), path: path.clone(), dir: dir || tail.is_some(), kids: vec![] });
                v.len() - 1
            });
            if let Some(t) = tail {
                put(&mut v[i].kids, &path, t, dir);
            }
        }
        fn sort(v: &mut [Entry]) {
            v.sort_by_key(|e| (!e.dir, name_key(&e.name)));
            v.iter_mut().for_each(|e| sort(&mut e.kids));
        }
        let mut v = vec![];
        for f in self.files() {
            put(&mut v, "", f.get("name"), f.get("type") == "2");
        }
        sort(&mut v);
        v
    }
    fn excluded(&self, vpath: &str) -> bool {
        self.target().kid("ExcludeFile").is_some_and(|x| x.kids.iter().any(|f| f.get("name") == vpath || f.get("path") == vpath))
    }
    /// File được dịch (.c .s .cpp), đường dẫn tuyệt đối.
    pub fn sources(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self.by_ext(&["c", "s", "S", "asm", "cpp", "cc", "cxx"]);
        v.sort();
        v
    }
    pub fn by_ext(&self, ext: &[&str]) -> Vec<PathBuf> {
        self.files().filter(|f| f.get("type") != "2" && !self.excluded(f.get("name"))).map(|f| self.disk(f.get("path"))).filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| ext.contains(&e))).collect()
    }

    // ----------------------------------------------------------- component
    pub fn comps(&self) -> Vec<i64> {
        self.root.kid("Components").map_or(vec![], |c| c.kids.iter().filter_map(|n| n.get("id").parse().ok()).collect())
    }
    pub fn has(&self, id: i64) -> bool {
        self.comps().contains(&id)
    }
    /// Component id và những thứ nó cần mà project chưa có.
    fn wanted(&self, ix: &Index, id: i64) -> Vec<i64> {
        ix.deps(id).into_iter().chain([id]).filter(|&i| !self.has(i) && ix.comp(i).is_some()).collect()
    }
    /// File trong project sẽ bị đè nếu tick component hoặc thêm ví dụ mà chọn ghi đè.
    pub fn clash(&self, ix: &Index, root: &Path, id: i64, example: bool) -> Vec<String> {
        let ids = if example { ix.examples.iter().find(|e| e.id == id).map_or(vec![], |e| e.deps.iter().flat_map(|&d| self.wanted(ix, d)).collect()) } else { self.wanted(ix, id) };
        let mut src: Vec<PathBuf> = ids.into_iter().filter_map(|i| Some(repo_dir(root, "Components", i)?.join("src"))).collect();
        if example {
            src.extend(example_src(root, id));
        }
        let mut out = BTreeSet::new();
        for s in src {
            let mut fs = vec![];
            walk(&s, &mut fs);
            for f in fs {
                let rel = f.strip_prefix(&s).unwrap();
                let dst = any_case(self.dir.join(rel));
                if dst.exists() && std::fs::read(&dst).ok() != std::fs::read(&f).ok() {
                    out.insert(rel.to_string_lossy().into_owned());
                }
            }
        }
        out.into_iter().collect()
    }
    /// Tick một component cùng mọi thứ nó cần: chép file, thêm macro. over = false thì file đã có được giữ nguyên.
    /// Trả về tên các component phụ thuộc không có file trong kho nên không thêm được.
    pub fn check(&mut self, ix: &Index, root: &Path, id: i64, over: bool) -> Result<Vec<String>> {
        ensure!(!comp_files(root, id).is_empty(), "Component '{}' không có file trong kho (máy chủ CooCox đã đóng, bộ cài gốc không kèm), nên không thêm vào project được.", ix.comp(id).map_or("?", |c| &c.name));
        let mut lost = vec![];
        for i in self.wanted(ix, id) {
            let Some(c) = ix.comp(i) else { continue };
            let Some(src) = repo_dir(root, "Components", i).map(|d| d.join("src")) else {
                lost.push(c.name.clone());
                continue;
            };
            self.copy_tree(&src, over)?;
            let mut defs = self.list("Compile", "DefinedSymbols");
            for m in c.micro.split(',').map(str::trim).filter(|m| !m.is_empty()) {
                if !defs.iter().any(|d| d == m) {
                    defs.push(m.into());
                }
            }
            self.set_list("Compile", "DefinedSymbols", &defs);
            let v = &mut self.root.at("Components").kids;
            v.push(Node::new("Component", &[("id", &i.to_string()), ("name", &c.name), ("path", ""), ("type", "2")]));
            v.sort_by_key(|n| n.get("id").parse::<i64>().unwrap_or(0));
        }
        self.save()?;
        Ok(lost)
    }
    fn copy_tree(&mut self, src: &Path, over: bool) -> Result<()> {
        let mut fs = vec![];
        walk(src, &mut fs);
        for f in fs {
            let rel = f.strip_prefix(src).unwrap().to_string_lossy().into_owned();
            let dst = any_case(self.dir.join(&rel));
            if over || !dst.exists() {
                std::fs::create_dir_all(dst.parent().unwrap())?;
                std::fs::copy(&f, &dst)?;
            }
            self.add_path(&rel, &relative(&self.dir, &dst));
        }
        Ok(())
    }
    /// Component đang tick mà cần tới id.
    pub fn dependents<'a>(&self, ix: &'a Index, id: i64) -> Vec<&'a Component> {
        self.comps().into_iter().filter_map(|c| ix.comp(c)).filter(|c| c.deps.contains(&id)).collect()
    }
    /// Bỏ tick: gỡ file khỏi project, xóa trên đĩa nếu còn y nguyên bản trong kho.
    pub fn uncheck(&mut self, ix: &Index, root: &Path, id: i64) -> Result<()> {
        self.root.at("Components").kids.retain(|n| n.get("id") != id.to_string());
        if let Some(src) = repo_dir(root, "Components", id).map(|d| d.join("src")) {
            let mut fs = vec![];
            walk(&src, &mut fs);
            for f in fs {
                let rel = f.strip_prefix(&src).unwrap().to_string_lossy().into_owned();
                let dst = self.dir.join(&rel);
                if std::fs::read(&dst).ok() == std::fs::read(&f).ok() {
                    let _ = std::fs::remove_file(&dst);
                }
                self.root.at("Files").kids.retain(|n| n.get("name") != rel);
                let mut d = rel.as_str();
                while let Some((p, _)) = d.rsplit_once('/') {
                    let pre = format!("{p}/");
                    if !self.files().any(|n| n.get("name").starts_with(&pre)) {
                        self.root.at("Files").kids.retain(|n| n.get("name") != p);
                        let _ = std::fs::remove_dir(self.dir.join(p));
                    }
                    d = p;
                }
            }
        }
        let keep: BTreeSet<&str> = self.comps().iter().filter_map(|c| ix.comp(*c)).flat_map(|c| c.micro.split(',').map(str::trim)).collect();
        let gone: Vec<&str> = ix.comp(id).map_or(vec![], |c| c.micro.split(',').map(str::trim).collect());
        let defs: Vec<String> = self.list("Compile", "DefinedSymbols").into_iter().filter(|d| !gone.contains(&d.as_str()) || keep.contains(d.as_str())).collect();
        self.set_list("Compile", "DefinedSymbols", &defs);
        self.save()
    }
    /// Thêm một ví dụ vào project (file của ví dụ và component nó cần).
    pub fn add_example(&mut self, ix: &Index, root: &Path, ex: i64, over: bool) -> Result<Vec<String>> {
        let src = example_src(root, ex).context("Ví dụ này không có file trong kho.")?;
        let mut lost = vec![];
        for d in ix.examples.iter().find(|e| e.id == ex).map_or(vec![], |e| e.deps.clone()) {
            if self.has(d) {
                continue;
            }
            match self.check(ix, root, d, over) {
                Ok(v) => lost.extend(v),
                Err(_) if comp_files(root, d).is_empty() => lost.extend(ix.comp(d).map(|c| c.name.clone())),
                Err(e) => return Err(e),
            }
        }
        self.copy_tree(&src, over)?;
        self.save()?;
        Ok(lost)
    }
}
fn example_src(root: &Path, id: i64) -> Option<PathBuf> {
    let d = repo_dir(root, "Examples", id)?;
    Some(if d.join("src").is_dir() { d.join("src") } else { d })
}

/// Đường dẫn trong cây project của các file thuộc một component.
pub fn comp_files(root: &Path, id: i64) -> Vec<String> {
    let mut fs = vec![];
    let Some(src) = repo_dir(root, "Components", id).map(|d| d.join("src")) else { return vec![] };
    walk(&src, &mut fs);
    fs.iter().filter_map(|f| Some(f.strip_prefix(&src).ok()?.to_string_lossy().into_owned())).collect()
}
pub fn example_dir(root: &Path, id: i64) -> Option<PathBuf> {
    repo_dir(root, "Examples", id)
}
/// Nội dung trang mô tả của component, đã bỏ thẻ HTML.
pub fn component_doc(root: &Path, id: i64) -> Option<String> {
    let d = repo_dir(root, "Components", id)?.join("doc");
    let s = std::fs::read(d.join("main.html")).or_else(|_| std::fs::read(d.join("description.html"))).ok()?;
    Some(plain_html(&String::from_utf8_lossy(&s)))
}

pub fn plain_html(s: &str) -> String {
    let (mut out, mut tag, mut skip) = (String::new(), None::<String>, false);
    for c in s.chars() {
        match (&mut tag, c) {
            (None, '<') => tag = Some(String::new()),
            (Some(t), '>') => {
                let t = t.trim().to_lowercase();
                let name: String = t.trim_start_matches('/').chars().take_while(|c| c.is_alphanumeric()).collect();
                match name.as_str() {
                    "style" | "script" | "head" | "title" => skip = !t.starts_with('/'),
                    "br" | "p" | "div" | "tr" | "h1" | "h2" | "h3" | "h4" | "ul" | "table" if !out.ends_with("\n\n") => out.push('\n'),
                    "li" if !t.starts_with('/') => out += "\n  \u{2022} ",
                    "td" if t.starts_with('/') => out += "   ",
                    _ => {}
                }
                tag = None;
            }
            (Some(t), c) => t.push(c),
            (None, _) if skip => {}
            (None, '\r' | '\n' | '\t' | ' ') => {
                if !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
            }
            (None, c) => out.push(c),
        }
    }
    let s = out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&");
    s.trim().to_string()
}

fn list_attr(l: &str) -> (&'static str, &'static str) {
    match l {
        "Includepaths" => ("Includepath", "path"),
        "DefinedSymbols" => ("Define", "name"),
        "ExcludeFile" => ("File", "name"),
        _ => ("Libset", "path"),
    }
}
fn user(name: &str, kind: &str) -> Node {
    Node::new("UserRun", &[("name", name), ("type", kind), ("checked", "0"), ("value", "")])
}
pub fn num(s: &str) -> Option<u32> {
    let s = s.trim();
    s.strip_prefix("0x").or(s.strip_prefix("0X")).map_or_else(|| s.parse().ok(), |h| u32::from_str_radix(h, 16).ok())
}

/// Bỏ "." và ".." khỏi đường dẫn mà không cần file tồn tại.
pub fn normal(p: &Path) -> PathBuf {
    let mut o = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                o.pop();
            }
            std::path::Component::CurDir => {}
            c => o.push(c),
        }
    }
    o
}
/// Đường dẫn của f tính từ base, dùng "/" và "..".
pub fn relative(base: &Path, f: &Path) -> String {
    let (b, f) = (normal(base), normal(f));
    let n = b.components().zip(f.components()).take_while(|(a, b)| a == b).count();
    let mut v = vec!["..".to_string(); b.components().count() - n];
    v.extend(f.components().skip(n).map(|c| c.as_os_str().to_string_lossy().into_owned()));
    v.join("/")
}
