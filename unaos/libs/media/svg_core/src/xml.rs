//! An XML 1.0 tokenizer and tree builder sufficient for SVG: elements, attributes (with attribute-value
//! normalization, XML 1.0 §3.3.3), character and entity references (the five predefined entities, numeric
//! references, and general entities declared in the DOCTYPE internal subset — whose replacement text may itself
//! contain markup, which is re-parsed in place, §4.4), CDATA sections, comments, processing instructions, and
//! Namespaces in XML 1.0 (prefix scoping, default namespace). Not a validating parser: the DTD is read only for
//! its `<!ENTITY>` declarations. Malformed input yields `Error::Malformed`, never a panic.

use crate::budget::{Budget, Meter};
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub const NS_SVG: &str = "http://www.w3.org/2000/svg";
pub const NS_XLINK: &str = "http://www.w3.org/1999/xlink";
pub const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ns {
    None,
    Svg,
    Xlink,
    Xml,
    Other,
}

fn ns_of(uri: &str) -> Ns {
    match uri {
        NS_SVG => Ns::Svg,
        NS_XLINK => Ns::Xlink,
        NS_XML => Ns::Xml,
        "" => Ns::None,
        _ => Ns::Other,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attr {
    pub ns: Ns,
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Root,
    Element { ns: Ns, name: String },
    Text(String),
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: Kind,
    pub attrs: Vec<Attr>,
    pub children: Vec<usize>,
    pub parent: Option<usize>,
}

impl Node {
    pub fn name(&self) -> &str {
        match &self.kind {
            Kind::Element { name, .. } => name,
            _ => "",
        }
    }
    pub fn is_svg(&self, n: &str) -> bool {
        matches!(&self.kind, Kind::Element { ns: Ns::Svg, name } if name == n)
    }
    pub fn is_svg_element(&self) -> bool {
        matches!(&self.kind, Kind::Element { ns: Ns::Svg, .. })
    }
    /// An attribute in no namespace (the SVG attributes).
    pub fn attr(&self, n: &str) -> Option<&str> {
        self.attrs.iter().rev().find(|a| a.ns == Ns::None && a.name == n).map(|a| a.value.as_str())
    }
    pub fn set_attr(&mut self, n: &str, v: &str) {
        if let Some(a) = self.attrs.iter_mut().find(|a| a.ns == Ns::None && a.name == n) {
            a.value = v.to_string();
        } else {
            self.attrs.push(Attr { ns: Ns::None, name: n.to_string(), value: v.to_string() });
        }
    }
    /// `href` (SVG 2) or `xlink:href` (SVG 1.1); SVG 2 says plain `href` wins when both are present.
    pub fn href(&self) -> Option<&str> {
        self.attr("href")
            .or_else(|| self.attrs.iter().find(|a| a.ns == Ns::Xlink && a.name == "href").map(|a| a.value.as_str()))
    }
    pub fn text(&self) -> Option<&str> {
        match &self.kind {
            Kind::Text(t) => Some(t),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Document {
    pub nodes: Vec<Node>,
    pub ids: BTreeMap<String, usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Malformed(&'static str),
    NotUtf8,
    TooDeep,
    TooLarge,
}

const MAX_DEPTH: usize = 256;
const MAX_ENTITY_DEPTH: usize = 8;
const MAX_EXPANSION: usize = 4 << 20;
/// A tag's attributes that are looked through for each one more; a drawing's or a model's tag has fewer.
const WALKED: usize = 16;
/// Entities declared; HTML's own set is 253.
const MAX_ENTITIES: usize = 4096;
/// Entity text may be this many times the file (and 64 KiB): Illustrator's namespaces are read once each.
const MAX_FACTOR: usize = 8;

struct Parser<'m> {
    m: &'m Meter,
    nodes: Vec<Node>,
    stack: Vec<usize>,
    /// Namespace bindings in scope: (prefix, uri, depth-of-stack when bound).
    bindings: Vec<(String, String, usize)>,
    /// The places of all of `bindings`, by prefix and then by place, while `sorted`: made when a tag has to look among more than [`WALKED`].
    by_prefix: Vec<usize>,
    sorted: bool,
    entities: BTreeMap<String, Rc<String>>,
    /// Entity text read so far, at every level it was read at, and the most there may be.
    most: usize,
    expanded: usize, qnames: bool, // VUGPHOTOCROPMETAXMP (SR631): `qnames` set by `Document::parse_qualified` alone
}

impl Document {
    pub fn parse(bytes: &[u8]) -> Result<Document, Error> { Self::parse_with(bytes, false) } // VUGPHOTOCROPMETAXMP (SR631): the default parse, unchanged
    fn parse_with(bytes: &[u8], qnames: bool) -> Result<Document, Error> { Self::parse_in(bytes, qnames, &Meter::owned(Budget { mem: Budget::unstated().mem.max(if cfg!(target_os = "none") { 0 } else { 1 << 30 }), work: 1 << 34, ..Budget::unstated() })) }
    /// [`Document::parse`] within a budget (`TooLarge` past it): the bytes read, the nodes and attributes made (a
    /// four-byte `<a/>` is some 300 bytes in memory), and the namespace bindings and attribute names searched.
    pub fn parse_in(bytes: &[u8], qnames: bool, m: &Meter) -> Result<Document, Error> {
        if !m.spend_n(bytes.len(), 4) {
            return Err(Error::TooLarge);
        }
        let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        let s = core::str::from_utf8(bytes).map_err(|_| Error::NotUtf8)?;
        let mut p = Parser {
            m,
            nodes: alloc::vec![Node { kind: Kind::Root, attrs: Vec::new(), children: Vec::new(), parent: None }],
            stack: alloc::vec![0],
            bindings: alloc::vec![
                ("xml".to_string(), NS_XML.to_string(), 0),
                ("xlink".to_string(), NS_XLINK.to_string(), 0)
            ],
            by_prefix: Vec::new(),
            sorted: false,
            entities: BTreeMap::new(),
            most: bytes.len().saturating_mul(MAX_FACTOR).saturating_add(64 << 10).min(MAX_EXPANSION).min(m.budget.mem / 4),
            expanded: 0, qnames, // VUGPHOTOCROPMETAXMP (SR631)
        };
        p.content(s, 0)?;
        let mut ids = BTreeMap::new();
        for (i, n) in p.nodes.iter().enumerate() {
            if let Some(id) = n.attr("id") {
                if !m.spend_n(id.len(), 40) || !m.hold(64) {
                    return Err(Error::TooLarge);
                }
                if !ids.contains_key(id) {
                    ids.insert(m.text(id).ok_or(Error::TooLarge)?, i);
                }
            }
        }
        Ok(Document { nodes: p.nodes, ids })
    }

    pub fn root_element(&self) -> Option<usize> {
        self.nodes[0].children.iter().copied().find(|&c| matches!(self.nodes[c].kind, Kind::Element { .. }))
    }

    pub fn by_id(&self, id: &str) -> Option<usize> {
        self.ids.get(id).copied()
    }

    /// Element children of `n`.
    pub fn elements(&self, n: usize) -> impl Iterator<Item = usize> + '_ {
        self.nodes[n].children.iter().copied().filter(|&c| matches!(self.nodes[c].kind, Kind::Element { .. }))
    }

    pub fn is_ancestor(&self, anc: usize, mut n: usize) -> bool {
        while let Some(p) = self.nodes[n].parent {
            if p == anc {
                return true;
            }
            n = p;
        }
        false
    }
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':') || (c as u32) > 0x7f
}

impl Parser<'_> {
    fn cur(&self) -> usize {
        *self.stack.last().unwrap()
    }

    /// A node of `n` more bytes; `TooLarge` past the budget.
    fn node(&mut self, n: usize) -> Result<(), Error> {
        let (m, cur) = (self.m, self.cur());
        let ok = m.spend(300) && m.hold(core::mem::size_of::<Node>() + 16 + n) && m.grow(&mut self.nodes, 1) && m.grow(&mut self.nodes[cur].children, 1);
        if ok { Ok(()) } else { Err(Error::TooLarge) }
    }

    fn text(&self, t: &str) -> Result<String, Error> {
        self.m.text(t).ok_or(Error::TooLarge)
    }

    /// The entity's text, counted for being read once more: at every level, so what entities in entities come to is held
    /// to a few times the file, however they are nested (SR10662).
    fn entity(&mut self, name: &str) -> Result<Rc<String>, Error> {
        if !self.m.spend_n(name.len(), 4) {
            return Err(Error::TooLarge);
        }
        let v = self.entities.get(name).cloned().ok_or(Error::Malformed("undeclared entity"))?;
        self.expanded += v.len() + 16;
        if self.expanded > self.most || !self.m.spend_n(v.len() + 16, 8) {
            return Err(Error::TooLarge);
        }
        Ok(v)
    }

    fn push_text(&mut self, t: &str) -> Result<(), Error> {
        if t.is_empty() {
            return Ok(());
        }
        let cur = self.cur();
        if let Some(&last) = self.nodes[cur].children.last() {
            if let Kind::Text(s) = &mut self.nodes[last].kind {
                return if self.m.append(s, t) && self.m.hold(t.len()) { Ok(()) } else { Err(Error::TooLarge) };
            }
        }
        self.node(32)?;
        let id = self.nodes.len();
        let t = self.text(t)?;
        self.nodes.push(Node { kind: Kind::Text(t), attrs: Vec::new(), children: Vec::new(), parent: Some(cur) });
        self.nodes[cur].children.push(id);
        Ok(())
    }

    fn content(&mut self, s: &str, edepth: usize) -> Result<(), Error> {
        if edepth > MAX_ENTITY_DEPTH {
            return Err(Error::TooDeep);
        }
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let next = b[i..].iter().position(|&c| c == b'<' || c == b'&').map(|p| i + p).unwrap_or(b.len());
            if next > i {
                if self.stack.len() > 1 {
                    self.push_text(&s[i..next])?;
                }
                i = next;
                continue;
            }
            if b[i] == b'&' {
                let end = s[i..].find(';').ok_or(Error::Malformed("unterminated reference"))? + i;
                let name = &s[i + 1..end];
                i = end + 1;
                if let Some(c) = char_ref(name) {
                    let mut buf = [0u8; 4];
                    if self.stack.len() > 1 {
                        self.push_text(c.encode_utf8(&mut buf))?;
                    }
                } else if let Some(t) = predefined(name) {
                    if self.stack.len() > 1 {
                        self.push_text(t)?;
                    }
                } else {
                    let v = self.entity(name)?;
                    self.content(&v, edepth + 1)?;
                }
                continue;
            }
            // '<'
            let rest = &s[i..];
            if rest.starts_with("<!--") {
                let e = rest[4..].find("-->").ok_or(Error::Malformed("unterminated comment"))?;
                i += 4 + e + 3;
            } else if rest.starts_with("<![CDATA[") {
                let e = rest[9..].find("]]>").ok_or(Error::Malformed("unterminated CDATA"))?;
                if self.stack.len() > 1 {
                    self.push_text(&rest[9..9 + e])?;
                }
                i += 9 + e + 3;
            } else if rest.starts_with("<!DOCTYPE") {
                i += self.doctype(rest)?;
            } else if rest.starts_with("<?") {
                let e = rest.find("?>").ok_or(Error::Malformed("unterminated PI"))?;
                i += e + 2;
            } else if rest.starts_with("</") {
                let e = rest.find('>').ok_or(Error::Malformed("unterminated end tag"))?;
                let name = rest[2..e].trim();
                if self.stack.len() <= 1 {
                    return Err(Error::Malformed("end tag without start"));
                }
                let top = self.cur();
                let open = self.qname_of(top);
                if open != name {
                    return Err(Error::Malformed("mismatched end tag"));
                }
                self.close_top();
                i += e + 1;
            } else {
                i += self.start_tag(rest, edepth)?;
            }
        }
        Ok(())
    }

    fn qname_of(&self, n: usize) -> String {
        // The raw qualified name is kept in a private attribute slot for end-tag matching.
        self.nodes[n].attrs.iter().find(|a| a.ns == Ns::Other && a.name == "\u{0}qname").map(|a| a.value.clone()).unwrap_or_default()
    }

    fn close_top(&mut self) {
        let depth = self.stack.len();
        // The deepest are the last: taken off the end, not searched for (SR10651).
        while self.bindings.last().is_some_and(|b| b.2 >= depth) {
            self.bindings.pop();
            self.sorted = false;
        }
        let top = self.stack.pop().unwrap();
        if !(self.qnames && matches!(self.nodes[top].kind, Kind::Element { ns: Ns::Other, .. })) { self.nodes[top].attrs.retain(|a| !(a.ns == Ns::Other && a.name == "\u{0}qname")); } // VUGPHOTOCROPMETAXMP (SR631): a foreign element of a qualified parse keeps its qname
    }

    fn doctype(&mut self, s: &str) -> Result<usize, Error> {
        // <!DOCTYPE name ExternalID? [ internal subset ]? >
        let b = s.as_bytes();
        let mut i = 9;
        let mut quote = 0u8;
        while i < b.len() {
            let c = b[i];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'[' {
                let len = self.internal_subset(&s[i + 1..])?;
                i += 1 + len;
                continue;
            } else if c == b'>' {
                return Ok(i + 1);
            }
            i += 1;
        }
        Err(Error::Malformed("unterminated DOCTYPE"))
    }

    /// Reads declarations up to the closing ']'; returns bytes consumed including it.
    fn internal_subset(&mut self, s: &str) -> Result<usize, Error> {
        let mut i = 0;
        let b = s.as_bytes();
        while i < b.len() {
            let rest = &s[i..];
            if rest.starts_with(']') {
                return Ok(i + 1);
            } else if rest.starts_with("<!--") {
                let e = rest[4..].find("-->").ok_or(Error::Malformed("unterminated comment"))?;
                i += 4 + e + 3;
            } else if rest.starts_with("<!ENTITY") {
                let mut j = 8;
                let rb = rest.as_bytes();
                while j < rb.len() && rb[j].is_ascii_whitespace() {
                    j += 1;
                }
                let param = j < rb.len() && rb[j] == b'%';
                if param {
                    j += 1;
                    while j < rb.len() && rb[j].is_ascii_whitespace() {
                        j += 1;
                    }
                }
                let ns = j;
                while j < rb.len() && !rb[j].is_ascii_whitespace() {
                    j += 1;
                }
                let name = &rest[ns..j];
                while j < rb.len() && rb[j].is_ascii_whitespace() {
                    j += 1;
                }
                let mut value = None;
                if j < rb.len() && (rb[j] == b'"' || rb[j] == b'\'') {
                    let q = rb[j];
                    let e = rb[j + 1..].iter().position(|&c| c == q).ok_or(Error::Malformed("unterminated entity value"))?;
                    value = Some(&rest[j + 1..j + 1 + e]);
                    j += e + 2;
                }
                let e = rest[j..].find('>').ok_or(Error::Malformed("unterminated ENTITY"))?;
                if let (false, Some(v)) = (param, value) {
                    // Character references in an entity value are expanded at declaration (§4.5).
                    if self.entities.len() >= MAX_ENTITIES || !self.m.spend(400) || !self.m.spend_n(name.len(), 40) || !self.m.hold(160) {
                        return Err(Error::TooLarge);
                    }
                    // The first declaration of a name is the one that counts.
                    if !self.entities.contains_key(name) {
                        let v = self.m.string(v.len()).map(|to| expand_char_refs(v, to)).filter(|v| self.m.hold(v.capacity())).ok_or(Error::TooLarge)?;
                        let name = self.text(name)?;
                        self.entities.insert(name, Rc::new(v));
                    }
                }
                i += j + e + 1;
            } else if rest.starts_with("<!") || rest.starts_with("<?") {
                // Other declarations: skip honouring quotes.
                let rb = rest.as_bytes();
                let mut j = 2;
                let mut q = 0u8;
                while j < rb.len() {
                    let c = rb[j];
                    if q != 0 {
                        if c == q {
                            q = 0;
                        }
                    } else if c == b'"' || c == b'\'' {
                        q = c;
                    } else if c == b'>' {
                        break;
                    }
                    j += 1;
                }
                i += j + 1;
            } else {
                i += rest.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            }
        }
        Err(Error::Malformed("unterminated internal subset"))
    }

    fn start_tag(&mut self, s: &str, _edepth: usize) -> Result<usize, Error> {
        let b = s.as_bytes();
        let mut i = 1;
        let ns_start = i;
        while i < b.len() && is_name_char(s[i..].chars().next().unwrap()) {
            i += s[i..].chars().next().unwrap().len_utf8();
        }
        let qname = &s[ns_start..i];
        if qname.is_empty() {
            return Err(Error::Malformed("bad start tag"));
        }
        let (mut raw_attrs, mut names) = (Vec::<(String, String)>::new(), qname.len());
        let self_closing;
        loop {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= b.len() {
                return Err(Error::Malformed("unterminated start tag"));
            }
            if b[i] == b'>' {
                self_closing = false;
                i += 1;
                break;
            }
            if b[i] == b'/' {
                if b.get(i + 1) != Some(&b'>') {
                    return Err(Error::Malformed("bad empty-element tag"));
                }
                self_closing = true;
                i += 2;
                break;
            }
            let an = i;
            while i < b.len() && is_name_char(s[i..].chars().next().unwrap()) {
                i += s[i..].chars().next().unwrap().len_utf8();
            }
            let aname = &s[an..i];
            if aname.is_empty() {
                return Err(Error::Malformed("bad attribute"));
            }
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if b.get(i) != Some(&b'=') {
                return Err(Error::Malformed("attribute without value"));
            }
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            let q = *b.get(i).ok_or(Error::Malformed("unterminated attribute"))?;
            if q != b'"' && q != b'\'' {
                return Err(Error::Malformed("unquoted attribute"));
            }
            let e = b[i + 1..].iter().position(|&c| c == q).ok_or(Error::Malformed("unterminated attribute"))?;
            let raw = &s[i + 1..i + 1 + e];
            i += e + 2;
            let v = self.attr_value(raw, 0)?;
            // Looking for a double is a walk over those so far; past [`WALKED`] of them all are sorted once, below (SR10756).
            if !self.m.spend_n(raw_attrs.len().min(WALKED) + 4, 6 + aname.len() as u64 / 16) || !self.m.hold(v.len() + core::mem::size_of::<Attr>()) || !self.m.grow(&mut raw_attrs, 1) {
                return Err(Error::TooLarge);
            }
            if raw_attrs.iter().take(WALKED).any(|(n, _)| n == aname) {
                return Err(Error::Malformed("duplicate attribute"));
            }
            raw_attrs.push((self.text(aname)?, v)); names += aname.len();
        }
        if raw_attrs.len() > WALKED {
            self.no_doubles(&raw_attrs[WALKED..], names)?;
        }
        if self.stack.len() > MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        if self.stack.len() == 1 && self.nodes[0].children.iter().any(|&c| matches!(self.nodes[c].kind, Kind::Element { .. })) {
            return Err(Error::Malformed("more than one root element"));
        }
        self.node(qname.len() * 2 + core::mem::size_of::<Attr>() + 80)?;
        let own = raw_attrs.iter().filter(|(n, _)| n == "xmlns" || n.starts_with("xmlns:")).count();
        if !self.m.grow(&mut self.bindings, own) {
            return Err(Error::TooLarge);
        }
        // Namespace declarations first (they scope this element too).
        let depth = self.stack.len() + 1;
        for (n, v) in &raw_attrs {
            if n == "xmlns" {
                self.bindings.push((String::new(), self.m.text(v).ok_or(Error::TooLarge)?, depth));
            } else if let Some(p) = n.strip_prefix("xmlns:") {
                self.bindings.push((self.m.text(p).ok_or(Error::TooLarge)?, self.m.text(v).ok_or(Error::TooLarge)?, depth));
            }
        }
        self.sorted &= own == 0;
        self.look_up(1 + raw_attrs.len(), names)?;
        let (ens, lname) = match qname.split_once(':') {
            Some((p, l)) => (self.resolve(p).ok_or(Error::Malformed("unbound prefix"))?, l),
            None => (self.resolve("").unwrap_or(Ns::None), qname),
        };
        let mut attrs = self.m.list(raw_attrs.len() + 1).ok_or(Error::TooLarge)?; let qnames = self.qnames; // VUGPHOTOCROPMETAXMP (SR631)
        for (n, v) in raw_attrs {
            if n == "xmlns" || n.starts_with("xmlns:") {
                continue;
            }
            let (ans, an) = match n.split_once(':') {
                Some((p, l)) => { let ns = self.resolve(p).unwrap_or(Ns::Other); let an = if qnames && ns == Ns::Other { n } else { self.text(l)? }; (ns, an) } // VUGPHOTOCROPMETAXMP (SR631): a qualified parse names a foreign attribute by its qname
                None => (Ns::None, n),
            };
            attrs.push(Attr { ns: ans, name: an, value: v });
        }
        attrs.push(Attr { ns: Ns::Other, name: "\u{0}qname".to_string(), value: self.text(qname)? });
        let parent = self.cur();
        let id = self.nodes.len();
        self.nodes.push(Node { kind: Kind::Element { ns: ens, name: self.text(lname)? }, attrs, children: Vec::new(), parent: Some(parent) });
        self.nodes[parent].children.push(id);
        self.stack.push(id);
        if self_closing {
            self.close_top();
        }
        Ok(i)
    }

    /// `n` prefixes, of names of `bytes` together, are about to be looked up among the names bound now, this tag's own with them: paid for here
    /// (SR10758). Among more than a few they are looked up in order of prefix, so a tag costs its names times a logarithm.
    fn look_up(&mut self, n: usize, bytes: usize) -> Result<(), Error> {
        let b = self.bindings.len();
        if b <= WALKED {
            return if self.m.spend_n(b * (n + bytes / 16), 6) { Ok(()) } else { Err(Error::TooLarge) };
        }
        let deep = b.ilog2() as u64 + 1;
        if !self.sorted {
            let long: usize = self.bindings.iter().map(|b| b.0.len()).sum();
            self.by_prefix.clear();
            if !self.m.spend_n(b, 12 * deep) || !self.m.spend_n(long / 8, 2 * deep) || !self.m.grow(&mut self.by_prefix, b) {
                return Err(Error::TooLarge);
            }
            self.by_prefix.extend(0..b);
            let all = &self.bindings;
            self.by_prefix.sort_unstable_by(|&x, &y| all[x].0.cmp(&all[y].0).then(x.cmp(&y)));
            self.sorted = true;
        }
        if self.m.spend_n(n + bytes / 16, 6 * deep) { Ok(()) } else { Err(Error::TooLarge) }
    }

    /// The namespace bound last to `prefix`. [`Self::look_up`] was asked before.
    fn resolve(&self, prefix: &str) -> Option<Ns> {
        let seen = |i: usize| {
            #[cfg(test)]
            tests::LOOKED.with(|n| n.set(n.get() + 1));
            &self.bindings[i]
        };
        if !self.sorted {
            return (0..self.bindings.len()).rev().map(seen).find(|b| b.0 == prefix).map(|b| ns_of(&b.1));
        }
        let after = self.by_prefix.partition_point(|&i| seen(i).0.as_str() <= prefix);
        self.by_prefix[..after].last().map(|&i| seen(i)).filter(|b| b.0 == prefix).map(|b| ns_of(&b.1))
    }

    /// No name twice among `attrs`, whose names and more are `names` bytes long: each comparison reads one name at the most.
    fn no_doubles(&self, attrs: &[(String, String)], names: usize) -> Result<(), Error> {
        let n = attrs.len();
        let deep = n.ilog2() as u64 + 1;
        let mut all: Vec<&str> = self.m.list(n).ok_or(Error::TooLarge)?;
        // a name of the file's is in some `deep` comparisons, and is no longer than the shorter of two
        if !self.m.spend_n(n, 12 * deep) || !self.m.spend_n(names / 8, 2 * deep) {
            return Err(Error::TooLarge);
        }
        all.extend(attrs.iter().map(|(n, _)| n.as_str()));
        all.sort_unstable();
        if all.windows(2).any(|w| w[0] == w[1]) { Err(Error::Malformed("duplicate attribute")) } else { Ok(()) }
    }

    fn attr_value(&mut self, raw: &str, edepth: usize) -> Result<String, Error> {
        if edepth > MAX_ENTITY_DEPTH {
            return Err(Error::TooDeep);
        }
        // What a reference stands for is shorter than the reference, but for an entity's text, which is asked for by itself.
        let mut out = self.m.string(raw.len()).ok_or(Error::TooLarge)?;
        let mut i = 0;
        let b = raw.as_bytes();
        while i < b.len() {
            let c = raw[i..].chars().next().unwrap();
            if c == '&' {
                let end = raw[i..].find(';').ok_or(Error::Malformed("unterminated reference"))? + i;
                let name = &raw[i + 1..end];
                if let Some(ch) = char_ref(name) {
                    out.push(ch);
                } else if let Some(t) = predefined(name) {
                    out.push_str(t);
                } else {
                    let v = self.entity(name)?;
                    let e = self.attr_value(&v, edepth + 1)?;
                    if !self.m.append(&mut out, &e) {
                        return Err(Error::TooLarge);
                    }
                }
                i = end + 1;
                continue;
            }
            if c == '<' {
                return Err(Error::Malformed("< in attribute value"));
            }
            out.push(if matches!(c, '\t' | '\n' | '\r') { ' ' } else { c });
            i += c.len_utf8();
        }
        Ok(out)
    }
}

fn predefined(name: &str) -> Option<&'static str> {
    Some(match name {
        "lt" => "<",
        "gt" => ">",
        "amp" => "&",
        "apos" => "'",
        "quot" => "\"",
        _ => return None,
    })
}

fn char_ref(name: &str) -> Option<char> {
    let n = name.strip_prefix('#')?;
    let v = if let Some(h) = n.strip_prefix('x').or_else(|| n.strip_prefix('X')) {
        u32::from_str_radix(h, 16).ok()?
    } else {
        n.parse::<u32>().ok()?
    };
    char::from_u32(v)
}

/// Into `out`, which has room for `v`: a character is shorter than its reference.
fn expand_char_refs(v: &str, mut out: String) -> String {
    let mut rest = v;
    while let Some(p) = rest.find("&#") {
        out.push_str(&rest[..p]);
        let r = &rest[p..];
        // Within the length of a reference: a value of nothing but `&#` was read to its end for each (SR10651).
        if let Some(e) = r.as_bytes().iter().take(16).position(|&c| c == b';') {
            if let Some(c) = char_ref(&r[1..e]) {
                out.push(c);
                rest = &r[e + 1..];
                continue;
            }
        }
        out.push_str("&#");
        rest = &r[2..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    std::thread_local!(pub(super) static LOOKED: core::cell::Cell<u64> = const { core::cell::Cell::new(0) });

    /// READFIX (SR10758): a tag's own `xmlns:` names were searched for each prefix, and not paid for. Counted in names looked at, not in time.
    #[test]
    fn a_tags_own_prefixes_are_paid_for() {
        let tag = |n: usize| {
            let own: String = (0..n).map(|k| alloc::format!("xmlns:a{k}='' ")).collect();
            let of: String = (0..n).map(|k| alloc::format!("q:b{k}='' ")).collect();
            alloc::format!("<svg {own}{of}/>")
        };
        for n in [4, 4000] {
            let m = Meter::owned(Budget::xml_for_host());
            LOOKED.with(|l| l.set(0));
            Document::parse_in(tag(n).as_bytes(), false, &m).unwrap();
            let looked = LOOKED.with(|l| l.get());
            assert!(looked <= m.used().0 / 4, "{looked} names looked at for {} units", m.used().0);
            assert!(looked <= 20 * (n as u64 + 1), "{looked} names looked at for {n}");
        }
    }

    /// The last one bound counts, among many as among few, and no longer than its element.
    #[test]
    fn the_nearest_binding_is_found_among_many() {
        for more in [0, 40] {
            let many: String = (0..more).map(|k| alloc::format!("xmlns:n{k}='urn:{k}' ")).collect();
            let t = alloc::format!("<a xmlns:s='{NS_SVG}' {many}><s:g/><b xmlns:s='urn:z' {}><s:g/></b><s:g/><c:d/></a>", many.replace("xmlns:n", "xmlns:m"));
            assert_eq!(Document::parse(t.as_bytes()).err(), Some(Error::Malformed("unbound prefix")));
            let d = Document::parse(t.replace("<c:d/>", "").as_bytes()).unwrap();
            let svg: Vec<bool> = d.nodes.iter().filter_map(|n| match &n.kind { Kind::Element { ns, name } if name == "g" => Some(*ns == Ns::Svg), _ => None }).collect();
            assert_eq!(svg, [true, false, true], "{more}");
        }
    }

    #[test]
    fn elements_attributes_namespaces() {
        let d = Document::parse(
            br##"<?xml version="1.0"?><!-- c --><svg xmlns="http://www.w3.org/2000/svg" xmlns:x="http://www.w3.org/1999/xlink" width="10">
            <g id="a"><use x:href="#a" y='2'/></g><foo:bar xmlns:foo="urn:z"/></svg>"##,
        )
        .unwrap();
        let r = d.root_element().unwrap();
        assert!(d.nodes[r].is_svg("svg"));
        assert_eq!(d.nodes[r].attr("width"), Some("10"));
        let g = d.by_id("a").unwrap();
        let u = d.elements(g).next().unwrap();
        assert!(d.nodes[u].is_svg("use"));
        assert_eq!(d.nodes[u].href(), Some("#a"));
        assert_eq!(d.nodes[u].attr("y"), Some("2"));
        let other = d.elements(r).nth(1).unwrap();
        assert_eq!(d.nodes[other].kind, Kind::Element { ns: Ns::Other, name: "bar".into() });
    }

    #[test]
    fn entities_cdata_and_normalization() {
        let d = Document::parse(
            br##"<!DOCTYPE svg [ <!ENTITY R "<rect id='r' width='&#53;'/>"> <!ENTITY c "red"> ]>
            <svg xmlns="http://www.w3.org/2000/svg" fill="&c;" a="x&#x9;y&lt;"><style><![CDATA[a<b]]></style>&R;</svg>"##,
        )
        .unwrap();
        let r = d.root_element().unwrap();
        assert_eq!(d.nodes[r].attr("fill"), Some("red"));
        assert_eq!(d.nodes[r].attr("a"), Some("x\ty<"));
        let st = d.elements(r).next().unwrap();
        let t = d.nodes[st].children[0];
        assert_eq!(d.nodes[t].text(), Some("a<b"));
        let rect = d.by_id("r").unwrap();
        assert_eq!(d.nodes[rect].attr("width"), Some("5"));
    }

    #[test]
    fn refusals() {
        assert!(Document::parse(b"<svg><g></svg>").is_err());
        assert!(Document::parse(b"<svg a='1' a='2'/>").is_err());
        assert!(Document::parse(b"<svg>&nope;</svg>").is_err());
        assert!(Document::parse(b"<a/><b/>").is_err());
        // Billion laughs is bounded.
        let mut s = String::from("<!DOCTYPE s [<!ENTITY a \"aaaaaaaaaa\">");
        let mut prev = 'a';
        for c in ['b', 'c', 'd', 'e', 'f', 'g', 'h'] {
            s.push_str(&alloc::format!("<!ENTITY {c} \"&{prev};&{prev};&{prev};&{prev};&{prev};&{prev};&{prev};&{prev};&{prev};&{prev};\">"));
            prev = c;
        }
        s.push_str("]><s>&h;</s>");
        assert!(Document::parse(s.as_bytes()).is_err());
    }
}

// ---- VUGPHOTOCROPMETAXMP (SR631): the qualified-name parse (named tail block) ----

impl Document {
    /// VUGPHOTOCROPMETAXMP (SR631): [`Document::parse`], except that a foreign-namespace ([`Ns::Other`]) attribute is
    /// named by its qualified name (`vug:crop`, not `crop`) and a foreign element keeps its qualified name for
    /// [`Node::qname`] — the prefix an XMP property is keyed by (photo_core's crop meta). `parse` is unchanged.
    pub fn parse_qualified(bytes: &[u8]) -> Result<Document, Error> {
        Self::parse_with(bytes, true)
    }
}

impl Node {
    /// VUGPHOTOCROPMETAXMP (SR631): a foreign element's qualified name as written, when the document came from
    /// [`Document::parse_qualified`]; None otherwise.
    pub fn qname(&self) -> Option<&str> {
        self.attrs.iter().find(|a| a.ns == Ns::Other && a.name == "\u{0}qname").map(|a| a.value.as_str())
    }
}
