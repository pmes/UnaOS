//! AETHERDEEP (LEDGER SR10595, the cloud's SR2051): a page of any depth lays out inside `Host::MAX_BOX_DEPTH`, on the
//! stack that depth was chosen for: AETHER.ELF's own limit on AETHER.ELF's declared stack ([`Ring`]; run with `--release`),
//! and the default. An overflow ends the test process.

mod common;

use common::*;
use layout_core::css::{apply_declaration, eval_length, ParseCx, SpecifiedStyle, MAX_CALC_NESTING};
use layout_core::{ComputedStyles, DomNode, FontWeight, Host, LayoutTree, NodeKind, MAX_BOX_DEPTH};
use std::rc::Rc;

/// An unoptimised build's frames are several times larger: only `cargo test --release` says anything about a stack.
const SLACK: usize = if cfg!(debug_assertions) { 8 } else { 1 };
/// The default limit's.
const PAGE_STACK: usize = SLACK * (8 << 20);
/// What arroyo declares for AETHER.ELF (`una_abi::USER_STACK_MAX`).
const RING_STACK: usize = SLACK * (1 << 20);
/// user-aether `style::MAX_BOX_DEPTH`, on x86_64 (aarch64: 60).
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
    let left = (0..d.nodes.len()).filter_map(|n| Some((n, d.left(html_core::NodeId(n))?.0))).collect();
    N { doc: Rc::new(Arena { nodes: nodes.collect(), left }), id: 0 }
}

/// Every element of `doc` has a box in `t`, and so has the text INNER.
fn whole<H: Host<Node = N>>(doc: &N, t: &LayoutTree<H>, html: &str) {
    let boxed: std::collections::BTreeSet<usize> = t.node_map.iter().map(|(_, n)| n.id).collect();
    let inner = doc.doc.nodes.iter().position(|n| n.text.contains("INNER")).expect("the text is in the tree");
    assert!(boxed.contains(&inner), "INNER has a box: {}", &html[..html.len().min(60)]);
    assert!(layout_core::hit::text_boxes(t).len() <= 2 * doc.doc.nodes.iter().filter(|n| n.kind == NodeKind::Text).count());
    // The document's box, the elements', a text's, whatever anonymous boxes the page asks for.
    let deep = deepest(t);
    assert!(deep <= H::MAX_BOX_DEPTH + 2, "{deep} boxes deep: {}", &html[..html.len().min(60)]);
}

fn deepest<H: Host>(t: &LayoutTree<H>) -> usize {
    let (mut max, mut todo) = (0, vec![(t.root_node, 1)]);
    while let Some((id, d)) = todo.pop() {
        max = max.max(d);
        todo.extend(t.taffy.children(id).unwrap().into_iter().map(|k| (k, d + 1)));
    }
    max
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

/// Two boxes an element: a text, an inline-level element and a block in each, so the first two share an anonymous box. And
/// mixed kinds, each inside the other.
#[test]
fn mixed_nesting_lays_out() {
    // What opens a level, and what closes it.
    for (open, close) in [
        ("<div style=display:inline-block>a", "<p>x</p></div>"),
        ("<div style=display:inline-flex>a", "<p>x</p></div>"),
        ("<div style=display:grid><div style=display:inline-block>a", "<p>x</p></div></div>"),
        ("<div style=display:flex><table><tr><td><div style=display:inline-block>a<div style=display:grid>", "</div><p>x</p></div></td></tr></table></div>"),
        ("<div style=display:grid;grid-template-columns:auto><div style=display:flex;flex-wrap:wrap;align-items:baseline>a<span style=display:inline-grid>", "</span></div></div>"),
        ("<ul style=columns:2><li><div style=float:left>a<div style=display:grid>", "</div><p>x</p></div></li></ul>"),
        ("<b>a<div style=display:inline-block>a<span>", "</span><p>x</p></div></b>"),
    ] {
        for depth in [90, 540] {
            let n = depth / open.matches('<').count();
            lays_out(format!("{}INNER{}", open.repeat(n), close.repeat(n)));
        }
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
    assert!(style.contains(&format!("pub const MAX_BOX_DEPTH: usize = if cfg!(target_arch = \"aarch64\") {{ 60 }} else {{ {RING_DEPTH} }};")));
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
    let mut a = Arena { nodes: vec![node(NodeKind::Document, "", String::new(), None)], ..Default::default() };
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
    let mut a = Arena { nodes: vec![node(NodeKind::Document, "", "", None)], ..Default::default() };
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
        near(&|p| p.used_font_size.or(p.font_size).map(|c| format!("{c:.2}"))),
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
            "clip-path: inset(50%)", "transform: scale(0)", "transform: translateX(-100%)",
            "position: absolute; left: -300px; width: 300px", "position: fixed; left: 100%", "position: relative; top: 9999px",
            "overflow: hidden; height: 2px", "overflow: clip; max-width: 40%", "overflow: auto; height: 0", "margin-top: -300px", "margin-left: 100%",
            "clip-path: circle(50%)", "filter: opacity(0)", "filter: blur(8px)", "mask-image: url(m.png)",
            "position: relative; z-index: -1", "transform: translate(-300px, 0)", "transform: rotateY(90deg)", "scale: 0.01"] {
            for above in around_the_limit() {
                let t = lay(&styled(above, style), 1000.0, 700.0);
                for word in ["before", "DEEP", "after", "tail"] {
                    assert!(!shown(&t, word), "{style}: {word} shows, {above} deep");
                }
            }
        }
    });
}

/// What hides nothing takes nothing away, and `visibility: visible` shows again.
#[test]
fn past_the_limit_the_shown_stays_shown() {
    on_stack(PAGE_STACK, || {
        for style in ["overflow: hidden", "overflow: hidden; width: 100%", "overflow: auto; height: 300px", "position: relative; top: 1px", "position: absolute; top: 0; left: 0",
            "position: sticky; top: 20px", "margin: 0 -15px", "margin-left: 40px", "transform: rotate(3deg)", "opacity: 0.5", "clip-path: none", "z-index: 3; position: relative"] {
            for above in around_the_limit() {
                let t = lay(&styled(above, &format!("color: red; {style}")), 1000.0, 700.0);
                for word in ["before", "DEEP", "after", "tail"] {
                    assert!(shown(&t, word), "{style}: {word} is gone, {above} deep");
                }
            }
        }
        for above in around_the_limit() {
            let mut doc = styled(above, "color: red; visibility: hidden");
            let b = doc.doc.nodes.iter().position(|n| n.tag == "b").unwrap();
            Rc::get_mut(&mut doc.doc).unwrap().nodes[b].attrs.push(("style".into(), "visibility: visible".into()));
            let t = lay(&doc, 1000.0, 700.0);
            // The nearest box that says so decides.
            let hidden = |word: &str| chain(&t, word).iter().find_map(|i| t.paint_map.get(i).and_then(|p| p.hidden)).unwrap_or(false);
            assert_eq!(["before", "DEEP", "after", "tail"].map(hidden), [true, false, true, true], "{above} deep");
        }
    });
}

/// The texts in lines: what a person selects, copies and finds.
fn lines<H: Host<Node = N>>(t: &LayoutTree<H>) -> String {
    let of = |b: &layout_core::hit::TextBox| match t.inline.get(&b.ifc).and_then(|il| il.frags.get(b.frag)) {
        Some(layout_core::inline::Frag::Text { text, .. }) => text.clone(),
        _ => String::new(),
    };
    layout_core::hit::text_boxes(t).iter().map(of).collect()
}

/// The texts with a box, none above it unrendered or hidden, and not left of the page: what is drawn.
fn drawn<H: Host<Node = N>>(t: &LayoutTree<H>) -> String {
    let mut out = String::new();
    let mut todo = vec![(t.root_node, 0.0)];
    while let Some((id, x)) = todo.pop() {
        let l = t.taffy.layout(id).unwrap();
        let x = x + l.location.x;
        if t.taffy.style(id).unwrap().display == layout_core::taffy::Display::None || t.paint_map.get(&id).and_then(|p| p.hidden) == Some(true) {
            continue;
        }
        if let Some(n) = t.node_map.get(&id).filter(|n| n.is_text() && x + l.size.width > 0.0) {
            out += &n.text();
        }
        todo.extend(t.taffy.children(id).unwrap().into_iter().map(|k| (k, x)));
    }
    out
}

/// The parser's bound puts the content of an element beside it: what the element hides stays hidden, whatever hides it.
#[test]
fn what_a_page_hides_past_the_parsers_bound_stays_hidden() {
    const INSIDE: &str = "SECRET<p>SECRET<b>SECRET</b>SECRET</p><table>SECRET<tr><td>SECRET</table><i><u>SECRET</u></i>SECRET";
    on_stack(PAGE_STACK, || {
        for tag in ["div hidden", "span hidden", "section aria-hidden=true", "div style=display:none", "div class=gone", "div style=visibility:hidden", "div style=position:absolute;left:-300px",
            "template", "script", "style", "noscript", "textarea", "title", "iframe", "video", "audio", "svg", "object", "select><option"] {
            let name = tag.split([' ', '>']).next().unwrap();
            for above in (500..514).chain([600]) {
                // `<p>` ends an `<svg>`.
                let inside = if tag == "svg" { "SECRET<text>SECRET<tspan>SECRET</tspan>SECRET</text>SECRET" } else { INSIDE };
                let html = format!("{}one<{tag}>{inside}</{name}>two<p>three", "<div>".repeat(above));
                let doc = parsed(&html);
                let gone = |s: &str| css_core::stylesheet::parse_stylesheet(s);
                let sheet = gone(".gone { display: none }");
                let env = css_core::media::Environment::viewport(1000.0, 700.0);
                let cond = css_core::cascade::Conditions { env: &env, supports: &|_| true, import: &|_| None };
                let mut rules = css_core::cascade::RuleSet::new();
                rules.add_sheet(&sheet, css_core::cascade::Origin::Author, &cond);
                rules.build_index();
                let t = lay_styled(&doc, &cascade_sheet(&doc, &rules, None, 1000.0, 700.0), 1000.0, 700.0);
                let mut shows = drawn(&t);
                // At any depth, text with no visibility or off the edge is in a line, and found.
                if !tag.contains("visibility") && !tag.contains("left") {
                    shows += &lines(&t);
                }
                assert!(!shows.contains("SECRET"), "<{tag}> {above} deep shows {shows}");
                for word in ["one", "two", "three"] {
                    // The parser itself takes what follows as this element's (`<select>`), or as text to the end.
                    assert!(shows.contains(word), "<{tag}> {above} deep: {word} is gone: {shows}");
                }
                if tag != "div class=gone" {
                    assert!(!drawn(&lay_ring(&doc)).contains("SECRET"), "<{tag}> {above} deep");
                }
            }
        }
    });
}

/// What the parser's bound puts beside its element looks as it would have inside it.
#[test]
fn past_the_parsers_bound_the_style_stays() {
    on_stack(PAGE_STACK, || {
        let look_at = |above: usize| {
            let t = lay(&parsed(&format!("{}<div style='color:#010203;font-size:2em;letter-spacing:3px'>before <b>DEEP</b> after", "<div>".repeat(above))), 1000.0, 700.0);
            ["before", "DEEP", "after"].map(|w| look(&t, w))
        };
        let want = look_at(3);
        assert!(want[1].starts_with("color (1, 2, 3) size 32.00") && want[1].ends_with("bold true"), "{want:?}");
        for above in 505..515 {
            assert_eq!(look_at(above), want, "{above} deep");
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
