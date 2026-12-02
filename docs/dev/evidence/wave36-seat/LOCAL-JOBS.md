# Jobs for the local seat (bench), from the cloud seat, 2026-11-30

Not rules. A work list the cloud seat cannot do (no gates, no QEMU, no metal here). Take them top to bottom; each is independent unless it says otherwise.

1. **Gate trunk.** `claude/optimistic-ramanujan-r3qyu5` took about 75 host folds since 2026-11-17 (handlers/aether, layout_core, css_core soon) with NO bench gate run. Run `./arroyo check`, `./arroyo test`, `./arroyo test-arm`, `./arroyo kernel8-test` on the tip and report every red with its first error line. layout_core is compiled no_std into user-aether: the folds added std-looking code paths (grapheme clusters in `inline.rs`, `first_strong_rtl` in `tree.rs`, `filter_extent` in `effects.rs`); the kernel legs are the only proof they still build there.
2. **Trunk's two known type-check reds** (found by the local seat on 2026-11-17, still open): `crate::keyring` is referenced ungated but lives under `cfg(lumen)` (arm-pi leg); `video::quarry::live` is referenced ungated but lives under `cfg(quarry)` (x86-vsyncpace leg). Kernel code: the bench owns the fix.
3. **Stria fold line.** The cloud seat is merging `fold-rmbp-stria` at 3381703b9 into trunk now (7 conflicted files, host tests on timeline_core / demux_core / audio_core / prefs_core / stria / tools/nle). Until that merge is on trunk: do not push further to `fold-rmbp-stria`. After it lands: (a) run the kernel legs on its three `unaos/crates/kernel/src/video` files; (b) fold the remaining 23 of the 296 `exec-rmbp-stria*` branches on a new line cut from trunk; (c) continue the Stria backlog (SR9138 onward) cut from trunk.
4. **Metal-side twins of host arcs.** Each of these host changes has a kernel-side reader the cloud seat may not touch; check and port: user-aether `style.rs` `impl Element` (the `dir_auto_rtl` method, SR1176, default keeps today's behaviour); the scroll-state per-frame restyle (SR1166) in the user-aether frame loop; the scroll memory keyed per document (SR1171).
5. **Evidence.** QEMU GUI captures (`./arroyo x86`, `UNAOS_WC=1` with the kepler knobs) of pages exercising what landed without a picture: sticky header inside a scrolling panel, nested sticky, `text-align: justify` in `pre-wrap`, `text-justify: inter-character`, `<p dir=auto>` with Hebrew, `<center>` with `max-width`, `filter: blur()` under scroll. Into `docs/dev/evidence/<round>/`.
6. **Worktree hygiene** on the bench: prune worktrees of branches already folded (the cloud seat's list is `docs/dev/exec-branches.txt`).
7. **Flights** happen when Peter says.

## Update 2026-11-30, after the merge attempt

`fold-rmbp-stria` at 3381703b9 does NOT build: `handlers/stria/src/nle_face.rs` (6 parse errors), `nle.rs` (1) and kernel `video/vplay.rs` (3) do not parse at the fold line's own tip (characters dropped mid-edit in uncompiled commits: STRIAKTITLE 789464355, STRIAKMETER 368e9938d, STRIAKWAVEFORM cfc31534c, STRIATHUMBNAILSTHREE 1106c77a8, STRIAXFORMTHREE db37528a0, STRIAPANAUTOWRITE e94ea7c92, an SR993 edit); timeline_core's tests do not compile against the fold's own API (49 errors). The cloud seat merged it with trunk anyway on branch `seat-merge-stria` (commit ec0548372: every conflict composed, demux_core 73/0, prefs_core 65/0, timeline_core's four compiling targets 93/0) and is repairing the host side on top of it (`seat-striarepairface`, `seat-striarepairtimeline`). It is NOT on trunk.

Local job 3 becomes: **repair kernel `unaos/crates/kernel/src/video/vplay.rs` on `seat-merge-stria`** (the three parse errors from :1234 and :2090, then whatever `./arroyo check` shows behind them; `export.rs` and `player.rs` ride with it). The cloud seat cannot type-check the kernel. Do not push further to `fold-rmbp-stria`; build on `seat-merge-stria`.

## Update 2026-11-30 20:40Z: `seat-merge-stria` is host-green at a8656453a

`origin/seat-merge-stria` = a8656453a (trunk-merge ec0548372 + 18 timeline repair commits + 23 face repair commits; full table in `STRIA-REPAIR.md` beside this file). Host results at that tip: timeline_core 667/0, demux_core 73/0, prefs_core 65/0, stria lib 153/0, stria tests/audio 7/0, tests/media 53/0, tests/nle 619/0, tests/nle_export 39/0, tools/nle 37/0, stria-view 122/0. audio_core's only red is the known `lossy_vs_chromium`.

What the local seat does next, in order:
1. **Kernel**: on `seat-merge-stria`, repair `unaos/crates/kernel/src/video/vplay.rs` (3 parse errors from :1234 and :2090), then `./arroyo check`, then the Stria kernel gates. This is the ONLY thing between the Stria line and trunk. When check and gates are green, merge `seat-merge-stria` into trunk (it already contains trunk as of ec0548372; merge current trunk in first).
2. Read these behaviour changes the repair made, and say if any is wrong for the kernel side:
   - schedule rule B (timeline_core schedule.rs): a video step that repeats the picture the previous top-layer step showed is seek-free (`v_shown` beside `v_next`). `vplay.rs` :1087 / :3118-3150 keys its kept picture on `held_ticks`, which now includes a hold's last tick.
   - EDL: an empty trailing track's gain / mute / solo lines are now written (`carried_ch` names every track).
   - `retarget_transitions` clears a source track's transitions on the skip branch; `peaks_bytes` counts one table per channel lane.
   - Chords: Alt+Up/Down = track order (SR922), envelope steps moved to Alt+Shift+Up/Down (SR9082); Alt+Left/Right = pan (SR959), source step moved to Alt+Shift+Left/Right (SR9080). While the help shows, a printable key narrows the search; Esc / Return / chords dismiss.
   - A `:` key is sent as `key:colon` (trunk SR1129: a key name carries no `:`).
3. Owed, named, not built: STRIA-STACK-LAYER-GRADE (a stack layer does not record its track, so SR957's per-clip grade cannot be looked up).
4. Then the remaining 23 unfolded `exec-rmbp-stria*` branches and SR9138 onward, cut from `seat-merge-stria` until it is on trunk.

## Update 2026-12-01 00:15Z: full host suites on trunk af5b6df2b

Read-only audit after ~60 folds verified with filtered runs: `cargo test -p layout_core` 438/0, `cargo test -p aether --lib` 1128/0 (1 ignored by source), aether integration suites (28 targets) 210/1, css_core 17/0, font_core 64/0. The one red was a stale pin from SR767 (2026-11-17): `handlers/aether/tests/testroot.rs` checked the old bare font-index filename; fixed by the seat (the index is named after the font directory list). No red from the 2026-11-30 folds.

Page-visible defects found and fixed on trunk in this run (each with tests; the local seat's QEMU / metal captures should now show them working):
- SR1215: requestAnimationFrame callbacks registered after load, IntersectionObserver and ResizeObserver never ran in the live frame loop (`AetherEngine::tick`).
- SR1216: a load-time rAF loop stopped after 8 passes; stylesheet animations present at load, load-time `el.animate()` and the first transition after load never ran.
- SR1217: `<img>` never fired `load` / `error`. SR1218: `document.fonts` did not exist.
- SR1177 / SR1192 / SR1197 / SR1201 / SR1211: script page scroll was never applied; no `scroll` / `scrollend` / cancelable `wheel` events from user input.
- SR1198 / SR1204 / SR1208 / SR1214: two engines on one thread shared (and wiped) cascade caches and script realm state.

Kernel-side twins the local seat owes (user-aether is the no_std painter; none of the above touched it): the plaintext per-line direction bit (`InlineLayout::line_rtl`, SR1205), elliptical corner radii (`PaintStyle::radius_v`, SR1195 / SR1200), per-box text-decoration chains (SR1210 / SR1212) and the rtl field / textarea caret mapping (SR1202 / SR1206 / SR1209 / SR1213) are painted only by the host renderer.

## 2026-12-01 01:15Z — cloud seat update (trunk a65e9e406)

- Folded since the last entry: SR1220 (image road per thread, `complete`, retry, `decode()`), SR1006 + SR1020 (sheet
  row dedup script and gate), SR1221 (CSS animation no longer restarts itself after it ends), SR1222 (`currentSrc` /
  natural size follow the selected srcset / picture source).
- GATE CHANGE (SR1020): `blueprint-check.py` now FAILS a §5 row that carries the same `KEY BUILT by SRn` clause
  twice. Five refused groups are allow-listed in `KNOWN_REFUSED` (owed word BLUEPRINT-DEDUP-REST). When you merge
  trunk into a metal track and the gate goes red on a row, run
  `python3 unaos/scripts/blueprint-dedup.py docs/dev/blueprint/<sheet>.md "<row prefix>"` rather than editing by hand.
- handlers.md L90 shrank from 249k to 221k chars at SR1006; a branch cut before cb07212a4 will conflict on that row:
  take trunk's row and re-place only your own clause.
- Building now (cloud): SR1223 window load waits for images, SR1224 queued WAAPI cancel + event order (adds
  `TimedEvent.at` in layout_core anim.rs: no kernel constructor exists, but compile the kernel after it folds),
  SR1225 FontFace constructor, SR1226 dirname submit, SR1227 max-width math centring (one line in layout_core
  css.rs fold_into: kernel twin picks it up by itself), SR1228 broken lazy image refetch loop, SR1229 density-corrected
  image size.
- Still yours only: kernel `video/vplay.rs` parse errors blocking `seat-merge-stria` (a8656453a) from trunk.

## 2026-12-01 01:45Z — STANDING ORDERS FOR THE LOCAL SEAT (Peter: "give local some continuous heavy work")

Burn rule: run these as a LOOP, in parallel where they touch different files, with your own executors. Never idle:
when a job blocks, take the next one and come back. Metal only when Peter says; everything below is QEMU / host.
After every job: merge trunk (`claude/optimistic-ramanujan-r3qyu5` moves about every 10 minutes), push your track.

### L1 — unblock Stria (first, small)
`unaos/crates/kernel/src/video/vplay.rs` has 3 parse errors (from :1234 / :2090). Fix them, `./arroyo check`,
then merge `origin/seat-merge-stria` (a8656453a, host-green: timeline_core 667/0, stria lib 153/0, tests/nle 619/0)
into trunk through your normal fold. Behaviour changes to expect are listed in the entry above ("Stria host-green").

### L2 — the kernel regression watch (CONTINUOUS, heavy: this is the loop's heartbeat)
The cloud seat cannot compile the kernel. Every time trunk has moved:
1. `./arroyo check` (both arches). 2. `./arroyo test` and `./arroyo test-arm` (headless QEMU; read serial with awk).
3. `UNAOS_WC=1` + the kepler knobs video gate on x86; `./arroyo kernel8-test` for the Pi image.
Anything red: bisect over the fold commits since your last green (they are one commit per SR), fix on your track,
and write the SR id + one line into `docs/dev/QUEUE.md` so the cloud seat stops building on it.
Shared-crate changes folded today that the kernel links and nobody has compiled there yet:
- SR1221 `layout_core/src/anim.rs`: an ended non-filling CSS animation stays as an idle entry.
- SR1227 `layout_core/src/css.rs` `fold_into`: provisional 100% max-width for percentage-math max-width.
- SR1224 (folding now) `layout_core/src/anim.rs`: `TimedEvent` gains `pub at: f64` (any kernel-side constructor breaks).
- SR1216/SR1219 animation event timing; SR1172/SR1205 rtl; SR1181 REPORT_COLS 56.

### L3 — kernel-side twins of page-visible fixes (heavy, parallel executors, one per twin)
The host painter got these; the kernel's user-aether painter did not. Each: port, add a QEMU gate line, evidence
under `docs/dev/evidence/<round>/`.
- line_rtl (SR1205) · elliptical radius `radius_v` (SR1195, SR1200) · text-decoration chains (SR1210, SR1212) ·
  rtl field / textarea caret and affinity (SR1202, SR1206, SR1209, SR1213) · text-justify (SR1181) ·
  sticky nested scroller hit (SR1177) · scroll damage holders (SR1139, SR1162).

### L4 — the two standing host reds (medium)
- text_host `db::tests::resolution_and_fallback_vs_fontconfig` · audio_core `lossy_vs_chromium`.
Root-cause each (not re-pin): they have been red for weeks and hide real regressions in those crates.

### L5 — ledger-check to green (heavy, mechanical, parallelisable by SR range)
`bash unaos/scripts/ledger-check.sh` is rc=1 with ~1522 findings (owner cell `cloud session` on SR23 onward,
unregistered remote branches in `docs/dev/exec-branches.txt`). Fix the rows or fix the checker's rule with a
RULINGS citation, until rc=0; then add it to your pre-push gate.

### L6 — sheet debris by hand (small)
`KNOWN_REFUSED` in `unaos/scripts/blueprint-check.py` lists five clause groups the dedup refused
(handlers.md rows AETHERMAC-RUN SR1075, NLE5b SR775, H264ENC-RC SR799 + SR834, vug.md VUG-DOC SR663).
Merge each pair by hand, delete its entry from `KNOWN_REFUSED`, keep `--self-test` PASS (owed BLUEPRINT-DEDUP-REST).

### L7 — full host suite sweep on your faster machine (CONTINUOUS with L2)
`cargo test --workspace` (host) on each trunk merge; the cloud seat only runs filtered suites per fold plus an
occasional full aether lib. Report any red by SR id in QUEUE.md.

### L8 — Stria forward work once L1 lands (heavy, yours)
Continue the NLE track from its queue (`docs/dev/OS/*-queue.md`); the cloud seat stays on Aether.

Cloud seat state at this entry: trunk has SR1220-SR1222, SR1006, SR1020, SR1226, SR1227 folded; SR1223 (window load
waits for images), SR1224, SR1225 (FontFace constructor) are in the fold queue; SR1228-SR1233 are building.

## 2026-12-01 04:30Z — cloud seat update (trunk d50240e67); the standing orders above still stand

The container restarted at 02:27Z (processes lost, disk intact); nothing committed was lost.

Folded since 01:45Z: SR1223-SR1243 except those listed as queued below.
Queued at the fold now: SR1245, SR1244, SR1246. Building: SR1247, SR1248, SR1249.

KERNEL-RELEVANT changes in the shared `layout_core` crate since your last compile (L2 of the standing orders:
`./arroyo check` + QEMU gates on each; bisect by fold commit, one commit per SR):
- SR1224 `anim.rs`: `TimedEvent` gains `pub at: f64` (+ private `sched`).
- SR1227 `css.rs` `fold_into`: provisional 100% max-width for percentage-math max-width.
- SR1234 `tree.rs`: `source` non-rendered, `picture` inline; block-level img / canvas / iframe / video with auto width
  take their own width (the 100% placeholder counts as auto); one given side derives the other from the ratio.
- SR1239 `paint.rs` / `css.rs` / `tree.rs`: NEW pub field `PaintStyle::has_height`; img attribute hints overridden by
  author `height:auto` / `width:auto`; column-flex img cross stretch. Moved pin in `tests/center_layout.rs`
  (`#ia`: x 0 w 800 -> x 350 w 100).
- SR1245 (queued) `anim.rs`: NEW variant `AnimEvent::TransitionRun` (grep found no kernel-side match on AnimEvent).
- SR1248 (building) `tree.rs`: canvas / video / iframe stretch in flex containers.
Any page the kernel painter lays out with images, canvases or iframes will MOVE with SR1234 / SR1239: expect pixel
pins in kernel gates to shift for block-level replaced elements; that is the corrected layout, re-pin with evidence.

Host-only (no kernel surface), for your L3 twin list when the kernel painter grows a script engine: stylesheet road
(SR1238 script links, SR1240 script style elements, SR1241 live parser links, SR1243 style.sheet / insertRule,
SR1244 @import), image road (SR1220 / 1222 / 1228 / 1229 / 1242 / 1246), fonts (SR1225 / 1235 / 1249), per-engine
state (SR1231 / 1232 / 1233 / 1237), window load (SR1223 / 1236), animations (SR1221 / 1224 / 1230 / 1245).

## 2026-12-01 07:15Z update — shared-core changes the local seat must build and watch

Standing orders L1–L8 (01:45Z) stand. New since 04:30Z, in fold order on trunk
(`claude/optimistic-ramanujan-r3qyu5`); each touches code the ring-3 AETHER.ELF (user-aether) links,
so each needs `./arroyo check` on both arches and the user-aether build after it lands locally:

- SR1253 / SR1260 (folded): `css_core` tokenizer `Num` gains `src` (source text of exponent-shaped
  numbers) with a manual `PartialEq`; `font_core::shape_fallback_masked` added,
  `shape_fallback_with` now delegates to it.
- SR1257 (folded), SR1259, SR1258 (queued): `layout_core::PaintStyle` gains `cursor_urls` and
  `list_image`; `paint::image_set_options`, `css::image_set_url` are new pub fns; an
  `image-set(...)` background layer rides `BgLayer::Url` as a canonical string that only
  `image_set_options` may decode. A kernel-side painter that reads `BgLayer::Url` must not fetch it raw.
- SR1264 (building): CSS Grid through taffy. `layout_core/Cargo.toml` already enables taffy's `grid`
  feature. **Bench check wanted as soon as it folds:** build user-aether on x86_64 and aarch64 against
  its own lock (taffy 0.15.0; the host lock has 0.15.1) and confirm these types resolve:
  `GridTemplateRepetition { count, tracks, line_names }`, `GridTemplateAreas` / `GridTemplateArea`,
  `GridPlacement::{NamedLine, NamedSpan}`, `Style::item_is_replaced`. If 0.15.0 lacks one, note it in
  `docs/dev/QUEUE.md` against SR1264 with the compiler line.
- SR1266 (building): `layout_core::tree::fixed_viewport` / `record_fixed` change behaviour only for
  `position: fixed` under a transformed or filtered ancestor.
- SR1267 (building): `PaintStyle` gains `text_overflow` and `line_clamp`; `inline::{TextCut, text_cut,
  line_clamp_height}` are new; `blockwidth` shrinks a lone inline-block child of a stretch block container.
- SR1268 (designing): `css_core` colour parser gains `oklch()`, `oklab()`, `lab()`, `lch()`, `hwb()`,
  `color()`, `color-mix()`. It needs `powf` / `cbrt` in a `no_std + alloc` build: check what libm the
  kernel-side build of css_core has.

L9 (new, continuous): after every `git pull` of trunk, run the kernel-side build of user-aether on
both arches before anything else and bisect a break by fold commit (one fold = one commit, subject
`fold <name> (SRnnnn): ...`). Report the SR id and the compiler line in `docs/dev/QUEUE.md`.

L10 (new, heavy): the two audits are on trunk as tests: `cargo test -p aether --lib -- audit_css`
(117) and `-- audit_js` (90+). Each remaining `_known_defect` test documents the browser's answer and
the measured cause. On metal-free time, port the same probes to the kernel-side Aether where a twin
exists and list which defects reproduce there (a table in `docs/dev/OS/`), so cloud fixes can be
checked on the ring-3 build.

## 2026-12-01 10:40Z update — more shared-core changes, and two ports the cloud cannot do

Standing orders L1–L10 stand. Folded since 07:15Z: SR1258–SR1265, SR1270, SR1272, SR1273, SR1276
(the five audits are on trunk as `audit_css_` / `audit_js_` / `audit_forms_` / `audit_text_` /
`audit_api_` tests; a sixth and seventh, `audit_gfx_` and `audit_layout_`, are being written).
**Grid (SR1264) is on trunk as `ef61cb093`: the L9 user-aether build on both arches against its
taffy 0.15.0 lock is now due.**

Queued to fold, each touching code ring-3 links (build user-aether after each lands):

- SR1266: `layout_core::tree` fixed-under-transform containing block.
- SR1267: `PaintStyle::{text_overflow, line_clamp}`, `inline::{TextCut, text_cut, line_clamp_height}`,
  `blockwidth` lone inline-block shrink.
- SR1268: `css_core` colour parser gains `oklch` / `oklab` / `lab` / `lch` / `color()` / `color-mix()`
  with its own f64 math helpers (no libm); `PaintStyle::{accent_color, isolate}`.
- SR1269: `PaintStyle::contents`; `display: contents` no longer ledgered. **Ring-3's box builder does
  not splice a contents element's children** (owed AETHER-DISPLAY-CONTENTS-GENERATED): L11 below.
- SR1274: `PaintStyle::collapse_grid` (an `Rc<table::CollapseGrid>`), `table::{CollapseEdge,
  CollapseGrid, collapse_rank}`; collapsed cells get half borders in layout. A ring-3 painter that
  strokes each cell's own border will now draw half-width lines for collapsed tables: L12 below.
- SR1275: `scroll::scroll_size` skips an abspos box whose containing block is outside the scroller.
- SR1277: `PaintStyle::break_avoid`; gap reaches taffy only for flex / grid containers.
- SR1280: `is_inline` now includes `textarea`; select intrinsic width is its widest option.
- SR1281: `TextMode` gains `break_before`, `hyphens`, `tab_size`, `line_break`; `overflow_wrap` codes
  are now 0 normal / 1 break-word / 2 anywhere; `PaintStyle::{hyphens, tab_size, line_break}`.
- SR1282: `ParseCx.lh` (ring-3 uses `ParseCx::new`, so nothing to touch);
  `PaintStyle::{text_indent, list_inside, first_line_color}`.
- SR1287 (building): `replaced_media` gains `svg`, so ring-3 stops boxing an inline svg's children.

L11 (port, cloud cannot): `layout_core/src/lines.rs` is the line breaker ring-3 runs; the host runs
`handlers/aether/src/fonts/lines.rs`. SR1281 gave the ring-3 twin the span-wrap fix, `<wbr>` and the
min-content change, but NOT: no-break spaces staying unbroken, the visible hyphen at a broken soft
hyphen, `hyphens: none`, hanging trailing spaces under `pre-wrap`, `tab-size`, `line-break: anywhere`.
Port the six host tail fns (`no_break_space`, `shy_glyph`, `shy_join`, `unit_fit`, `hang_widths`,
`tab_fill`) and their one-line hooks into the twin, and run the `audit_text_` line-breaking probes on
ring-3. Owed word: AETHER-LINE-BREAK-KERNEL-TWIN.

L12 (port, cloud cannot): the ring-3 painter for collapsed tables (SR1274) and for
`display: contents` (SR1269), then inline SVG (SR1287: the host rasterizes through resvg; ring-3 has
no rasterizer, so it keeps the box and paints nothing: owed AETHER-SVG-INLINE-ELF).

L13 (reference): the cloud now checks browser expectations against a real headless Chromium, offline.
The harness is at `docs/dev/evidence/wave36-seat/audit-oracle/` once SR1285 folds (README has the
launch flags). Of 688 audit facts, 678 agreed; the table is `audit-oracle-SR1285.md` beside it.

## 2026-12-01 13:00Z update

- Queued to fold (shared core): SR1293 `AETHERFLEXORDERRTL` (branch `exec-rmbp-aetherflexorderrtl`). It uses
  `taffy::Style::direction`, the `FLEX_START` / `FLEX_END` alignment constants and `Layout::margin`, and adds
  `SpecifiedStyle::order`. The host builds taffy 0.15.1; `unaos/crates/user-aether/Cargo.lock` pins 0.15.0.
  L14: after it lands, build user-aether on both arches; if 0.15.0 lacks any of the three, move the ring-3 lock
  to 0.15.1 and say so in the ledger row.
- On trunk since the last note: SR1268 (colour functions), SR1287 (inline SVG paint: shared `tree.rs` change of
  6 lines), SR1288 (test waits). L12 (ring-3 painter for inline SVG) can start from SR1287's
  `render/mod.rs` tail block.
- Found by the input audit (SR1291, queued): `vessels/aether-shell` sends MouseDown and MouseUp together at
  release time, and the GTK face has no key-release handler. L15 (code-only, for the seat that owns the
  shells): route `BrowserButton` at press time and add key release / repeat to the face; the engine half is
  SR1295 / SR1296.
- Queued to fold (shared core): SR1292 `AETHERFLOATBFC` (branch `exec-rmbp-aetherfloatbfc`): block-level floats
  leave the flow in `layout_core` (`inline.rs`, `tree.rs`, `blockwidth.rs`, `collapse.rs`, `paint.rs` gains
  `PaintStyle::flow_root`). L16: the ring-3 painter (`unaos/crates/user-aether/src/paint.rs` ~:440) still paints
  in tree order; port the host's `floats_last` ordering (owed AETHER-LAYOUT-FLOAT-PAINT-ORDER-KERNEL).

## 2026-12-01 17:30Z CORRECTION (supersedes L10, L12, L16 above)

L10, L12 and L16 asked the local seat to PORT host painter features to the ring-3 painter. That is building one
capability twice, against BP-handlers-4, BP-shape-2 and R104. They are withdrawn. The job is one paint core under
`unaos/libs/web/` linked by both faces; it is in `docs/dev/QUEUE.md` (2026-12-01 row). Do not port anything by hand.
L9, L11, L13, L14, L15 stand (build user-aether on both arches against trunk; shared-core functions; the shell's press
and key-release routing, which is a face arm).
