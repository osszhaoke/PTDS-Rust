use crate::{Error, Result};
use quick_xml::{NsReader, events::Event, name::ResolveResult};
use std::collections::BTreeMap;
pub const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub const PKG: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
fn bad() -> Error {
    Error::new("WORKBOOK_XML")
}
#[derive(Default)]
pub struct Node {
    pub name: String,
    pub ns: String,
    pub attrs: BTreeMap<String, String>,
    pub text: String,
    pub children: Vec<Node>,
}
impl Node {
    pub fn named<'a>(&'a self, ns: &'a str, s: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children
            .iter()
            .filter(move |n| n.ns == ns && n.name == s)
    }
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children
            .iter()
            .find(|n| n.ns == MAIN && n.name == name)
    }
    pub fn attr(&self, name: &str) -> &str {
        self.attrs.get(name).map(String::as_str).unwrap_or("")
    }
    pub fn string(&self) -> String {
        let mut v = String::new();
        for n in &self.children {
            if n.ns != MAIN {
                continue;
            }
            if n.name == "t" {
                v.push_str(&n.text)
            } else if n.name == "r" {
                for t in n.named(MAIN, "t") {
                    v.push_str(&t.text)
                }
            }
        }
        v
    }
}
pub fn parse(data: &[u8]) -> Result<Node> {
    let text = std::str::from_utf8(data).map_err(|_| bad())?;
    if text.contains('\0') {
        return Err(bad());
    }
    let mut reader = NsReader::from_str(text);
    reader.config_mut().expand_empty_elements = true;
    let mut stack = vec![Node::default()];
    let mut count = 0;
    loop {
        match reader.read_event().map_err(|_| bad())? {
            Event::Start(tag) => {
                count += 1;
                if count > 100000 || stack.len() >= 40 {
                    return Err(Error::new("WORKBOOK_XML_LIMIT"));
                }
                let (binding, local) = reader.resolver().resolve_element(tag.name());
                let ns = match binding {
                    ResolveResult::Bound(n) => n.0,
                    ResolveResult::Unbound => "",
                    _ => return Err(bad()),
                };
                let mut n = Node {
                    name: local.as_ref().into(),
                    ns: ns.into(),
                    ..Default::default()
                };
                for attr in tag.attributes() {
                    let a = attr.map_err(|_| bad())?;
                    let raw = a.key.as_ref();
                    if raw == "xmlns" || raw.starts_with("xmlns:") {
                        continue;
                    }
                    let (ns, local) = reader.resolver().resolve_attribute(a.key);
                    let k = match ns {
                        ResolveResult::Bound(b) if b.0 == REL => format!("r:{}", local.as_ref()),
                        ResolveResult::Unbound => local.as_ref().into(),
                        ResolveResult::Bound(_) => continue,
                        _ => return Err(bad()),
                    };
                    #[allow(deprecated)]
                    let v = a.unescape_value().map_err(|_| bad())?.into_owned();
                    if n.attrs.len() > 64 || v.len() > 4096 || n.attrs.insert(k, v).is_some() {
                        return Err(bad());
                    }
                }
                stack.push(n);
            }
            Event::End(_) => {
                if stack.len() < 2 {
                    return Err(bad());
                }
                let n = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(n);
            }
            Event::Text(t) => stack.last_mut().unwrap().text.push_str(&t.into_inner()),
            Event::CData(t) => stack.last_mut().unwrap().text.push_str(&t.into_inner()),
            Event::GeneralRef(r) => {
                let c = match r.resolve_char_ref().map_err(|_| bad())? {
                    Some(c) => c,
                    None => match r.into_inner().as_ref() {
                        "amp" => '&',
                        "lt" => '<',
                        "gt" => '>',
                        "quot" => '"',
                        "apos" => '\'',
                        _ => return Err(bad()),
                    },
                };
                stack.last_mut().unwrap().text.push(c)
            }
            Event::DocType(_) | Event::PI(_) => return Err(bad()),
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 || !stack[0].text.trim().is_empty() || stack[0].children.len() != 1 {
        return Err(bad());
    }
    Ok(stack.pop().unwrap().children.pop().unwrap())
}
