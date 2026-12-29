//! AETHERDEEP (LEDGER SR10595, the cloud's SR2051): no page is too deep. The parser bounds the tree at `MAX_TREE_DEPTH`
//! and drops nothing; what walks a tree in this core takes one of any depth. Everything runs on a 256 KiB stack, the one
//! AETHER.ELF is linked with (`-z stack-size=0x40000`): an overflow ends the test process.

use html_core::serialize::{html5lib_dump, outer_html, SerializeOpts};
use html_core::{parse_document, parse_fragment, Document, Namespace, NodeData, NodeId, ParseOpts, QuirksMode, MAX_TREE_DEPTH};

const N: usize = 100_000;

fn small_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(256 * 1024).spawn(f).unwrap().join().unwrap();
}

/// The deepest element below `root`, counting from 1, template contents included (a count per outermost template, as the
/// parser's).
fn deepest(d: &Document, root: NodeId) -> usize {
    let (mut max, mut todo) = (0, vec![(root, 0usize, false)]);
    while let Some((n, depth, inert)) = todo.pop() {
        for c in d.children(n) {
            let e = d.element(c);
            let at = depth + e.is_some() as usize;
            max = max.max(at);
            todo.push((c, at, inert));
            if let Some(t) = e.and_then(|e| e.template_contents) {
                todo.push((t, if inert { at } else { 0 }, true));
            }
        }
    }
    max
}

fn parse(html: &str) -> Document {
    let d = parse_document(html, ParseOpts::default());
    let deep = deepest(&d, Document::ROOT);
    assert!(deep <= MAX_TREE_DEPTH, "{deep} deep: {}", &html[..html.len().min(80)]);
    d
}

#[test]
fn deep_pages_keep_their_text() {
    small_stack(|| {
        for unit in ["<div>", "<b>", "<b><div>", "<span>", "<ul><li>", "<table><tr><td>", "<table>", "<form><div>", "<svg>", "<svg><g>",
            "<math>", "<button>", "<p><b>", "<a><p>", "<dl><dd>", "<ruby><rt>", "<select><optgroup>", "<b id=1><i><u><p></b>", "<svg><foreignObject>"] {
            // `<form>` and `<select>` scan the stack of open elements at each start tag: fewer of them, for the time.
            let n = if unit.contains("<form") || unit.contains("<select") { N / 20 } else { N };
            let d = parse(&format!("{}INNER", unit.repeat(n / unit.matches('<').count())));
            let text = d.text_content(Document::ROOT);
            assert_eq!(text, "INNER", "{unit}");
            assert!(outer_html(&d, Document::ROOT, SerializeOpts::default()).contains("INNER"), "{unit}");
        }
    });
}

#[test]
fn text_stays_in_order_past_the_bound() {
    let n = 600;
    let html: String = (1..=n).map(|i| format!("<div id=d{i}>[{i}")).chain((1..=n).rev().map(|i| format!("{i}]</div>"))).collect();
    let want: String = (1..=n).map(|i| format!("[{i}")).chain((1..=n).rev().map(|i| format!("{i}]"))).collect();
    let d = parse(&html);
    assert_eq!(d.text_content(Document::ROOT), want);
    assert_eq!(deepest(&d, Document::ROOT), MAX_TREE_DEPTH, "the bound is reached, not undercut");
    for i in 1..=n {
        assert!(d.descendants(Document::ROOT).any(|e| d.element_id(e) == Some(&format!("d{i}"))), "d{i} is in the tree");
    }
    // A page of ordinary depth is untouched: each level the child of the last.
    let d = parse(&"<div>".repeat(500));
    assert_eq!(deepest(&d, Document::ROOT), 502);
}

#[test]
fn style_text_never_becomes_page_text() {
    let d = parse(&format!("{}<style>p{{}}</style><script>x()</script><title>t</title>AFTER", "<div>".repeat(700)));
    for t in d.descendants(Document::ROOT).filter(|&n| matches!(d.data(n), NodeData::Text(_))) {
        let p = d.element(d.parent(t).unwrap()).unwrap().local.clone();
        let NodeData::Text(s) = d.data(t) else { unreachable!() };
        assert_eq!(matches!(p.as_str(), "style" | "script" | "title"), s != "AFTER", "{s:?} under {p}");
    }
}

#[test]
fn deep_templates_stay_inert() {
    small_stack(|| {
        for unit in ["<template>", "<template><div>", "<div><template>"] {
            let d = parse(&format!("{}INNER", unit.repeat(N / 2)));
            assert_eq!(d.text_content(Document::ROOT), "", "{unit}: template contents are no page text");
            assert!(outer_html(&d, Document::ROOT, SerializeOpts::default()).contains("INNER"), "{unit}");
        }
    });
}

#[test]
fn a_fragment_counts_from_its_root() {
    small_stack(|| {
        let (d, f) = parse_fragment(Namespace::Html, "div", vec![], &format!("{}INNER", "<div>".repeat(N)), QuirksMode::NoQuirks, ParseOpts::default());
        assert_eq!(deepest(&d, f), MAX_TREE_DEPTH);
        assert_eq!(d.text_content(f), "INNER");
    });
}

#[test]
fn selectedcontent_copies_stay_inside_the_bound() {
    // An option's content copied under a deep <selectedcontent>.
    let deep = "<span>".repeat(400);
    let d = parse(&format!("<select><button>{deep}<selectedcontent></selectedcontent></button><option selected>{deep}INNER</option></select>"));
    assert_eq!(d.text_content(Document::ROOT), "INNERINNER");
}

/// The tree API has no bound (a script may append at any depth): what walks the tree must not recurse.
#[test]
fn a_tree_built_without_the_parser() {
    small_stack(|| {
        let mut d = Document::new();
        let (mut at, mut near) = (Document::ROOT, Document::ROOT);
        for i in 0..N {
            if i == N - 5_000 {
                near = at;
            }
            let e = d.create_element(Namespace::Html, if i % 3 == 0 { "template" } else { "div" }, vec![]);
            d.append(at, e);
            at = d.element(e).unwrap().template_contents.unwrap_or(e);
        }
        let t = d.create(NodeData::Text("INNER".into()));
        d.append(at, t);
        let top = d.document_element().unwrap();
        let copy = d.clone_subtree(top);
        for n in [top, copy] {
            assert!(outer_html(&d, n, SerializeOpts::default()).contains("INNER"));
        }
        // The dump indents by depth, so its text is quadratic: a shallower tree says it does not recurse.
        assert!(html5lib_dump(&d, near).contains("INNER"));
        // Without templates the text is the page's.
        let mut plain = Document::new();
        let mut at = Document::ROOT;
        for _ in 0..N {
            let e = plain.create_element(Namespace::Html, "div", vec![]);
            plain.append(at, e);
            at = e;
        }
        let t = plain.create(NodeData::Text("INNER".into()));
        plain.append(at, t);
        assert_eq!(plain.descendants(Document::ROOT).count(), N + 1);
        assert_eq!(plain.text_content(Document::ROOT), "INNER");
        drop(plain.clone());
        drop(plain);
        drop(d);
    });
}

/// Misnested markup around the bound: the adoption agency, foster parenting, forms and templates never pass it, and every
/// character survives.
#[test]
fn random_markup_never_passes_the_bound() {
    const TAGS: &[&str] = &["div", "b", "i", "a", "p", "form", "table", "tr", "td", "ul", "li", "nobr", "svg", "g", "template", "button", "h1", "font", "u"];
    for seed in 1u64..=300 {
        let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut next = |n: usize| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 33) as usize % n
        };
        let mut html = "<div>".repeat(if seed % 2 == 0 { 495 } else { 0 });
        let (some, close) = (1 + next(TAGS.len()), 2 + next(5));
        let mut letters = 0;
        for _ in 0..4000 {
            let t = TAGS[next(some)];
            match next(close + 3) {
                0 => html += &format!("</{t}>"),
                1 => {
                    html.push('x');
                    letters += 1;
                }
                _ => html += &format!("<{t}>"),
            }
        }
        let d = parse_document(&html, ParseOpts::default());
        let deep = deepest(&d, Document::ROOT);
        assert!(deep <= MAX_TREE_DEPTH, "seed {seed}: {deep} deep, tags {some}, close {close}");
        let kept: usize = d.nodes.iter().map(|n| if let NodeData::Text(t) = &n.data { t.len() } else { 0 }).sum();
        assert_eq!(kept, letters, "seed {seed}");
    }
}
