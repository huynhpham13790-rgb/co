//! Chuyển cơ sở dữ liệu của CoIDE thành index.json. Chỉ đọc chip và thư viện;
//! bảng người dùng (có email, số điện thoại thật) không bao giờ được đọc.
use anyhow::Result;
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::{collections::BTreeSet, path::Path};

#[derive(Serialize, Default)]
pub struct Index {
    pub mcus: Vec<Mcu>,
    pub components: Vec<Component>,
    pub examples: Vec<Example>,
    pub boards: Vec<Board>,
}
#[derive(Serialize)]
pub struct Mcu {
    pub id: i64,
    pub name: String,
    pub series: String,
    pub family: String,
    pub manufacturer: String,
    pub description: String,
    pub features: Vec<String>,
    pub mem: serde_json::Value,
    pub micro: String,
}
#[derive(Serialize)]
pub struct Component {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub layer: i64,
    pub kind: i64,
    pub micro: String,
    pub version: String,
    /// Do chính CooCox phát hành; còn lại CoIDE hỏi xác nhận trước khi thêm.
    pub official: bool,
    pub category: String,
    pub subcategory: String,
    pub deps: Vec<i64>,
    pub mcus: Vec<i64>,
    pub examples: Vec<i64>,
}
#[derive(Serialize)]
pub struct Example {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub kind: i64,
    pub deps: Vec<i64>,
}
#[derive(Serialize)]
pub struct Board {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub manufacturer: String,
    pub mcu: i64,
    pub components: Vec<i64>,
    pub examples: Vec<i64>,
}

fn ids(c: &Connection, sql: &str, id: i64) -> Result<Vec<i64>> {
    let mut s = c.prepare_cached(sql)?;
    let v = s.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
    Ok(v)
}
fn text(r: &rusqlite::Row, i: usize) -> rusqlite::Result<String> {
    let s: String = r.get::<_, Option<String>>(i)?.unwrap_or_default();
    // nhiều ô được lưu dưới dạng chuỗi JSON
    Ok(serde_json::from_str::<String>(&s).unwrap_or(s))
}

pub fn export(path: &Path) -> Result<Index> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut out = Index::default();
    let mut s = c.prepare(
        "select m.id,m.name,s.seriesName,f.familyName,u.name,m.description,m.keyParameter,m.memInfo,m.micro from mcu m
         join mcuseries s on s.id=m.seriesId join mcufamily f on f.id=s.familyId join mcumanufacturer u on u.id=f.manufacturerId order by u.name,s.seriesName,m.name",
    )?;
    out.mcus = s
        .query_map([], |r| {
            let mem: String = r.get(7)?;
            let kp: String = r.get(6)?;
            Ok(Mcu {
                id: r.get(0)?,
                name: text(r, 1)?,
                series: text(r, 2)?,
                family: text(r, 3)?,
                manufacturer: text(r, 4)?,
                description: text(r, 5)?,
                features: serde_json::from_str(&kp).unwrap_or_default(),
                mem: serde_json::from_str(&mem).unwrap_or(serde_json::Value::String(mem)),
                micro: text(r, 8)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;

    let mut s = c.prepare(
        "select c.id,c.name,c.description,c.Layer_id,c.type,c.micro,c.version,c.authorId=2,
           (select k.name from component_has_category h join category k on k.id=h.categoryId where h.componentId=c.id limit 1),
           (select k.name from component_has_subcategory h join subcategory k on k.id=h.subcategoryId where h.componentId=c.id limit 1)
         from component c order by c.id",
    )?;
    out.components = s
        .query_map([], |r| {
            Ok(Component {
                id: r.get(0)?,
                name: text(r, 1)?,
                description: text(r, 2)?,
                layer: r.get(3)?,
                kind: r.get(4)?,
                micro: text(r, 5)?,
                version: text(r, 6)?,
                official: r.get(7)?,
                category: text(r, 8)?,
                subcategory: text(r, 9)?,
                deps: vec![],
                mcus: vec![],
                examples: vec![],
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    for k in &mut out.components {
        k.deps = ids(&c, "select childComponentId from component_depends_component where parentComponentId=? order by 1", k.id)?;
        k.examples = ids(&c, "select exampleId from component_has_example where componentId=? order by 1", k.id)?;
        let mut m = BTreeSet::new();
        for q in [
            "select mcuId from component_supports_mcu where componentId=?",
            "select m.id from mcu m join component_supports_mcuseries x on x.mcuSeriesId=m.seriesId where x.componentId=?",
            "select m.id from mcu m join mcuseries s on s.id=m.seriesId join component_supports_mcufamily x on x.mcuFamilyId=s.familyId where x.componentId=?",
        ] {
            m.extend(ids(&c, q, k.id)?);
        }
        k.mcus = m.into_iter().collect();
    }

    let mut s = c.prepare("select id,name,description,type from example order by id")?;
    out.examples = s
        .query_map([], |r| Ok(Example { id: r.get(0)?, name: text(r, 1)?, description: text(r, 2)?, kind: r.get(3)?, deps: vec![] }))?
        .collect::<rusqlite::Result<_>>()?;
    for e in &mut out.examples {
        e.deps = ids(&c, "select componentId from example_depends_component where exampleId=? order by 1", e.id)?;
    }

    let mut s = c.prepare(
        "select b.id,b.name,b.description,(select f.name from board_has_category h join boardmanufactuer f on f.id=h.boardManufactuerId where h.boardId=b.id limit 1),
           coalesce((select mcuId from board_supports_mcu h where h.boardId=b.id limit 1),0) from board b order by b.name",
    )?;
    out.boards = s
        .query_map([], |r| Ok(Board { id: r.get(0)?, name: text(r, 1)?, description: text(r, 2)?, manufacturer: text(r, 3)?, mcu: r.get(4)?, components: vec![], examples: vec![] }))?
        .collect::<rusqlite::Result<_>>()?;
    for b in &mut out.boards {
        b.components = ids(&c, "select componentId from board_has_component where boardId=? order by 1", b.id)?;
        b.examples = ids(&c, "select exampleId from board_has_example where boardId=? order by 1", b.id)?;
    }
    Ok(out)
}
