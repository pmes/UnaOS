# AETHERFACES (LEDGER SR10252) — evidence

Branch `exec-aetherfaces`, cut `99a98dab6` (exec-keeper-trunk). Commits: `830d41823` (the two tables, the builder, the
apps, the witnesses), `2499b1874` (the one face reader). Design and its two measures: [design.md](design.md)
(first MEASURE: FAIL on the script-face licence path; second: PASS).

## 1. What an image carries, and from where

| face | role | source on this build host | source with the host's font dirs unreachable |
|---|---|---|---|
| InterVariable.ttf | Sans | repo `fonts/inter/`, pin MATCH | the same file, same sha256 |
| JetBrainsMono-Variable.ttf | Mono | repo `fonts/jetbrains-mono/`, pin MATCH | the same |
| NotoSans-Variable.ttf | Fallback | repo `fonts/noto-sans/`, pin MATCH | the same |
| NotoSansArabic / Hebrew / Devanagari / Thai | Script (optional, R85 item 12) | `/usr/share/fonts/truetype/noto`, licence `/usr/share/doc/fonts-noto-core/copyright` | absent, named on the banner |
| NotoSansCJK-Regular.ttc | Script (optional) | absent on this host | absent |
| DejaVu (6 files) | — | no longer staged (not vendored, no licence in `fonts/`) | — |

Builder output: [tip3-builder-fonts.txt](tip3-builder-fonts.txt) (a `./arroyo test` build) and
[unreachable-builder-fonts.txt](unreachable-builder-fonts.txt) (package-only, `UNAOS_SCRIPT_FONT_HOST_DIRS=<empty dir>`,
`UNAOS_FONT_DIRS` unset): the three UI rows are byte-identical (same digest over `file bytes sha256`). Manifests:
[tip3-data-MANIFEST.txt](tip3-data-MANIFEST.txt), [unreachable-data-MANIFEST.txt](unreachable-data-MANIFEST.txt).
At the cut the same build staged 13 faces, 10 of them from `/usr/share/fonts` ([base-builder-fonts.txt](base-builder-fonts.txt)).
A missing, unlicensed or off-pin vendored face refuses the build (builder test `missing_vendored_face_refuses_the_build`).

What an image loses without DejaVu: [coverage.txt](coverage.txt) — 2566 DejaVu Sans code points no vendored or
Noto script face covers (Braille, Canadian syllabics, Georgian, Armenian, symbols, dingbats, math, arrows); no
non-ASCII character in a string literal of the kernel or the user-* crates falls outside the vendored set except the
`tests glyphs` script lines, which the optional Noto faces cover.

## 2. What serif, sans and mono draw with (the wire)

`:: AETHER: families -> PASS str=Hamburgefonstiv px=16 serif=serif:sans:inter:128.96 sans-serif=sans:sans:inter:128.96
monospace=mono:mono:jetbrains-mono:144.00 serif_face=owed ::` and `families-named … times=serif:sans:inter:128.96
arial=sans:sans:inter:128.96 courier=mono:mono:jetbrains-mono:144.00` (tip3, tip4). Two faces, not three: no serif face
is vendored, so the Serif role draws `Engine::draw_role`'s stand-in, Inter (AETHERFACES-SERIF owed).

## 3. Pinned numbers, base (`99a98dab6`) vs tip (`2499b1874`), x86 aether lane

| witness | base | tip | right by the rule? |
|---|---|---|---|
| start | `font=dejavu-sans font_kib=2095 faces=4` | `font=inter font_kib=2376 faces=7 face_names=inter+jetbrains-mono+noto-sans+noto-arabic+noto-hebrew+noto-devanagari+noto-thai` | yes: the table's rows on the volume |
| justify (200px fixture) | `lines=2 right=200.05 box=200.00 gaps=5 gap=2.88` | at 200px (tip1): `gaps=6 gap=0.07 right=200.45` — seven words fit, a 0.07 px share an unjustified line also passes | the rule holds but the fixture lost its teeth; moved to 190px |
| justify (190px fixture) | — | `lines=2 right=190.39 box=190.00 gaps=5 gap=2.86 spread=0.73` | yes: line 1 ends 0.39 px from the box edge, share 2.86 (host-side measure: natural 175.71 px) |
| justify-paint | `runs=6/6 ink_r=200 box_r=200 find=28..92 plain=0..49 plain_ink=50` | `runs=6/6 ink_r=189 box_r=190 find=25..88 plain=0..47 plain_ink=47` | yes: ink ends within [box_r-3, box_r+1] |
| page welcome.html | `painted=13112 lines=57 doc_h=949 ms=332 start_ms=505 heap_kib=4445` | `painted=13194 lines=56 doc_h=942 ms=638 start_ms=933 heap_kib=4565` (tip3) | lines / doc_h follow Inter's narrower advances; layout time about doubled under TCG |
| fixed / radius / wheel w1 | unchanged | unchanged | no text in the measured boxes |
| pdf | `pages=2 page=1/2 dpi=88 painted=9332` | tip1 `painted=9310`; tip2-4 the step never ran | see §4 |
| `[kfont] load` | `faces=11/14 font_kib=4530`, chain `inter>noto-sans>dejavu-sans>font8x8` | `faces=7/8 font_kib=2376`, chain `inter>noto-sans>font8x8` | yes |
| MIDDEN start (app lane) | `font=dejavu-mono font_kib=335` | `font=jetbrains-mono font_kib=296` | yes |

Captures: [base-aether-wire.txt](base-aether-wire.txt), [tip1-aether-wire.txt](tip1-aether-wire.txt) (830d41823 before
the 190px fixture and the reader), [tip2-aether-wire.txt](tip2-aether-wire.txt) (830d41823),
[tip3-aether-wire.txt](tip3-aether-wire.txt) and [tip4-aether-wire.txt](tip4-aether-wire.txt) (2499b1874),
[base-apps-wire.txt](base-apps-wire.txt), [tip-apps-wire.txt](tip-apps-wire.txt). Each carries its KELF line and the
mbench verdict over `scripts/specs/x86-aether.spec` as of 2499b1874.

## 4. What is red, and whose

- Every capture, base included: mbench's default `-> FAIL` / `FAIL ::` forbids (BATTERY, BRIGHTKEYS, BEZEL, PUMPWEDGE,
  VERDICTS, HELPVERB, … and `AETHER: clip -> FAIL reason=refused`, `AETHER: net … reason=dns`): the lane is red at the cut.
- Base only: the second AETHER.ELF start read DejaVu SHORT and drew the bitmap grid (`font=font8x8 font_why=parse`),
  so its `justify-paint -> FAIL`. tip2 showed the same short read on the first start (`face_names` without
  jetbrains-mono, families FAIL — the witness caught it); `2499b1874` reads a face whole (`font_core::ui::read_whole`)
  and refuses a short one (`sfnt_whole`); tip3 and tip4 load seven faces on both starts.
- Tip (tip2, tip3, tip4): the drive's PDF step (and on tip4 the second panel wheel) never lands. The drive's tab-close
  step reaches the wire at line 1827 on the base, 2094-2167 on the tip, next to the boot's window-storm fixtures
  (`:: WINTITLE-SECONDTENANT` at 2126-2143); on tip1 the PDF step ran after the storm (line 2635) and passed. The drive
  is slower because every AETHER.ELF layout is about twice as slow with the variable faces under TCG. Owed:
  AETHERLANE-ISOLATION (the drive's keys pushed during the window-storm fixtures are lost) and AETHERFACES-VARSPEED.

## 5. Tests and mutations

`cargo test -p font_core --test aetherfaces` (8), `cargo test -p layout_core --test aetherfaces`, `cargo test -p
layout_core -p svg_core` (all green), builder `cargo test --release kernelfont_tests` (4), host `cargo test -p aether
--lib font_family` (11 pass; `audit_text_font_family_serif_differs` and `audit_text_font_family_system_ui` fail, both in
the cut's own failing list, docs/dev/evidence/keeper/NOTES.md). Mutations, each red then reverted: [mutations.txt](mutations.txt).

## 6. Agreement with the host lib tests' font set (SR1303, origin/exec-rmbp-aetherfonthermetic e608224b2)

That branch's `TEST_GENERICS` (handlers/aether/src/fonts/mod.rs, about :847, `#[cfg(test)]`) maps serif, sans-serif,
cursive, fantasy, system-ui (and `sans`) to Inter Variable, monospace to JetBrains Mono, sans-serif then Noto Sans; its
`stacks_resolve_like_chromium` adds the standard font and an unknown family as Inter Variable. The one table here says
the same for the vendored set: `font_core` test `agrees_with_the_host_test_generics` resolves each keyword through
`Generic::role`, `Engine::draw_role` and the role's row, reads the face's name-table family, and asserts those
names (a mutation saying serif is Noto Sans goes red). `TEST_GENERICS` is not on this branch's base and is not moved.

When the branches meet: keep `TEST_GENERICS` a literal (the oracle's `runtime.js` `readGenerics()` parses its text),
and add beside it a `#[cfg(test)]` test that, for each row, takes `font_core::ui::Generic::parse(key)` (the `sans` row:
`Role::Sans`), draws the role through `Engine::draw_role` over the vendored faces, and asserts the row's FIRST family
equals `font_core::name::family` of that role's `font_core::ui::primary_row` face — so the const can never fork the
table. If the const is ever generated instead of written, its text changes and `readGenerics()` must change with it in
the same commit.
