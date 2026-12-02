# Aether audit oracle (AETHERAUDITORACLECHECK, LEDGER SR1285)

Runs the `audit_*` tests of `handlers/aether/src/engine_tests.rs` in a real headless Chromium, so an audit's "what Chromium
does" is measured, not recalled. Results table of the first full run: `../audit-oracle-SR1285.md`.

- `transpile.js`: lexes each `#[test] fn audit_<x>_*()` body (a Rust subset: let / tuples / closures / ranges / `as` /
  `format!` / `assert!` / `assert_eq!` / `vec!` / method chains) into an async JS function; module `&str` constants are
  read from the same file.
- `runtime.js`: the helpers the audits call, ported once onto Playwright with the same names and semantics, plus
  Rust-ish value methods (`round_`, `is_some_and_`, ...) and the recorder (every assert's left / right / message).
- `manual.js`: hand ports of the bodies the transpiler does not take (engine internals such as `e.surface()`,
  `e.cursor()`, `box_of`; `matches!`; typed closures).
- `run.js`: one browser, one fresh context per test (closed after it), JSONL out.

Settings that make an agreeing fact agree: `sel_engine` / `audit_css_engine` pages are 400x200 loaded as `file://`;
`live_loop_engine` / `audit_js_page` / `audit_js_net` / `audit_api_net` pages are 400x300 served by a Node loopback
server (`http://127.0.0.1:<port>/`, origin normalised to `https://example.com` in probe strings for the live-loop pages;
the `audit_js_server` / `audit_api_server` routes are ported); device pixel ratio 1; fonts: the hermetic set below
(SR1285's runs used the seat's system fonts, Liberation Sans / Serif, DejaVu Sans Mono, Inter). Page script is evaluated through CDP `Runtime.evaluate` with `userGesture: false`
(Playwright's own evaluate grants transient user activation); `tick` / `render_frame` are one animation frame;
`imgalt_px` / `imgalt_ink` read a decoded viewport screenshot; clicks and keys are real Playwright input; staged
navigations are captured at the request (and aborted when routed).

No network: Chromium is launched with
`--host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost" --disable-background-networking
--disable-component-update --no-pings`; by default every request is also routed through a gate that lets only about: /
data: / file: / blob: / 127.0.0.1 continue; `ORACLE_NOROUTE=1` drops the route (needed for `audit_api_`: Playwright
auto-answers CORS preflights for routed requests) and leaves the resolver alone. Each JSONL row logs every request URL.

Run (Node 22 with Playwright available; nothing is installed; page files go to the OS temp dir):

```
node --max-old-space-size=768 run.js /tmp/one.jsonl 0 1 audit_text --only audit_text_tab_size_two_known_defect
ORACLE_NOROUTE=1 node --max-old-space-size=768 run.js /tmp/api.jsonl 0 1 audit_api
```

Arguments: output JSONL, shard index, shard count, audit prefixes, optional `--only a,b`. One worker at a time (a
Chromium per worker). A disagreement is a CANDIDATE: re-measure it by hand on a hand-written page before editing a test.

## Fonts: the hermetic set (AETHERFONTHERMETIC, LEDGER SR1303)

The aether lib-test build measures text with the faces vendored in the tree only (`fonts/`, pinned in
`unaos/firmware/fonts.pins`), through text_host's `set_font_set` installed by the lib-test constructor in
`handlers/aether/src/fonts/mod.rs`, whose `TEST_GENERICS` is the UnaOS browser's role map (every non-mono generic and the
standard font Inter Variable, monospace JetBrains Mono, fallback Inter then Noto Sans). `runtime.js` gives Chromium the same
set: it reads `TEST_GENERICS` from that file, writes `<pages dir>/fonts.conf` (`<dir>` the tree's `fonts/` only, one
`<alias>` per row, hintslight) and launches the browser with `FONTCONFIG_FILE` pointing at it, and every page gets CDP
`Page.setFontFamilies` (standard / serif / sansSerif / fixed / cursive / fantasy = each row's first family).
`ORACLE_SYSTEM_FONTS=1` keeps the machine's fontconfig (the SR1285 setting, for telling a font-caused disagreement from a
standing one).

`control.js` is the proof Chromium honours it: one page measured both ways. On the seat (Chrome for Testing
158.0.8127.36), 16px "Hamburgefonstiv 0123": hermetic `sans-serif` = `serif` = `system-ui` = `'Inter Variable'` 170.84,
`monospace` 192.02, `'Noto Sans'` 172.375, an uninstalled `'Liberation Sans'` / `Arial` falls to the standard font
(170.84); system fontconfig `sans-serif` 160.98 (Liberation Sans). Zero requests either way.

Run (scratch, never the OS temp dir; one worker):

```
ORACLE_PAGES=<scratch> TMPDIR=<scratch>/tmp node --max-old-space-size=768 control.js
ORACLE_PAGES=<scratch> TMPDIR=<scratch>/tmp node --max-old-space-size=768 run.js <scratch>/a.jsonl 0 1 audit_text audit_css audit_js audit_forms   # the transpiler takes these four (and audit_api)
```

Results of the SR1303 run: `../audit-oracle-SR1303.md`.

