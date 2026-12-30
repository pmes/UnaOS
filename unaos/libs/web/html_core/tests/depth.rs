//! AETHERDEEP (LEDGER SR10595, the cloud's SR2051): no page is too deep. The parser bounds the tree at `MAX_TREE_DEPTH`
//! and drops nothing; what walks a tree in this core takes one of any depth. Everything runs on a 256 KiB stack, the one
//! of a program that says nothing (`-z stack-size=0x40000`): an overflow ends the test process.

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

/// The processor time this thread has had, in ms: other programs may have the machine. Where the system does not say, the clock.
fn thread_ms() -> u128 {
    static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    let ns = std::fs::read_to_string("/proc/thread-self/schedstat").ok().and_then(|s| s.split(' ').next()?.parse::<u128>().ok());
    ns.map_or_else(|| START.elapsed().as_millis(), |ns| ns / 1_000_000)
}

/// No page of 2 MB takes long, whatever it repeats: end tags that close nothing, what a deep stack is searched for, tables in
/// a deep stack, attributes, options.
#[test]
fn a_page_parses_in_a_second() {
    // An unoptimised build says nothing about time: a smaller page there, for the depth alone.
    const SIZE: usize = if cfg!(debug_assertions) { 1 << 17 } else { 2 << 20 };
    let page = |head: &str, first: &str, then: &str| {
        let mut s = String::from(head);
        s += &first.repeat(SIZE / 2 / first.len());
        s += &then.repeat(SIZE / 2 / then.len());
        s
    };
    let attrs = |sep: &str, end: &str| (0..SIZE / 14).map(|i| format!("{sep}a{i}{end}")).collect::<String>();
    let mut pages: Vec<(String, String)> = [
        ("", "<span>", "</x>"), ("<x><div>", "<span>", "</x>"), ("<p><button>", "<span>", "<div>"), ("<p><button>", "<span>", "</p>"),
        ("", "<div>", "<li></li>"), ("", "<div>", "<dd>"), ("<b>", "<span>", "x"), ("<b><div>", "<span>", "</b>"), ("", "<span>", "<table></table>"),
        ("<table>", "<span>", "<table></table>"), ("<table>", "<span>", "x"), ("<table><tr><td>", "<span>", "</td><td>"), ("<svg>", "<g>", "</x>"),
        ("", "<span>", "<form></form>"), ("", "<span>", "<template></template>"), ("", "<template>", "</x>"), ("", "<div>", "x"),
        ("", "<div>", "<br>"), ("", "<table>", "</x>"), ("", "<table><tr><td>", "</tr>"), ("<select>", "<option>", "<option>x</option>"),
        ("<select>", "<option selected>", "<option selected>"), ("<select size=3>", "<option>", "<option>"), ("", "<a href=x>", "</b>"),
        ("", "<nobr>", "</nobr>"), ("", "<div>", "</div>"), ("", "<b><div>", "</b>"), ("", "</x>", "</p>"), ("", "<h1>", "</h2>"),
    ].iter().map(|(h, a, b)| (format!("{h} {a}… {b}…"), page(h, a, b))).collect();
    pages.push(("attributes".into(), format!("<p {}>", attrs(" ", ""))));
    pages.push(("body attributes".into(), attrs("<body ", ">")));
    pages.push(("bold, each its own".into(), format!("{}{}", &attrs("<b ", ">")[..SIZE / 2], "</i>".repeat(SIZE / 8))));
    let time = |html: &str| {
        let t = thread_ms();
        let d = parse_document(html, ParseOpts::default());
        (thread_ms() - t, d)
    };
    // Under a second on a quiet machine, and each doubles with its size. On a busy one everything is slower: a page may then
    // take ten times what a flat page of its size takes now. A search of the whole stack takes minutes.
    let limit = 1000.max(10 * time(&"<p>x</p>".repeat(SIZE / 8)).0);
    let mut slow = Vec::new();
    for (name, html) in &pages {
        let (mut ms, d) = time(html);
        assert!(deepest(&d, Document::ROOT) <= MAX_TREE_DEPTH, "{name}");
        for _ in 0..2 {
            if ms >= 1000 && !cfg!(debug_assertions) {
                ms = ms.min(time(html).0);
            }
        }
        println!("{ms:6} ms of {limit}  {name}");
        if ms >= limit {
            slow.push(format!("{name}: {ms} ms"));
        }
    }
    assert!(cfg!(debug_assertions) || slow.is_empty(), "{slow:?}");
}

/// What the bound places beside its element names that element, through every road a node is placed by; and a text never
/// joins one that left another element.
#[test]
fn a_node_beside_its_element_names_it() {
    let deep = |n: usize, html: &str| parse(&format!("{}{html}", "<div>".repeat(n)));
    let at = |d: &Document, id: &str| d.descendants(Document::ROOT).find(|&n| d.element_id(n) == Some(id)).unwrap();
    let texts = |d: &Document| -> Vec<(String, Option<String>)> {
        d.descendants(Document::ROOT)
            .filter_map(|n| match d.data(n) {
                NodeData::Text(t) => Some((t.clone(), d.left(n).map(|l| d.element_id(l).unwrap_or("?").to_string()))),
                _ => None,
            })
            .collect()
    };
    let d = deep(509, "<i id=a>one<b id=b>two</b>three</i>four");
    assert_eq!(d.left(at(&d, "b")), Some(at(&d, "a")));
    let named = |v: &[(&str, Option<&str>)]| v.iter().map(|(t, l)| (t.to_string(), l.map(String::from))).collect::<Vec<_>>();
    assert_eq!(texts(&d), named(&[("one", Some("a")), ("two", Some("b")), ("three", Some("a")), ("four", None)]));
    // What a table that left an element puts out before itself left it too.
    let d = deep(509, "<i id=a><table id=t>FOSTERED<tr><td>cell");
    assert_eq!(texts(&d)[0], ("FOSTERED".into(), Some("a".into())));
    // A page of ordinary depth records nothing.
    assert!(!deep(400, "<i id=a>one<b id=b>two</b>three</i>four").any_left());
    // The copy of an option's content is hidden by what hides the original.
    let mut d = deep(509, "<i id=a>one<b id=b>two</b></i>");
    let above = d.parent(at(&d, "a")).unwrap();
    let copy = d.clone_subtree(above);
    let kids: Vec<NodeId> = d.children(copy).collect();
    assert_eq!(kids.iter().map(|&k| d.left(k)).collect::<Vec<_>>(), [None, Some(kids[0]), Some(kids[0]), Some(kids[2])]);
}

/// A selector asks for parents, siblings and first children: past the bound they are the ones the markup gives.
#[test]
fn the_markups_tree_is_the_same_at_any_depth() {
    let html = "<i id=a>x<b id=b><u id=c>y</u><u id=d></u></b>z<b id=e></b><b id=f><u id=g><s id=h>w</s></u></b></i><i id=j><b id=k></b></i>";
    let relations = |n: usize| {
        let d = parse(&format!("{}{html}", "<div>".repeat(n)));
        let id = |n: Option<NodeId>| n.and_then(|n| d.element_id(n)).unwrap_or("-").to_string();
        let mut all: Vec<[String; 5]> = d
            .descendants(Document::ROOT)
            .filter(|&n| d.element_id(n).is_some())
            .map(|n| [id(Some(n)), id(d.parent_in_markup(n)), id(d.prev_in_markup(n)), id(d.next_in_markup(n)), id(d.first_child_in_markup(n))])
            .collect();
        all.sort();
        all
    };
    let shallow = relations(3);
    assert_eq!(shallow.len(), 10);
    for n in (500..514).chain([600]) {
        assert_eq!(relations(n), shallow, "{n}");
    }
}
