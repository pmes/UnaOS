# Aether host tests on the vendored font set (AETHERFONTHERMETIC, LEDGER SR1303)

Cut 99a98dab6. The aether lib-test build resolves every font through text_host's `set_font_set` with the tree's `fonts/`
(Inter Variable, Noto Sans, JetBrains Mono) and the UnaOS browser's role map (`TEST_GENERICS`, handlers/aether/src/fonts/mod.rs).
Chromium (Chrome for Testing 158.0.8127.36) was set the same way (`audit-oracle/README.md`, "Fonts: the hermetic set").
"Chromium" below is that browser on that font set: the oracle (`run.js`) for audit_text / audit_css / audit_js / audit_forms
(537 tests: text 164 agree / 22 not, css 112 / 5, js 89 / 1, forms 143 / 1, the disagreements being `_known_defect` pins,
the transpiler's two ERR rows and three standing ones below), a hand page (scratch `oracle/hand*.js`, the same pages the
engine helpers build) for every other value. Zero non-loopback requests in every row.

## The role map (measured at the cut)

- layout_core's default `Host::intern_family_list` (`unaos/libs/web/layout_core/src/lib.rs:193-204`) classes the first family
  by substring: monospace / "mono" / courier / consolas -> MONO, serif / times / georgia -> SERIF, anything else -> SANS.
- user-aether's `Txt::fstyle` (`unaos/crates/user-aether/src/txt.rs:132-134`) draws MONO with the mono role and every other id
  (SERIF, the standard font, system-ui, cursive, fantasy, an unknown family) with the sans role.
- user-aether's FACES (`unaos/crates/user-aether/src/txt.rs:27-32`) are DejaVu Sans / Sans Mono, staged by
  `unaos/builder/src/main.rs:109-127` from the build host's /usr/share/fonts, not the vendored set: an OS-image defect,
  owed AETHER-RING3-VENDORED-FACES (the bench's). The vendored face of each role is font_core::ui's: Sans = Inter, Mono =
  JetBrains Mono, Fallback = Noto Sans (R124).
- So the test map is: serif, sans-serif, system-ui, cursive, fantasy, sans and the standard font -> Inter Variable;
  monospace -> JetBrains Mono; fallback order Inter Variable, Noto Sans. Owed AETHER-GENERIC-FAMILIES-ONE-TABLE.

## Moved expectations (38 tests), by cause

Per family: audit_text 11, audit_gfx 1, audit_layout 1, svg_inline 3, svg_dom 1, small_fixes 3, line_break 3, line_clamp 2,
range_rects 2, textarea_wrap 2, overline 2, singles 7 (aethersee, cssom_minmax, flex_order, layout_remainders, table_cell,
text_underline, underline_offset).

### Generic map (3): serif and system-ui are the sans face on UnaOS

| test | old | new (engine) | Chromium |
|---|---|---|---|
| audit_text_font_family_serif_differs, renamed audit_text_font_family_serif | serif != sans by > 1 | serif = sans within 0.5, width > 20 (85 / 85) | 85.41 / 85.41 |
| audit_text_font_family_system_ui | system-ui != sans by > 0.5 | system-ui = sans within 0.5, width > 20 (85 / 85) | 85.41 / 85.41 |
| aethersee_text_is_measured_with_the_face_it_is_painted_with | 12 face ids over SANS / SERIF / MONO x 4 styles | 8 (SANS = SERIF) | n/a (engine identity) |

### Face metrics (35): Inter / JetBrains Mono in place of Liberation / DejaVu

| test | old | new (engine) | Chromium |
|---|---|---|---|
| audit_text_ws_nowrap_scroll_width | 311 | 335 | 335 |
| audit_text_tab_size_two | 17.8 +- 1 | 18.8 +- 1 (19) | 18.80 |
| audit_text_tab_size_zero | 8.9 +- 1 | 9.8 +- 1 (10) | 9.80 |
| audit_text_line_height_normal | 17..19.5 | 19.5..20.5 (20) | 20 |
| audit_text_inline_block_space_gap | 23.5..25 | 24..25.5 (25) | 24.5 |
| audit_text_list_nested_counters | 11..16 | 9..11 (10) | 9.73 |
| audit_text_unit_ch | 88..90 | 100..102 (101) | 100.94 |
| audit_text_first_letter_size_known_defect | today < 20 | today <= 20 (20) | 59 (still a defect) |
| audit_text_cjk_breaks_between_ideographs (1) | height >= 60 | height >= 40 (40) | 40 |
| audit_gfx_svgimg_text_ink | 829 +- 25% | 1099 +- 25% (1076) | 1099 |
| audit_layout_abs_in_relative_inline_known_defect | today -50,-1,50 | today -50,0,50 | 0,0,50 (still a defect) |
| cssom_minmax_used_shrink_parent_kept (2) | 66 x 4 | 75 x 4 | 82.98 / 74.67 / 82.98 / 74.67 |
| flex_order_rtl_abs_in_inline_root | 16,0,10,10 0,18,400,10 0,0,400,18 | 17,0,10,10 0,20,400,10 0,0,400,20 | same |
| layout_remainders_abs_static_after_text_in_paragraph | 34,16,10,10 0,16,400,18 | 36,16,10,10 0,16,400,20 | same |
| line_break_facts_carry_padded_code | width 40 +- 3 | 44.5 +- 3 (45) | 44.56 |
| line_break_facts_hyphen_and_cjk_across_boundary (1) | CJK span top > 15 | CJK span height > 35 (0,0,32,40) | 0,0,31.5,40 |
| line_break_facts_link_wraps_whole | height < 20 | height <= 20 (20) | 20 |
| line_clamp_ignored_on_a_flex_container | 100, 100 | 140, 140 | 140, 140 |
| line_clamp_none_is_natural | 100 | 140 | 140 |
| overline_paints_above | strike [11,12] under [19,20] | [12,13] [20,21] | same |
| overline_underline_both | [-2,-1,19,20] | [-2,-1,20,21] | same |
| small_fixes_three_decoration_rows | 16: [15] [9]; 20: [19,20] [11,12]; 30: [29..31] [17..19] (under, strike) | 16: [17] [10]; 20: [20,21] [12,13]; 30: [31..33] [18..20] | same |
| small_fixes_three_decoration_thickness_rows | under [20..23] strike [10..13] | [21..24] [11..14] | same |
| small_fixes_three_decoration_underline_offset_rows | under [23,24] strike [11,12] | [24,25] [12,13] | same |
| text_underline_offset_from_baseline | [19,20] / [22,23] | [20,21] / [23,24] | same |
| underline_offset_inherit_paints_lower | [19,20]; io / iu [21,22] | [20,21]; [22,23] | same |
| svg_inline_baseline_place | 17.8, 15 | 18.8, 16 (19, 16) | 18.8, 16 |
| svg_inline_display_block_override | top 18 | top 20 | 20 |
| svg_inline_is_inline_level_in_text | x 40.9 | x 41.5 (42) | 41.5 |
| svg_dom_geometry_get_bbox_text, renamed svg_dom_geometry_get_bbox_text_known_defect (3) | width 99.97 +- 2 | today 102.89 +- 2 | 108.41 |
| table_cell_facts_baseline_known_defect | today 0,0,21,36 100,3,7,14 | today 0,0,22,39 100,4,7,15 | 0,0,22,39 100,19,7,15 (still a defect) |
| range_rects_caret_word_one_rect (4) | range = span within 0.5 | within 1.0 (range 31.45,39.19, span 31,40) | 31.453125,39.1875 both |
| range_rects_caret_clone_padding_both_fragments (5) | both fragments +10 | fragment 1 +10, clone 3 fragments vs slice 2 | clone 59.19 / 56.56 / 59.19, slice 49.19 / 90.25 |
| textarea_wrap_affinity_click_row_start (6) | click at x 199 on row 1 -> 28 | -> 27 | 27 |
| textarea_wrap_affinity_end_row1 (6) | End's caret paints on row 1 | no caret paints (outside the box) | none painted; a mid-row caret is seen by the same probe (col 32) |

(1) No vendored face has CJK: these now measure .notdef boxes. The break between ideographs is still what they assert
(two lines), but no CJK glyph is shaped; named, not hidden.
(2) An engine pin, not Chromium's value: Chromium's parent is the max-content width and the child 90 % of it.
(3) A new disagreement the vendored face shows: usvg's text on Inter Variable is narrower than Chromium's; owed
AETHER-SVG-TEXT-VARIABLE-ADVANCE.
(4) Engine inline element rects are whole pixels, ranges are not (Chromium: both fractional); owed AETHER-INLINE-CLIENT-RECT-SNAP.
(5) The clone's extra edges wrap `dddd` to a third line on these faces, so fragment 2 is not comparable.
(6) Row 1 is 197.25 px and its hanging space ends at 201.75, past the 200 px box.

### Fixture retarget (29 tests): no test reads /usr/share/fonts

Before SR1303 28 tests returned early (and passed) on a machine without `/usr/share/fonts/opentype/tlwg/Loma.otf`: the three
direct readers (fontfaceset_ready_data_font, fontface_css_inserted_net_prefetched_zero, fontface_css_inserted_net_burst_capped)
and the 24 callers of `fontface_ctor_b64` / `fontface_net_server` / `lazy_load_server` that `else { return }`, plus
stylesheet_import_font_face (`if fontface_ctor_b64().is_none() { return }`); `stylesheet_import_body` served an empty font
through `unwrap_or_default` instead; fonts::webfont::tests::font_face_rules_kat read Loma /
Loma-Bold and `local("DejaVu Sans Bold")` and returned early too. All six reads now take `fonts/noto-sans/NotoSans-Variable.ttf`
with `expect` (a missing file fails, never passes); Noto Sans because the tests' fallback is `monospace` (JetBrains Mono), so a
swap still re-measures. font_face_rules_kat takes Noto Sans / JetBrains Mono as its two rules and `local("Noto Sans Regular")`;
its bold check reads the 700 rule's face by its family (a variable face reports its default instance's weight). No test needed
Thai coverage.

## Standing Chromium disagreements, not font-caused (unchanged)

audit_text_list_inside_moves_text (engine ~50, Chromium 62), audit_css_accent_color (Chromium paints no red box),
audit_forms_checkbox_space_toggles (Chromium true): each fails the same with `ORACLE_SYSTEM_FONTS=1`, so it predates SR1303.
audit_js_shadow_style_encapsulation_host and audit_css_text_overflow_ellipsis are transpiler ERR rows.
