# AETHER-REDS-44: aether's text tests on a face of the tree (LEDGER SR2097 to SR2101)

The tests of `docs/dev/evidence/benchowed/aether-reds.txt` measured text in Liberation and were red without it. No face of the tree
has its measures (Chromium 158, em or px):

| face | normal line at 16px | "hello world" | ten digits | bold "hello world" |
|---|---|---|---|---|
| Liberation Sans | 18 | 4.780 | 5.562 | 5.278 |
| Inter | 20 | 4.661 | 6.133 | 5.036 |
| Noto Sans | 22 | 5.240 | 5.720 | 5.586 |
| JetBrains Mono | 21 | 6.600 | 6.000 | 6.600 |

So the figures were measured again, in Noto Sans (`fonts/noto-sans`, SIL OFL): it has no axis but the weight. Inter has an optical size,
which Chromium sets by itself and Aether does not (owed AETHER-HOSTWGHT-OPSZ-AUTO).

- `handlers/aether/tests/tree_face/mod.rs` gives a page the face by `@font-face` and ends the test when the page's text did not get it.
- `pages.mjs` + `read.py`: the same pages in Chromium 158.0.8127.36. `chromium-liberation.txt` gives back the figures that the tests
  quoted before; `chromium-noto-sans.txt` holds the new ones; `aether-noto-sans.txt` is what Aether gives. `widths.mjs` made
  `handlers/aether/tests/data/tree_widths.tsv`.
- Nothing was fetched: the pages are `file:` pages; the browser runs with `--host-resolver-rules=MAP * ~NOTFOUND` and a route that
  refuses every scheme but `file:` and `data:`. It saw 104 requests, all `file:` (a page and the font for each of 52 pages).

## The figures

Tolerances are as they were, but where "was" is written. Aether gives boxes in whole pixels, Chromium in fractions.

| test | quantity | Liberation, Chromium | Noto Sans, Chromium | Noto Sans, Aether | tolerance |
|---|---|---|---|---|---|
| aethersee_text_is_measured_... | widths, plain and uppercase | 164.4, 234.3 | 194.2, 227.2 | 194, 227 | 0.5 (was: wider only) |
| audit_text_font_weight_bold_web_known_defect (new) | regular, bold | 79.1, 86.2 | 85.8, 91.2 | 86, 86 | pin: owed AETHER-HOSTWGHT-WEBFONT |
| audit_layout_abs_in_relative_inline_known_defect | a-s left, top; s left | 0,0,50 | 0,0,50 | -50,1,50 | pin, exact |
| audit_text_first_letter_size_known_defect | height | 55 | 65 | 22 | pin, 1 (was: under 20) |
| audit_text_line_height_normal | height | 18 | 22 | 22 | -1, +1.5 |
| audit_text_tab_size_zero | width | 8.91 | 9.84 | 10 | 1 |
| audit_text_tab_size_two | width | 17.80 | 18.17 | 18 | 1 |
| audit_text_unit_ch | width | 88.98 | 91.52 | 92 | 1 |
| audit_text_valign_text_top | v - r | -4 | -7 | -7 | 1.5 |
| audit_text_ws_nowrap_scroll_width | scrollWidth | 311 | 332 | 332 | exact |
| audit_text_inline_block_space_gap | left of the second box | 24.45 | 24.17 | 24 | 23.5 to 25 |
| audit_text_list_nested_counters | inner - outer | 13.34 | 13.44 | 14 | 11 to 16 |
| color_scheme_light_twins, _meta_author_root_wins, _normal_resets_under_dark | pixels of the dark face's colour on a light button; light; black | 0; 638; 79 | 9; 825; 70 | 9; 826; 70 | 2 over Chromium's: 11 (was 2 over 0) |
| cssom_minmax_used_shrink_parent_kept | parent, child | 73.3, 66.0 | 83.8, 75.5 | 76, 76 | the figure before SR1227, exact |
| flex_order_rtl_abs_in_inline_root | a, n, p | 16,0 0,18 h 18 | 17,0 0,22 h 22 | the same | exact, rounded |
| layout_remainders_abs_static_after_text_in_paragraph | a, p | 34,16 h 18 | 37,16 h 22 | the same | exact, rounded |
| line_break_facts_hyphen_across_boundary | top | 21 | 19 | 19 | over 15 |
| line_break_facts_link_wraps_whole | top, height | 21, 17 | 19, 22 | 19, 22 | over 15; one line: under 25 (was 20) |
| line_break_facts_carry_padded_code | width, rects | 40, 1 | 38.7, 1 | 39, 1 | 3 |
| line_clamp_ignored_on_a_flex_container, line_clamp_none_is_natural | height | 100 | 120 | 120 | exact |
| overline_paints_above, overline_underline_both | rows: over, through, under | -2 -1; 11 12; 19 20 | -2 -1; 13 14; 22 23 | the same | exact |
| small_fixes_three_decoration_rows, 16px | over; under; through | -1; 15; 9 | -1; 18; 11 | the same | exact |
| the same, 20px | | -2 -1; 19 20; 11 12 | -2 -1; 22 23; 13 14 | the same | exact |
| the same, 30px | | -3 to -1; 29 to 31; 17 to 19 | -3 to -1; 34 to 36; 20 to 22 | the same | exact |
| ..._thickness_rows | | -4 to -1; 20 to 23; 10 to 13 | -4 to -1; 23 to 26; 12 to 15 | the same | exact |
| ..._underline_offset_rows | | -2 -1; 23 24; 11 12 | -2 -1; 26 27; 13 14 | the same | exact |
| text_underline_offset_from_baseline | auto; 4px | 19 20; 22 23 | 22 23; 25 26 | the same | exact |
| underline_offset_inherit_paints_lower | auto; 3px | 19 20; 21 22 | 22 23; 24 25 | the same | exact |
| svg_inline_baseline_place | left, top | 17.8, 15 | 18.8, 16 | 19, 16 | 1 |
| svg_inline_display_block_override | top | 18 | 22 | 22 | 1 |
| svg_inline_is_inline_level_in_text | left, top | 40.9, 0 | 39.1, 1 | 39, 1 | 1 |
| table_cell_facts_baseline_known_defect | a, b | 0,0,21,36 100,18,7,14 | 0,0,20,43 100,21,7,17 | 0,0,20,43 100,4,7,17 | pin, exact |
| text_indent_first_offset_wrapped_link | width, height, left | 76, 37, 40 | 79, 42, 40 | 79, 42, 40 | 6, 4, -2 +3 |
| textarea_wrap_affinity_* (a paragraph with room at the end of its first row) | where the rows begin | - | 0 24 51 | 0 24 51 | exact in what the test asks |
| textarea_caret_at_a_hanging_space_known_defect (new) | the caret's column | - | 203 | none | pin SR2100 |
| svg_text_takes_no_web_font_known_defect (new) | width of MMM | 99.97 | 108.84 | 99.96 | pin SR2099 |
| submit_caption_paints, range_rects_caret_clone_*, range_rects_caret_word_one_rect | Aether against itself | - | - | - | as they were |
| a_scrolled_frame_... | the frame against the page | - | - | 0 pixels differ | exact |
| text_widths_in_the_trees_faces_vs_chromium_frozen (new) | 81 strings in 4 sizes, Noto Sans and JetBrains Mono | - | tree_widths.tsv | worst 0.018 px off | 0.5 |

## Who still judges the installed fonts

`audit_text_font_weight_bold_wider`, `aethersee_installed_faces_are_twelve`, `audit_text_font_family_serif_differs`,
`audit_text_font_family_system_ui`, `text_widths_vs_chromium_frozen` and five tests of SVG text (which takes no web font, SR2099) keep
Liberation's figures and are NOT RUN by name without it; text_host's own tests ask fc-match everywhere (SR2091, SR2092).

## Red and green, both ways

aether's lib, frame_scroll and text_oracle. The fonts are unseen by `FONTCONFIG_FILE` and `XDG_CACHE_HOME` of the test process alone: a
configuration whose one folder has links to every font of this machine but Liberation, or nothing at all.

| fonts | tests | passed | not_run | failed |
|---|---|---|---|---|
| no Liberation | before | 3465 | 3 | 41 |
| | after | 3496 | 13 | 7 |
| no font at all | before | 3007 | 24 | 478 |
| | after | 3043 | 33 | 440 |

Six of the seven were moved after that run (the last lines of the table above with "was" figures of their own: the space between two
inline blocks, nested counters, tab-size 2, the padded code, the two range tests); with them the 53 touched tests of the lib run by name:
no Liberation 44 passed, 9 not run; no font 42 and 11; this machine as it is 53. The seventh is `text_rasters_and_widths_vs_chromium_live`,
which finds a real fault there (SR2101). The 440 are other tests, which draw text in whatever face is installed: a machine with no font
at all is not one they are made for.

The face must have come: with the address in `tree_face` broken, all 42 tests of the lib that ask for it and `a_scrolled_frame_...` fail
in the helper ("the page's text is not drawn with the tree's face", left: Liberation Serif), and the 11 that do not ask for it pass.

## Faults that Liberation hid

- SR2096: a plain frame measures its own boxes as nothing. Clicked at (60, 50): Chromium `p 33 23 | 20 20 234 94 | 234` for the page and
  both frames; Aether so for the page and the sandboxed frame, `p 40 30 | 0 0 0 0 | 0` for the plain one.
- SR2098: SVG text is not drawn where nothing is taken for Arial or Times. "MMM" at 40px: a box of 0 by 0 with every font of this machine
  but Liberation.
- SR2099: SVG text takes no web font (99.96 for Chromium's 108.84).
- SR2100: the caret behind a space that hangs over a textarea's edge is drawn past the edge. Chromium keeps it at 203.
- SR2101: the generics that are one name in Aether's Linux table. Without Liberation (every other font here): serif, cursive and fantasy
  are Inter, as sans-serif is (asked of the resolver itself). "Serif generic: Times-like metrics" at 12px: Aether 184.6, Chromium 199.1.
