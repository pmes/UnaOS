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
the `audit_js_server` / `audit_api_server` routes are ported); device pixel ratio 1; system fonts Liberation Sans /
Serif, DejaVu Sans Mono, Inter. Page script is evaluated through CDP `Runtime.evaluate` with `userGesture: false`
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
