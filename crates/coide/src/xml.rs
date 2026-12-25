//! Cây XML tối giản để đọc/ghi .coproj mà không làm mất phần tử lạ.
use anyhow::{Context, Result};
use quick_xml::{events::Event, Reader};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<Node>,
    pub text: String,
}

impl Node {
    pub fn new(tag: &str, attrs: &[(&str, &str)]) -> Self {
        Node { tag: tag.into(), attrs: attrs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), kids: vec![], text: String::new() }
    }
    pub fn with(mut self, kids: Vec<Node>) -> Self {
        self.kids = kids;
        self
    }
    pub fn get(&self, k: &str) -> &str {
        self.attrs.iter().find(|a| a.0 == k).map_or("", |a| &a.1)
    }
    pub fn set(&mut self, k: &str, v: &str) {
        match self.attrs.iter_mut().find(|a| a.0 == k) {
            Some(a) => a.1 = v.into(),
            None => self.attrs.push((k.into(), v.into())),
        }
    }
    pub fn kid(&self, tag: &str) -> Option<&Node> {
        self.kids.iter().find(|n| n.tag == tag)
    }
    /// Phần tử con theo tên, tạo mới nếu chưa có.
    pub fn at(&mut self, tag: &str) -> &mut Node {
        let i = self.kids.iter().position(|n| n.tag == tag).unwrap_or_else(|| {
            self.kids.push(Node::new(tag, &[]));
            self.kids.len() - 1
        });
        &mut self.kids[i]
    }
    pub fn all<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a Node> {
        self.kids.iter().filter(move |n| n.tag == tag)
    }

    pub fn parse(s: &str) -> Result<Node> {
        let mut r = Reader::from_str(s);
        let mut st = vec![Node::default()];
        loop {
            let ev = r.read_event()?;
            let empty = matches!(ev, Event::Empty(_));
            match ev {
                Event::Start(e) | Event::Empty(e) => {
                    let mut n = Node::new(e.name().as_ref(), &[]);
                    for a in e.attributes() {
                        let a = a?;
                        let v = a.value.to_string();
                        n.attrs.push((a.key.as_ref().to_string(), quick_xml::escape::unescape(&v).map(|v| v.into_owned()).unwrap_or(v)));
                    }
                    if empty {
                        st.last_mut().unwrap().kids.push(n);
                    } else {
                        st.push(n);
                    }
                }
                Event::End(_) => {
                    let mut n = st.pop().unwrap();
                    if !n.kids.is_empty() || n.text.trim().is_empty() {
                        n.text.clear();
                    }
                    st.last_mut().context("XML thừa thẻ đóng")?.kids.push(n);
                }
                Event::Text(t) => st.last_mut().unwrap().text += t.as_ref(),
                Event::CData(t) => st.last_mut().unwrap().text += t.as_ref(),
                Event::GeneralRef(t) => {
                    let e = format!("&{};", AsRef::<str>::as_ref(&t));
                    st.last_mut().unwrap().text += &quick_xml::escape::unescape(&e).unwrap_or_default();
                }
                Event::Eof => break,
                _ => {}
            }
        }
        anyhow::ensure!(st.len() == 1, "XML thiếu thẻ đóng");
        st.pop().unwrap().kids.pop().context("XML rỗng")
    }

    pub fn to_xml(&self) -> String {
        let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n");
        self.put(&mut s, 0);
        s
    }
    fn put(&self, s: &mut String, lv: usize) {
        *s += &"  ".repeat(lv);
        *s += &format!("<{}", self.tag);
        for (k, v) in &self.attrs {
            *s += &format!(" {k}=\"{}\"", quick_xml::escape::escape(v.as_str()));
        }
        if self.kids.is_empty() && !self.text.trim().is_empty() {
            *s += &format!(">{}</{}>", quick_xml::escape::escape(self.text.trim()), self.tag);
        } else if self.kids.is_empty() {
            *s += "/>";
        } else {
            *s += ">\n";
            for k in &self.kids {
                k.put(s, lv + 1);
            }
            *s += &format!("{}</{}>", "  ".repeat(lv), self.tag);
        }
        *s += "\n";
    }
}
