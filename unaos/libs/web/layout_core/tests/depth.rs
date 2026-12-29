//! AETHERDEEP (LEDGER SR10595, the cloud's SR2051): a page as deep as the parser makes one (`html_core::MAX_TREE_DEPTH`)
//! lays out on the stack AETHER.ELF gives such a page (user-aether `deep::run`: 8 MiB; run with `--release`); an overflow ends the test process.
//! `deep::run` reckons 15 KiB a level, taffy's recursion included; the passes of this crate that took most are lists now.

mod common;

use common::*;
use layout_core::css::{eval_length, ParseCx, MAX_CALC_NESTING};
use layout_core::{NodeKind, MAX_BOX_DEPTH};
use std::rc::Rc;

/// An unoptimised build's frames are several times larger: only `cargo test --release` says anything about the 8 MiB.
const PAGE_STACK: usize = if cfg!(debug_assertions) { 64 << 20 } else { 8 << 20 };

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

/// Lay `html` out; every element of its tree must have a box, and so must the text INNER.
fn lays_out(html: &str) {
    let doc = parsed(html);
    let t = lay(&doc, 1000.0, 700.0);
    let boxed: std::collections::BTreeSet<usize> = t.node_map.iter().map(|(_, n)| n.id).collect();
    let inner = doc.doc.nodes.iter().position(|n| n.text.contains("INNER")).expect("the text is in the tree");
    assert!(boxed.contains(&inner), "INNER has a box: {}", &html[..html.len().min(60)]);
    assert!(layout_core::hit::text_boxes(&t).len() <= 2);
}

#[test]
fn deep_pages_lay_out() {
    on_stack(PAGE_STACK, || {
        for unit in ["<div>", "<b>", "<ul><li>", "<table><tr><td>", "<b><div>", "<div style=display:flex>", "<div style=float:left>",
            "<div style=position:absolute>", "<div style=display:inline-block>", "<div style=columns:2>"] {
            lays_out(&format!("{}INNER", unit.repeat(530 / unit.matches('<').count())));
        }
    });
}

#[test]
fn a_hundred_thousand_divs_lay_out() {
    let n = if cfg!(debug_assertions) { 10_000 } else { 100_000 };
    on_stack(PAGE_STACK, move || lays_out(&format!("{}INNER", "<div>".repeat(n))));
}

#[test]
fn deep_grids_lay_out() {
    on_stack(PAGE_STACK, || lays_out(&format!("{}INNER", "<div style=display:grid>".repeat(600))));
}

/// `n` `<div>`s, each put in the last by hand as a script would (no parser, no bound), with a word before and after each
/// deeper one: `[1 [2 … 2] 1]`.
fn inserted(n: usize) -> N {
    let node = |kind, tag: &str, text: String, parent| Node { kind, tag: tag.into(), attrs: Vec::new(), text, parent, children: Vec::new() };
    let mut a = Arena { nodes: vec![node(NodeKind::Document, "", String::new(), None)] };
    let mut add = |a: &mut Arena, kind, tag: &str, text: String, parent: usize| {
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
fn boxes(t: &Tree) -> (String, usize) {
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

/// A document deeper than the parser makes one: everything in it is laid out, in order, inside the box bound.
#[test]
fn a_tree_built_without_the_parser_lays_out() {
    on_stack(PAGE_STACK, || {
        let n = if cfg!(debug_assertions) { 3_000 } else { 100_000 };
        let doc = inserted(n);
        let t = lay(&doc, 1000.0, 700.0);
        let (text, deep) = boxes(&t);
        let want: String = (1..=n).map(|i| format!("[{i} ")).chain((1..=n).rev().map(|i| format!("{i}] "))).collect();
        assert!(text == want, "the text is all there, in order");
        // The document's own box, the elements, a text (an anonymous box may hold it).
        assert!((MAX_BOX_DEPTH..=MAX_BOX_DEPTH + 3).contains(&deep), "{deep}");
        layout_core::hit::text_boxes(&t);
        layout_core::scroll::scrollers_at(&t, 1.0, 1.0, (0.0, 0.0));
        assert_eq!(layout_core::DomNode::descendants(&doc).len(), doc.doc.nodes.len() - 1);
        assert_eq!(layout_core::first_strong_rtl(&doc, &|_, _| false), None);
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
