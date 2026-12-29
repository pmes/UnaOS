//! AETHERDEEP (LEDGER SR10595, the cloud's SR2051): a page of any depth lays out inside `Host::MAX_BOX_DEPTH`, on the
//! stack that depth was chosen for: AETHER.ELF's own limit on AETHER.ELF's declared stack ([`Ring`]; run with `--release`),
//! and the default. An overflow ends the test process.

mod common;

use common::*;
use layout_core::css::{apply_declaration, eval_length, ParseCx, SpecifiedStyle, MAX_CALC_NESTING};
use layout_core::{ComputedStyles, FontWeight, Host, LayoutTree, NodeKind, MAX_BOX_DEPTH};
use std::rc::Rc;

/// An unoptimised build's frames are several times larger: only `cargo test --release` says anything about a stack.
const SLACK: usize = if cfg!(debug_assertions) { 8 } else { 1 };
/// The default limit's.
const PAGE_STACK: usize = SLACK * (8 << 20);
/// What arroyo declares for AETHER.ELF (`una_abi::USER_STACK_MAX`).
const RING_STACK: usize = SLACK * (1 << 20);
/// user-aether `style::MAX_BOX_DEPTH`.
const RING_DEPTH: usize = 80;

/// AETHER.ELF's face.
#[derive(Clone, Debug, Default)]
struct Ring;

impl Host for Ring {
    type Node = N;
    type Gradient = ();
    type Shadow = ();
    const MAX_BOX_DEPTH: usize = RING_DEPTH;
}

struct RingSheet;

impl ComputedStyles<Ring> for RingSheet {
    fn style_of(&self, _: &N) -> Option<Rc<SpecifiedStyle<Ring>>> {
        None
    }
}

fn lay_ring(doc: &N) -> LayoutTree<Ring> {
    layout_core::layout(&D(doc.clone()), &RingSheet, &mut F, (1000.0, 700.0))
}

fn on_stack(bytes: usize, f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(bytes).spawn(f).unwrap().join().unwrap();
}

/// `html` through the real parser, as a fixture document.
fn parsed(html: &str) -> N {
    let d = html_core::parse_document(html, Default::default());
    let nodes = (0..d.nodes.len()).map(html_core::NodeId).map(|n| {
        let (kind, tag, attrs, text) = match d.data(n) {
            html_core::NodeData::Element(e) => (NodeKind::Element, e.local.clone(), e.attrs.iter().map(|a| (a.local.clone(), a.value.clone())).collect(), String::new()),
            html_core::NodeData::Text(t) => (NodeKind::Text, String::new(), Vec::new(), t.clone()),
            _ => (NodeKind::Document, String::new(), Vec::new(), String::new()),
        };
        Node { kind, tag, attrs, text, parent: d.parent(n).map(|p| p.0), children: d.children(n).map(|c| c.0).collect() }
    });
    N { doc: Rc::new(Arena { nodes: nodes.collect() }), id: 0 }
}

/// Every element of `doc` has a box in `t`, and so has the text INNER.
fn whole<H: Host<Node = N>>(doc: &N, t: &LayoutTree<H>, html: &str) {
    let boxed: std::collections::BTreeSet<usize> = t.node_map.iter().map(|(_, n)| n.id).collect();
    let inner = doc.doc.nodes.iter().position(|n| n.text.contains("INNER")).expect("the text is in the tree");
    assert!(boxed.contains(&inner), "INNER has a box: {}", &html[..html.len().min(60)]);
    assert!(layout_core::hit::text_boxes(t).len() <= 2);
}

/// Lay `html` out at the default limit, and as AETHER.ELF does on its stack.
fn lays_out(html: String) {
    let deep = html.clone();
    on_stack(PAGE_STACK, move || {
        let doc = parsed(&deep);
        whole(&doc, &lay(&doc, 1000.0, 700.0), &deep);
    });
    on_stack(RING_STACK, move || {
        let doc = parsed(&html);
        whole(&doc, &lay_ring(&doc), &html);
    });
}

#[test]
fn deep_pages_lay_out() {
    for unit in ["<div>", "<b>", "<ul><li>", "<table><tr><td>", "<b><div>", "<div style=display:flex>", "<div style=float:left>",
        "<div style=position:absolute>", "<div style=display:inline-block>", "<div style=columns:2>", "<div style=display:grid>",
        "<label style=display:grid>", "<div style=display:inline-grid>"] {
        lays_out(format!("{}INNER", unit.repeat(530 / unit.matches('<').count())));
    }
}

#[test]
fn a_hundred_thousand_divs_lay_out() {
    let n = if cfg!(debug_assertions) { 10_000 } else { 100_000 };
    lays_out(format!("{}INNER", "<div>".repeat(n)));
}

/// This file's [`RING_DEPTH`] and [`RING_STACK`] are the program's.
#[test]
fn the_ring_is_the_programs() {
    let style = include_str!("../../../../crates/user-aether/src/style.rs");
    assert!(style.contains(&format!("pub const MAX_BOX_DEPTH: usize = {RING_DEPTH};")));
    let arroyo = include_str!("../../../../arroyo");
    let rows: Vec<&str> = arroyo.lines().filter(|l| l.contains("/user-aether-x86.ld ") || l.contains("/user-aether.ld ")).collect();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|l| l.contains("stack-size=0x100000 -C link-arg=--defsym=__una_stack_bytes=0x100000")), "{rows:?}");
    assert_eq!(RING_STACK / SLACK, 0x100000);
}

/// `n` `<div>`s, each put in the last by hand as a script would (no parser, no bound), with a word before and after each
/// deeper one: `[1 [2 … 2] 1]`.
fn inserted(n: usize) -> N {
    let node = |kind, tag: &str, text: String, parent| Node { kind, tag: tag.into(), attrs: Vec::new(), text, parent, children: Vec::new() };
    let mut a = Arena { nodes: vec![node(NodeKind::Document, "", String::new(), None)] };
    let add = |a: &mut Arena, kind, tag: &str, text: String, parent: usize| {
        a.nodes.push(node(kind, tag, text, Some(parent)));
        let id = a.nodes.len() - 1;
        a.nodes[parent].children.push(id);
        id
    };
    let mut at = add(&mut a, NodeKind::Element, "html", String::new(), 0);
    at = add(&mut a, NodeKind::Element, "body", String::new(), at);
    let mut divs = Vec::new();
    for i in 1..=n {
        at = add(&mut a, NodeKind::Element, "div", String::new(), at);
        add(&mut a, NodeKind::Text, "", format!("[{i} "), at);
        divs.push(at);
    }
    for (i, d) in divs.iter().enumerate().rev() {
        add(&mut a, NodeKind::Text, "", format!("{}] ", i + 1), *d);
    }
    N { doc: Rc::new(a), id: 0 }
}

/// The boxes' texts in tree order, and how many boxes deep the tree is.
fn boxes<H: Host<Node = N>>(t: &LayoutTree<H>) -> (String, usize) {
    let (mut out, mut deep, mut todo) = (String::new(), 0, vec![(t.root_node, 1)]);
    while let Some((id, depth)) = todo.pop() {
        deep = deep.max(depth);
        if let Some(n) = t.node_map.get(&id).filter(|n| layout_core::DomNode::is_text(*n)) {
            out += &layout_core::DomNode::text(n);
        }
        todo.extend(t.taffy.children(id).unwrap().into_iter().rev().map(|k| (k, depth + 1)));
    }
    (out, deep)
}

/// A document deeper than the parser makes one: everything in it is laid out, in order, inside the face's limit.
fn all_there<H: Host<Node = N>>(n: usize, lay: impl FnOnce(&N) -> LayoutTree<H>) {
    let doc = inserted(n);
    let t = lay(&doc);
    let (text, deep) = boxes(&t);
    let want: String = (1..=n).map(|i| format!("[{i} ")).chain((1..=n).rev().map(|i| format!("{i}] "))).collect();
    assert!(text == want, "the text is all there, in order");
    // The document's own box, the elements, a text (an anonymous box may hold it).
    assert!((H::MAX_BOX_DEPTH..=H::MAX_BOX_DEPTH + 3).contains(&deep), "{deep}");
    layout_core::hit::text_boxes(&t);
    layout_core::scroll::scrollers_at(&t, 1.0, 1.0, (0.0, 0.0));
    assert_eq!(layout_core::DomNode::descendants(&doc).len(), doc.doc.nodes.len() - 1);
    assert_eq!(layout_core::first_strong_rtl(&doc, &|_, _| false), None);
}

#[test]
fn a_tree_built_without_the_parser_lays_out() {
    let n = if cfg!(debug_assertions) { 1_000 } else { 100_000 };
    on_stack(RING_STACK, move || all_there(n, lay_ring));
    on_stack(PAGE_STACK, move || all_there(n.min(10_000), |d| lay(d, 1000.0, 700.0)));
}

/// `above` `<div>`s, a `<section style=…>` in them, and `<p><b>DEEP` with a word on each side in that.
fn styled(above: usize, style: &str) -> N {
    let node = |kind, tag: &str, text: &str, parent| Node { kind, tag: tag.into(), attrs: Vec::new(), text: text.into(), parent, children: Vec::new() };
    let mut a = Arena { nodes: vec![node(NodeKind::Document, "", "", None)] };
    let add = |a: &mut Arena, kind, tag: &str, text: &str, parent: usize| {
        a.nodes.push(node(kind, tag, text, Some(parent)));
        let id = a.nodes.len() - 1;
        a.nodes[parent].children.push(id);
        id
    };
    let mut at = 0;
    for tag in ["html", "body"].into_iter().chain(std::iter::repeat_n("div", above)) {
        at = add(&mut a, NodeKind::Element, tag, "", at);
    }
    let s = add(&mut a, NodeKind::Element, "section", "", at);
    a.nodes[s].attrs.push(("style".into(), style.into()));
    let p = add(&mut a, NodeKind::Element, "p", "", s);
    add(&mut a, NodeKind::Text, "", "before ", p);
    let b = add(&mut a, NodeKind::Element, "b", "", p);
    add(&mut a, NodeKind::Text, "", "DEEP", b);
    add(&mut a, NodeKind::Text, "", " after", p);
    add(&mut a, NodeKind::Text, "", "tail", s);
    N { doc: Rc::new(a), id: 0 }
}

/// The boxes from `word`'s text up to the root.
fn chain(t: &Tree, word: &str) -> Vec<layout_core::taffy::NodeId> {
    let id = *t.node_map.iter().find(|(_, n)| n.doc.nodes[n.id].text.contains(word)).expect("the word has a box").0;
    std::iter::successors(Some(id), |&i| t.taffy.parent(i)).collect()
}

/// What a painter, which inherits down the boxes, draws `word` in.
fn look(t: &Tree, word: &str) -> String {
    let up = chain(t, word);
    let near = |f: &dyn Fn(&layout_core::PaintStyle<TH>) -> Option<String>| up.iter().find_map(|i| t.paint_map.get(i).and_then(f)).unwrap_or_default();
    // Bold is the <b>'s own, whatever stands above it.
    let bold = up.iter().find_map(|i| match t.paint_map.get(i)?.weight? {
        FontWeight::Abs(w) => Some(w),
        _ => None,
    });
    let tag_bold = up.iter().any(|i| t.node_map.get(i).is_some_and(|n| n.doc.nodes[n.id].tag == "b"));
    format!(
        "color {} size {} list {} spacing {} transform {} align {} underline {} bold {}",
        near(&|p| p.color.map(|c| format!("{c:?}"))),
        near(&|p| p.used_font_size.map(|c| format!("{c:.2}"))),
        near(&|p| p.list_style.map(|c| c.to_string())),
        near(&|p| p.letter_spacing.map(|c| c.to_string())),
        near(&|p| p.text_transform.map(|c| c.to_string())),
        near(&|p| p.text_align.map(|c| c.to_string())),
        near(&|p| p.underline.map(|c| c.to_string())),
        bold.unwrap_or(400) >= 600 || tag_bold,
    )
}

/// Whether `word` is drawn: no box above it is unrendered or hidden, or is the `<section>` that hides by its geometry.
fn shown(t: &Tree, word: &str) -> bool {
    !chain(t, word).iter().any(|i| {
        t.taffy.style(*i).unwrap().display == layout_core::taffy::Display::None
            || t.paint_map.get(i).and_then(|p| p.hidden) == Some(true)
            || t.node_map.get(i).is_some_and(|n| n.doc.nodes[n.id].tag == "section" && !n.doc.nodes[n.id].attrs[0].1.starts_with("color"))
    })
}

/// The `<section>` from two inside the limit to well past it.
fn around_the_limit() -> impl Iterator<Item = usize> {
    (MAX_BOX_DEPTH - 6..MAX_BOX_DEPTH + 4).chain([MAX_BOX_DEPTH + 60])
}

/// What is laid out beside the limit keeps the style its own ancestors give it.
#[test]
fn past_the_limit_the_style_stays() {
    const S: &str = "color: rgb(1, 2, 3); font-size: 2em; list-style-type: square; letter-spacing: 3px; text-transform: uppercase; text-align: center; text-decoration: underline; font-weight: bold";
    on_stack(PAGE_STACK, || {
        let near = lay(&styled(2, S), 1000.0, 700.0);
        for word in ["before", "DEEP", "after", "tail"] {
            let want = look(&near, word);
            assert!(want.starts_with("color (1, 2, 3) size 32.00 list 3 spacing 3 transform 1 align 1 underline true bold true"), "{want}");
            for above in around_the_limit() {
                let t = lay(&styled(above, S), 1000.0, 700.0);
                assert_eq!(look(&t, word), want, "{word}, {above} deep");
                assert!(shown(&t, word));
            }
        }
    });
}

/// What an ancestor hides stays hidden however deep the two stand.
#[test]
fn past_the_limit_the_hidden_stays_hidden() {
    on_stack(PAGE_STACK, || {
        for style in ["display: none", "visibility: hidden", "opacity: 0", "overflow: hidden; height: 0", "overflow: hidden; max-height: 0; width: 100px",
            "position: absolute; width: 1px; height: 1px; overflow: hidden", "position: absolute; left: -9999px", "margin-left: -9999px",
            "clip-path: inset(50%)", "transform: scale(0)", "transform: translateX(-100%)"] {
            for above in around_the_limit() {
                let t = lay(&styled(above, style), 1000.0, 700.0);
                for word in ["before", "DEEP", "after", "tail"] {
                    assert!(!shown(&t, word), "{style}: {word} shows, {above} deep");
                }
            }
        }
    });
}

/// A stylesheet hides as `style=""` does, and showing the element again shows what is in it.
#[test]
fn a_restyle_shows_what_it_hid() {
    on_stack(PAGE_STACK, || {
        let doc = styled(MAX_BOX_DEPTH + 10, "color: red");
        let section = doc.doc.nodes.iter().position(|n| n.tag == "section").unwrap();
        let spec = |display: &str| {
            let mut s = SpecifiedStyle::<TH>::default();
            apply_declaration("display", display, &mut s, &ParseCx::new(1000.0, 700.0));
            Rc::new(s)
        };
        let mut t = lay_styled(&doc, &Sheet(vec![(section, spec("none"))]), 1000.0, 700.0);
        assert!(!shown(&t, "DEEP"));
        let ids: Vec<_> = t.node_map.iter().filter(|(_, n)| n.id == section).map(|(i, _)| (*i, spec("block"))).collect();
        layout_core::apply_specs(&mut t, &ids);
        layout_core::remeasure(&mut t, &F);
        assert!(shown(&t, "DEEP"));
        assert!(look(&t, "DEEP").starts_with("color (255, 0, 0)"));
    });
}

/// Down to the limit a tree boxes as it stands: each `<div>`'s box in the last one's.
#[test]
fn a_tree_inside_the_box_bound_is_not_flattened() {
    on_stack(PAGE_STACK, || {
        for n in [100, MAX_BOX_DEPTH - 2] {
            let doc = inserted(n);
            let t = lay(&doc, 1000.0, 700.0);
            for (id, node) in t.node_map.iter().filter(|(_, m)| m.doc.nodes[m.id].tag == "div") {
                let mut up = t.taffy.parent(*id);
                while up.is_some_and(|p| t.node_map.get(&p).is_none()) {
                    up = t.taffy.parent(up.unwrap());
                }
                assert_eq!(t.node_map.get(&up.unwrap()).map(|p| p.id), node.doc.nodes[node.id].parent, "n={n}");
            }
        }
    });
}

/// A length arrives as text: its parentheses are counted, its signs are a loop.
#[test]
fn deep_calc_text_is_refused_not_followed() {
    on_stack(256 << 10, || {
        let cx = ParseCx::new(1000.0, 700.0);
        let nested = |n: usize| eval_length(&format!("{}1px{}", "(".repeat(n), ")".repeat(n)), None, &cx);
        assert_eq!(nested(MAX_CALC_NESTING - 1), Some(1.0));
        assert_eq!(nested(MAX_CALC_NESTING), None);
        assert_eq!(nested(100_000), None);
        assert_eq!(eval_length(&format!("{}1px", "min(".repeat(100_000)), None, &cx), None);
        assert_eq!(eval_length(&format!("{}1px", "- ".repeat(100_000)), None, &cx), Some(1.0));
        assert_eq!(eval_length(&format!("{}1px", "- ".repeat(100_001)), None, &cx), Some(-1.0));
    });
}
