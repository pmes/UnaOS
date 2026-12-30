//! M2 — tree construction (§13.2.6) + the arena DOM against the html5lib tree tests, which live in
//! web-platform-tests `html/syntax/parsing/resources/*.dat` (fetched at test time, see vectors.txt). Run with
//! processing instructions ON, then OFF over the tests that hold no `<?`. The parser runs with scripting DISABLED: tests marked
//! `#script-on` are skipped (counted), unmarked and `#script-off` tests run. Comparison is the html5lib dump
//! format, exact. Parse errors are not compared.

mod common;

use common::{fetch, file_name, parse_dat, vectors, DatTest};
use html_core::serialize::html5lib_dump;
use html_core::{parse_document, parse_fragment, Document, Namespace, ParseOpts, QuirksMode};

pub fn run_one(t: &DatTest, pi: bool) -> String {
    let opts = ParseOpts { processing_instructions: pi, ..ParseOpts::default() };
    match &t.fragment {
        None => {
            let doc = parse_document(&t.data, opts);
            html5lib_dump(&doc, Document::ROOT)
        }
        Some(ctx) => {
            let (ns, local) = match ctx.split_once(' ') {
                Some(("svg", l)) => (Namespace::Svg, l),
                Some(("math", l)) => (Namespace::MathMl, l),
                _ => (Namespace::Html, ctx.as_str()),
            };
            let (doc, frag) = parse_fragment(ns, local, Vec::new(), &t.data, QuirksMode::NoQuirks, opts);
            html5lib_dump(&doc, frag)
        }
    }
}

#[test]
fn html5lib_tree_construction() {
    let files = vectors("tree");
    let (mut pass, mut total, mut skipped) = (0, 0, 0);
    let mut all_fails = Vec::new();
    for (url, sha) in &files {
        let Some(text) = fetch(url, sha) else { return };
        let fname = file_name(url);
        let tests = parse_dat(&text);
        let (mut fp, mut ft, mut fs) = (0, 0, 0);
        for (i, t) in tests.iter().enumerate() {
            if t.script == Some(true) {
                fs += 1;
                continue;
            }
            let want = t.document.trim_end_matches('\n');
            for pi in [true, false] {
                if !pi && t.data.contains("<?") {
                    continue;
                }
                ft += 1;
                let got = std::panic::catch_unwind(|| run_one(t, pi)).unwrap_or_else(|_| String::from("<PANIC>"));
                if got.trim_end_matches('\n') == want {
                    fp += 1;
                    continue;
                }
                all_fails.push(format!(
                    "{fname}#{i} pi={pi} data={:?} ctx={:?}\n--- want\n{want}\n--- got\n{}",
                    t.data,
                    t.fragment,
                    got.trim_end_matches('\n')
                ));
            }
        }
        println!("tree {fname:45} {fp:4}/{ft:<4}{}", if fs > 0 { format!(" ({fs} script-on skipped)") } else { String::new() });
        pass += fp;
        total += ft;
        skipped += fs;
    }
    println!("tree TOTAL {pass}/{total} ({skipped} script-on skipped)");
    for f in &all_fails {
        println!("FAIL {f}\n");
    }
    assert!(all_fails.is_empty(), "{} tree-construction failures", all_fails.len());
}
