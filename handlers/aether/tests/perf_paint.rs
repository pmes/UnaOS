//! AETHERPAINTPERF (LEDGER SR130): how much of the document a frame pays for, before and after the scopes.
//!
//! Three fixtures, each driven twice on a fresh engine — BEFORE with every scope off (`perf::set_scoped(false)`:
//! whole cascade, every box painted, no glyph-run cache, viewport damage per animation frame) and AFTER with them
//! on — reading `aether::perf` counters over the measured frames:
//!
//! * `list` — 2,000 rows (`.row:nth-child(odd)` zebra), one visible row's text changes by script: the restyle
//!   re-cascades that row only; AETHERPAINTPERF2 (SR132): the relayout keeps the previous tree and taffy re-lays
//!   the row, its text and their ancestors only (laid_out ≤ 16 of 4,004); the frame after it damages the changed
//!   row's ink, not the viewport, and paints the boxes that ink meets.
//! * `spa` — AETHERPAINTPERF2 (SR132): 2,000 rows in 40 pages of 50; script replaces the first page's 50 rows
//!   by `innerHTML` (an SPA re-render): the restyle re-cascades that page, the relayout re-lays it and its
//!   ancestors (laid_out ≤ 120), the frame damages the replaced rows' ink.
//! * `anim` — 300 boxes, one with a `background-color` CSS animation: ten frames, each damaging only the
//!   animated box's ink, no cascade, no layout.
//! * `keys` — a form field and 200 paragraphs, 20 typed characters: each frame damages the field only.
//!
//! Each fixture also checks BYTE IDENTITY: the scoped frame equals the frame the whole-page path paints from
//! the same state (scopes off, a whole relayout where it re-samples nothing, viewport damage).
//!
//! Run: `cargo test -p aether --test perf_paint -- --nocapture` (each fixture prints one `PAINTPERF` line).

use aether::{perf, AetherEngine};

const URL: &str = "http://paintperf.test/";

fn load(html: &str, scoped: bool) -> AetherEngine {
    perf::set_scoped(scoped);
    init(); let mut e = AetherEngine::new();
    e.load_html(URL, html, true);
    if let Some(js) = e.js_engine.as_mut() {
        aether::event_loop::settle(js, 1000);
    }
    e.relayout(); // the load's first cascade and layout (the shell's first frame does this; headless, we do)
    e.tick();
    e.render_frame(); // the first frame: viewport damage from the load
    e
}

fn eval(e: &mut AetherEngine, src: &str) -> String {
    let js = e.js_engine.as_mut().expect("page has a script engine");
    js.eval_string(src).unwrap_or_else(|err| format!("THROW {err}"))
}

/// A whole-page frame of the engine's current state: scopes off, the viewport damaged.
fn whole_frame(e: &mut AetherEngine, relayout: bool) -> Vec<u8> {
    perf::set_scoped(false);
    if relayout {
        e.relayout();
    }
    e.damage_rects.push((0, 0, e.width, e.height));
    e.render_frame();
    perf::set_scoped(true);
    e.surface().to_vec()
}

fn same_frame(scoped: &[u8], whole: &[u8], width: u32, what: &str) {
    if scoped != whole {
        let i = scoped.iter().zip(whole).position(|(a, b)| a != b).unwrap_or(0) / 4;
        panic!("{what}: the scoped frame differs from the whole-page frame, first at pixel ({}, {})", i as u32 % width, i as u32 / width);
    }
}

fn line(fixture: &str, elements: usize, before: &perf::Counters, after: &perf::Counters) {
    println!(
        "PAINTPERF fixture={fixture} elements={elements} before: cascaded={} laid_out={} painted={} glyph_hits={} | after: cascaded={} laid_out={} painted={} skipped={} glyph_hits={} scoped_restyles={} whole_restyles={}",
        before.cascaded, before.laid_out, before.painted, before.glyph_hits,
        after.cascaded, after.laid_out, after.painted, after.skipped, after.glyph_hits, after.scoped_restyles, after.whole_restyles,
    );
}

fn list_html() -> String {
    let rows: String = (0..2000).map(|i| format!("<div class=\"row\">Row {i}</div>")).collect();
    format!(
        "<!doctype html><html><head><style>\
         body {{ margin: 0; font: 14px sans-serif }}\
         .row {{ height: 18px; padding: 0 4px }}\
         .row:nth-child(odd) {{ background: rgb(238, 238, 238) }}\
         .row.sel {{ color: rgb(200, 0, 0) }}\
         </style></head><body><div id=\"list\">{rows}</div></body></html>"
    )
}

/// One visible row's text changes (textContent: the row's children are replaced).
fn list_measure(scoped: bool) -> (perf::Counters, AetherEngine) {
    let mut e = load(&list_html(), scoped);
    perf::reset();
    assert_eq!(eval(&mut e, "document.getElementById('list').children[5].textContent = 'Row five, changed'; 'ok'"), "ok");
    e.tick(); // the mutation relayouts
    e.render_frame();
    (perf::counters(), e)
}

#[test]
fn list_row_text_change() {
    let elements = 2005; // html, head, style, body, #list and 2,000 rows
    let (before, _) = list_measure(false);
    let (after, mut e) = list_measure(true);
    line("list", elements, &before, &after);
    assert!(before.cascaded >= 2000, "the whole cascade runs every element: {before:?}");
    assert_eq!((after.scoped_restyles, after.whole_restyles), (1, 0), "the restyle is scoped: {after:?}");
    // The changed row's children changed and a selector reads sibling structure: the row's subtree re-cascades.
    assert!(after.cascaded <= 4, "a one-row change re-cascades at most 4 of {elements} elements: {after:?}");
    // The viewport (800x600) shows ~35 rows of 18 px: the index paints those and the ancestors.
    // AETHERPAINTPERF2 (SR132): the kept tree re-lays the document node, html, body, #list, the row and its new text.
    assert!(before.laid_out >= 4000, "a whole relayout lays out every box: {before:?}");
    assert!(after.laid_out <= 16, "a one-row text change re-lays at most 16 of 4,004 boxes: {after:?}");
    // AETHERPAINTPERF2 (SR132): the frame damages the changed row's ink (its neighbours' ink overhangs it), not the
    // viewport: the ancestors and a handful of rows paint, and the unchanged ones among them redraw from the run cache.
    assert!(after.painted <= 30, "the paint touches the changed row's neighbourhood only: {after:?}");
    assert!(after.skipped >= 1900, "the off-screen rows are skipped: {after:?}");
    assert!(after.glyph_hits >= 1, "an unchanged row in the damage redraws from the run cache: {after:?}");
    let scoped = e.surface().to_vec();
    let whole = whole_frame(&mut e, true);
    same_frame(&scoped, &whole, e.width, "list");
}

fn spa_html() -> String {
    let pages: String = (0..40)
        .map(|p| {
            let rows: String = (0..50).map(|r| format!("<div class=\"row\">Row {}</div>", p * 50 + r)).collect();
            format!("<div class=\"page\">{rows}</div>")
        })
        .collect();
    format!(
        "<!doctype html><html><head><style>\
         body {{ margin: 0; font: 14px sans-serif }}\
         .row {{ height: 18px; padding: 0 4px }}\
         .row:nth-child(odd) {{ background: rgb(238, 238, 238) }}\
         </style></head><body><div id=\"list\">{pages}</div></body></html>"
    )
}

/// The first page's 50 rows are replaced by `innerHTML` (an SPA re-render of one page of the list).
fn spa_measure(scoped: bool) -> (perf::Counters, AetherEngine) {
    let mut e = load(&spa_html(), scoped);
    perf::reset();
    let js = "var p = document.getElementById('list').children[0]; var h = ''; \
              for (var i = 0; i < 50; i++) h += '<div class=\"row\">Fresh row ' + i + '</div>'; \
              p.innerHTML = h; 'ok'";
    assert_eq!(eval(&mut e, js), "ok");
    e.tick(); // the mutation relayouts
    e.render_frame();
    (perf::counters(), e)
}

#[test]
fn spa_page_replaced_by_inner_html() {
    let elements = 2045; // html, head, style, body, #list, 40 pages and 2,000 rows
    let (before, _) = spa_measure(false);
    let (after, mut e) = spa_measure(true);
    line("spa", elements, &before, &after);
    assert!(before.cascaded >= 2000, "the whole cascade runs every element: {before:?}");
    assert!(before.laid_out >= 4000, "a whole relayout lays out every box: {before:?}");
    assert_eq!((after.scoped_restyles, after.whole_restyles), (1, 0), "the innerHTML change is recorded, the restyle scoped: {after:?}");
    // The page's children changed and a selector reads sibling structure: the page's subtree (the page, 50 rows).
    assert!(after.cascaded <= 60, "a 50-row re-render re-cascades at most 60 of {elements} elements: {after:?}");
    // The document node, html, body, #list, the page, its 50 rows and their 50 texts.
    assert!(after.laid_out <= 120, "a 50-row re-render re-lays at most 120 of 4,044 boxes: {after:?}");
    assert!(after.painted <= 100, "the paint touches at most 100 of {elements} boxes: {after:?}");
    let scoped = e.surface().to_vec();
    let whole = whole_frame(&mut e, true);
    same_frame(&scoped, &whole, e.width, "spa");
}

fn anim_html() -> String {
    let boxes: String = (0..300).map(|i| if i == 150 { "<div class=\"b\" id=\"a\"></div>".to_string() } else { "<div class=\"b\"></div>".to_string() }).collect();
    format!(
        "<!doctype html><html><head><style>\
         body {{ margin: 0 }}\
         #grid {{ display: flex; flex-wrap: wrap; width: 800px }}\
         .b {{ width: 30px; height: 30px; margin: 4px; background-color: rgb(0, 120, 200) }}\
         #a {{ animation: pulse 1s linear infinite }}\
         @keyframes pulse {{ from {{ background-color: rgb(255, 0, 0) }} to {{ background-color: rgb(0, 0, 255) }} }}\
         </style></head><body><div id=\"grid\">{boxes}</div></body></html>"
    )
}

/// Ten animation frames; the largest per-frame counts.
fn anim_measure(scoped: bool) -> (perf::Counters, perf::Counters, AetherEngine) {
    let mut e = load(&anim_html(), scoped);
    e.tick(); // the animation's first frame starts it
    e.render_frame();
    perf::reset();
    let mut worst = perf::Counters::default();
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        e.tick();
        e.render_frame();
        let f = perf::last_frame();
        worst.cascaded = worst.cascaded.max(f.cascaded);
        worst.laid_out = worst.laid_out.max(f.laid_out);
        worst.painted = worst.painted.max(f.painted);
        worst.skipped = worst.skipped.max(f.skipped);
    }
    (perf::counters(), worst, e)
}

#[test]
fn one_animated_box() {
    let elements = 305; // html, head, style, body, #grid and 300 boxes
    let (before, before_worst, _) = anim_measure(false);
    let (after, worst, mut e) = anim_measure(true);
    line("anim", elements, &before, &after);
    println!("PAINTPERF fixture=anim per-frame-max before: painted={} | after: cascaded={} laid_out={} painted={}", before_worst.painted, worst.cascaded, worst.laid_out, worst.painted);
    assert!(before_worst.painted >= 300, "viewport damage paints every box: {before_worst:?}");
    assert_eq!((worst.cascaded, worst.laid_out), (0, 0), "a paint-only animation frame neither cascades nor lays out");
    // The document node, html, body, #grid and #a.
    assert!(worst.painted <= 8, "an animation frame paints at most 8 of {elements} boxes: {worst:?}");
    let scoped = e.surface().to_vec();
    let whole = whole_frame(&mut e, false); // no relayout: it would sample the animation at a later time
    same_frame(&scoped, &whole, e.width, "anim");
}

fn keys_html() -> String {
    let paras: String = (0..200).map(|i| format!("<p>Paragraph {i} of the page under the field.</p>")).collect();
    format!(
        "<!doctype html><html><head><style>body {{ margin: 0; font: 14px sans-serif }} #f {{ width: 300px }}</style></head>\
         <body><form><input id=\"f\" autofocus></form>{paras}</body></html>"
    )
}

/// Twenty typed characters, a frame after each; the largest per-frame counts.
fn keys_measure(scoped: bool) -> (perf::Counters, perf::Counters, AetherEngine) {
    let mut e = load(&keys_html(), scoped);
    perf::reset();
    let mut worst = perf::Counters::default();
    for k in 0..20 {
        let ch = (b'a' + (k % 26) as u8) as char;
        e.handle_event(aether::api::events::Event::Text(ch.to_string()));
        e.render_frame();
        let f = perf::last_frame();
        worst.cascaded = worst.cascaded.max(f.cascaded);
        worst.laid_out = worst.laid_out.max(f.laid_out);
        worst.painted = worst.painted.max(f.painted);
    }
    (perf::counters(), worst, e)
}

#[test]
fn twenty_keystrokes() {
    let elements = 206; // html, head, style, body, form, input and 200 paragraphs
    let (before, before_worst, _) = keys_measure(false);
    let (after, worst, mut e) = keys_measure(true);
    line("keys", elements, &before, &after);
    println!("PAINTPERF fixture=keys per-frame-max before: painted={} | after: cascaded={} laid_out={} painted={}", before_worst.painted, worst.cascaded, worst.laid_out, worst.painted);
    assert_eq!(eval(&mut e, "document.getElementById('f').value"), "abcdefghijklmnopqrst");
    assert!(before_worst.painted >= 200, "the classic walk reaches every box: {before_worst:?}");
    // AETHERPAINTPERF2 (SR132): laid_out 0 — typing changes the field's value, which no box's layout reads here
    // (the field keeps its specified width), so no relayout runs at all.
    assert_eq!((worst.cascaded, worst.laid_out), (0, 0), "typing without a listener neither cascades nor lays out");
    // The document node, html, body, form and the field.
    assert!(worst.painted <= 8, "a keystroke frame paints at most 8 of {elements} boxes: {worst:?}");
    let scoped = e.surface().to_vec();
    let whole = whole_frame(&mut e, true);
    same_frame(&scoped, &whole, e.width, "keys");
}

#[test]
fn wire_line_shape() {
    let c = perf::Counters { cascaded: 1, laid_out: 2, painted: 3, glyph_hits: 4, ..Default::default() };
    assert_eq!(perf::wire_line(&c), ":: paintperf: cascaded=1 laid_out=2 painted=3 glyph_hits=4 ::");
}

// ---- AETHERTESTROOTS (LEDGER SR696): storage under the process root (named tail block) ----

/// Re-roots this binary's storage (and the font index) under cargo's target tmp dir before its first engine.
fn init() {
    aether::storage::init_root(env!("CARGO_TARGET_TMPDIR"), "perf-paint");
}

// ---- AETHER-TYPED-RELAYOUT (LEDGER SR1696): a key lays out nothing, unless something reads the value ----

/// Types `text` into `e`'s focused field and paints: the boxes laid out, and the frame.
fn key(e: &mut AetherEngine, text: &str) -> (u64, Vec<u8>) {
    perf::reset();
    e.handle_event(aether::api::events::Event::Text(text.to_string()));
    e.render_frame();
    (perf::counters().laid_out, e.surface().to_vec())
}

/// The field shows every character as it is typed: each frame is the one a whole relayout paints, and not the one before.
#[test]
fn typed_text_paints_without_a_relayout() {
    let frames = |scoped: bool| -> Vec<Vec<u8>> {
        let mut e = load(&keys_html(), scoped);
        (0..20u8)
            .map(|k| {
                let (laid, frame) = key(&mut e, &char::from(b'a' + k).to_string());
                assert_eq!(laid == 0, scoped, "key {k}");
                let want: String = (0..=k).map(|c| char::from(b'a' + c)).collect();
                assert_eq!(eval(&mut e, "document.getElementById('f').value"), want);
                frame
            })
            .collect()
    };
    let (whole, scoped) = (frames(false), frames(true));
    perf::set_scoped(true);
    for k in 0..20 {
        same_frame(&scoped[k], &whole[k], 800, &format!("key {k}"));
        assert!(k == 0 || scoped[k] != scoped[k - 1], "key {k} shows");
    }
}

/// What a page is given, the character typed, and whether the key must lay the page out: each frame is the whole one.
#[test]
fn typed_value_read_by_the_page() {
    let field = r#"<form><input id="f" placeholder="p" autofocus></form><p>after</p>"#;
    let need = r#"<form><input id="f" required autofocus></form><p>after</p>"#;
    let number = r#"<form><input id="f" type="number" min="1" max="5" autofocus></form><p>after</p>"#;
    let auto = r#"<input id="f" dir="auto" autofocus><p>after</p>"#;
    let shadow = r#"<input id="f" autofocus><div id="h"></div><p>after</p><script>document.getElementById('h').attachShadow({ mode: 'open' }).innerHTML = '<b>s</b>'</script>"#;
    for (css, body, text, relays) in [
        ("p { color: red } input:focus { color: green } input:enabled { width: 90px }", field, "a", false),
        ("input:placeholder-shown { background: red }", field, "a", true),
        ("p { color: red } body:has(input:placeholder-shown) p { padding-left: 40px }", field, "a", true),
        ("form:invalid { padding: 20px }", need, "a", true),
        ("form:valid + p { padding: 20px }", need, "a", true),
        ("input:not(:invalid) { background: red }", need, "a", true),
        ("input:out-of-range { background: red }", number, "9", true),
        ("input:optional { background: red }", need, "a", true),
        ("input[value='a'] { background: red }", field, "a", true),
        ("input[value^=x] { background: red }", field, "a", true),
        ("@container (min-width: 1px) { p { color: red } }", field, "a", true),
        ("", auto, "\u{5e9}", true),
        ("", shadow, "a", true),
    ] {
        let mut e = load(&format!("<!doctype html><html><head><style>body {{ margin: 0 }} {css}</style></head><body>{body}</body></html>"), true);
        let (laid, got) = key(&mut e, text);
        assert_eq!(eval(&mut e, "document.getElementById('f').value"), text, "{css}");
        assert_eq!(laid > 0, relays, "{css} {body}: {laid} laid out");
        let whole = whole_frame(&mut e, true);
        same_frame(&got, &whole, e.width, &format!("{css} {body}"));
    }
}

/// A sheet that comes between two keys, by each road a script has, is read by the second.
#[test]
fn typed_after_a_sheet_came() {
    for (js, css) in [
        ("var s = document.createElement('style'); s.textContent = 'form:invalid { padding: 30px }'; document.head.appendChild(s)", ""),
        ("document.styleSheets[0].insertRule('form:invalid { padding: 30px }', 0)", ""),
        ("var s = new CSSStyleSheet(); s.replaceSync('form:invalid { padding: 30px }'); document.adoptedStyleSheets = [s]", ""),
        ("document.styleSheets[1].disabled = false", "form:invalid { padding: 30px }"),
    ] {
        let more = if css.is_empty() { String::new() } else { format!("<style id=\"s\">{css}</style><script>document.styleSheets[1].disabled = true</script>") };
        let mut e = load(&format!("<!doctype html><html><head><style>body {{ margin: 0 }}</style>{more}</head><body><form><input id=\"f\" maxlength=\"9\" minlength=\"3\" autofocus></form><p>after</p></body></html>"), true);
        assert_eq!(key(&mut e, "a").0, 0, "{js}");
        eval(&mut e, &format!("{js}; 'ok'"));
        for text in ["b", "c"] {
            let (laid, got) = key(&mut e, text); // no tick between: the sheet has not been cascaded yet
            assert!(laid > 0, "{js}");
            let whole = whole_frame(&mut e, true);
            same_frame(&got, &whole, e.width, js);
        }
    }
}

/// A field in an iframe always lays out: its document is cascaded on its own road, which keeps no record to ask. (That the
/// frame's picture then lacks the typed text is older than this: its snapshot carries no live values, AETHER-FRAME-LIVE-VALUE.)
#[test]
fn typed_in_a_frame() {
    let mut e = load(r#"<!doctype html><html><body><iframe id="i" srcdoc="<input id='f' placeholder='p'>"></iframe></body></html>"#, true);
    eval(&mut e, "document.getElementById('i').contentDocument.getElementById('f').focus(); 'ok'");
    e.tick();
    e.render_frame();
    let (laid, got) = key(&mut e, "a");
    assert_eq!(eval(&mut e, "document.getElementById('i').contentDocument.getElementById('f').value"), "a");
    assert!(laid > 0);
    let whole = whole_frame(&mut e, true);
    same_frame(&got, &whole, e.width, "a frame's field");
}
