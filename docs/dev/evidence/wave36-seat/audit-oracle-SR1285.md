# AETHERAUDITORACLECHECK (LEDGER SR1285): the five Aether audits measured in a real Chromium

Every audit test (`audit_text_` SR1273, `audit_css_` SR1255, `audit_forms_` SR1272, `audit_js_` SR1256, `audit_api_` SR1276)
re-run in headless **Chromium 158.0.8127.36** (Playwright, preinstalled) by the oracle in `audit-oracle/` (README there):
each Rust test body is transpiled to JS over hand ports of the same helpers (`sel_engine` / `audit_css_engine` 400x200,
`live_loop_engine` / `audit_js_page` / `audit_api_net` 400x300, device pixel ratio 1, system fonts Liberation Sans / Serif,
DejaVu Sans Mono, Inter), so Chromium loads the same page and evaluates the same probe. Page script runs through CDP
`Runtime.evaluate` with `userGesture: false` (no transient activation the engine's evaluation lacks); only real
mouse / keyboard input activates. `audit_api_` was measured on trunk f7806587a's tests (folded after this arc's cut); the five `audit_js_` defects SR1263 (a941abe53) flipped to pins were re-measured on the merged tree.

**No network.** Chromium ran with `--host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost"`
(+ `--disable-background-networking --disable-component-update --no-pings`); text / css / forms / js also routed every
request through a gate (only about: data: file: blob: and 127.0.0.1 continue); `audit_api_` ran without request
interception (Playwright auto-answers CORS preflights for routed requests) behind the resolver alone. Every request URL
was logged per test: 0 non-loopback requests in text / css / forms / js; in api, 4 attempts, all from the two
`location.assign` / `location.replace` tests that name `https://example.com/...` themselves, each failed closed at the
resolver (NOTFOUND, no lookup, no connection).

**Counts** (verdict per test; a `_known_defect` agrees when its engine-value assert fails in Chromium and its stated browser
value is Chromium's):

| audit | tests | AGREE | AUDIT-WRONG | NOT-COMPARABLE |
|---|---|---|---|---|
| audit_text_ | 186 | 180 | 4 | 2 |
| audit_css_ | 117 | 116 | 0 | 1 |
| audit_forms_ | 144 | 143 | 1 | 0 |
| audit_js_ | 90 | 90 | 0 | 0 |
| audit_api_ | 151 | 149 | 0 | 2 |
| all | 688 | 678 | 5 | 5 |

Every AUDIT-WRONG was re-measured by hand (a hand-written page in raw Playwright) before any edit. Harness false alarms
(a disagreement that was a transpiler / helper-port fault, fixed in the oracle, not in a test): 46 (text 24, css 2,
forms 1, js 3, api 16), plus one discarded first run whose three parallel workers shared one page file.

Corrected here: `audit_text_decoration_overline_band` (a passing pin; Chromium paints the overline above the box) is now
`audit_text_decoration_overline_band_known_defect` (owed AETHER-TEXT-OVERLINE-POSITION); the doc of
`audit_text_first_letter_drop_cap_known_defect` says its probe reads the cap itself in Chromium too. Recorded only (facts in
arcs in flight): `audit_text_tab_size_two_known_defect` (SR1281: 17.797, not 26.7), `audit_text_range_bounding_rect_known_defect`
(SR1284: height 37, not about 38.4), `audit_forms_color_normalization_known_defect` (SR1279: Chromium 158 keeps `red` as
`#ff0000`, equal to the engine: not a defect).

## audit_text_ (186 tests)

| test | audit said | Chromium 158 | engine | verdict |
|---|---|---|---|---|
| audit_text_ws_normal_collapses_spaces | equal widths  | 22.25 vs 22.25 | as the audit (pin passes) | AGREE |
| audit_text_ws_normal_newline_is_space | 20 | 20 | as the audit (pin passes) | AGREE |
| audit_text_ws_normal_wraps | three or more lines  | 80 | as the audit (pin passes) | AGREE |
| audit_text_ws_nowrap_one_line | 20 | 20 | as the audit (pin passes) | AGREE |
| audit_text_ws_nowrap_scroll_width_known_defect | about 300 | 311 | 100 | AGREE: stated about 300 |
| audit_text_ws_pre_keeps_spaces | 17.8 wider  | 17.78125 | as the audit (pin passes) | AGREE |
| audit_text_ws_pre_newline_breaks | 40 | 40 | as the audit (pin passes) | AGREE |
| audit_text_ws_pre_wrap_wraps | several lines  | 80 | as the audit (pin passes) | AGREE |
| audit_text_ws_pre_wrap_keeps_spaces | 17.8 wider  | 17.78125 | as the audit (pin passes) | AGREE |
| audit_text_ws_pre_line_keeps_newline | 40 | 40 | as the audit (pin passes) | AGREE |
| audit_text_ws_pre_line_collapses_spaces | equal  | 22.25 vs 22.25 | as the audit (pin passes) | AGREE |
| audit_text_ws_break_spaces_wraps_spaces | the spaces wrap  | 60 | as the audit (pin passes) | AGREE |
| audit_text_ws_pre_wrap_trailing_spaces_hang_known_defect | one line (preserved trailing spaces hang, css-text-3 §4.1.3) | 20 | 60 | AGREE |
| audit_text_tab_default_eight_spaces | equal, 44.5  | 44.46875 vs 44.46875 | as the audit (pin passes) | AGREE |
| audit_text_tab_size_two_known_defect | 26.7 wide | 17.797 | per the assert (8 spaces + b) | AUDIT-WRONG: audit said 26.7; in-flight SR1281 (tab-size), not edited here |
| audit_text_tab_size_zero_known_defect | 8.9 wide | 8.90625; browser: 8.9 | per the assert (8 spaces + b) | AGREE |
| audit_text_overflow_wrap_default_overflows | 20 | 20 | as the audit (pin passes) | AGREE |
| audit_text_overflow_wrap_break_word | four lines  | 80 | as the audit (pin passes) | AGREE |
| audit_text_overflow_wrap_anywhere | four lines  | 80 | as the audit (pin passes) | AGREE |
| audit_text_overflow_wrap_anywhere_min_content_known_defect | one glyph wide (anywhere's opportunities count toward min-content) | 8.90625; browser: under 12 | per the assert (the whole word) | AGREE |
| audit_text_overflow_wrap_break_word_min_content_keeps_word | the whole word, 89  | 88.984375 | as the audit (pin passes) | AGREE |
| audit_text_word_break_normal_moves_word_known_defect | the long word moves to line 2 (top about 20) | 21; browser: about 20 | per the assert (on line 1) | AGREE |
| audit_text_word_break_break_all_fills_line | starts on line 1  | 1 | as the audit (pin passes) | AGREE |
| audit_text_word_break_keep_all_cjk | 20 | 20 | as the audit (pin passes) | AGREE |
| audit_text_word_break_break_word_legacy | four lines  | 80 | as the audit (pin passes) | AGREE |
| audit_text_long_url_overflows | wider than the box  | 494.46875 | as the audit (pin passes) | AGREE |
| audit_text_long_url_breaks_anywhere | fits, several lines  | 99.609375 x 117 | as the audit (pin passes) | AGREE |
| audit_text_wbr_breaks_known_defect | two lines | 40 | 20 | AGREE |
| audit_text_shy_invisible_unbroken | equal  | 53.390625 vs 53.390625 | as the audit (pin passes) | AGREE |
| audit_text_shy_break_shows_hyphen_known_defect | a hyphen glyph ends line 1 (ink to x 55+) | {"Some":[1,57]} | per the assert (no hyphen) | AGREE |
| audit_text_hyphens_none_no_break_known_defect | one line (soft hyphens are no opportunity) | 20 | 40 | AGREE |
| audit_text_hyphens_auto_known_defect | "a inter-" on line 1 (Chrome with its hyphenation dictionary; unsure whether every Linux build ships it) | no hyphenation (ink 1..8) | per the assert (no hyphenation) | NOT-COMPARABLE: Chromium hyphenation dictionaries are a downloaded component; the no-network run has none |
| audit_text_nbsp_no_break_known_defect | one line (U+00A0 is no break opportunity) | 20 | 40 | AGREE |
| audit_text_space_breaks | 40 | 40 | as the audit (pin passes) | AGREE |
| audit_text_cjk_breaks_between_ideographs | wraps  | 60 | as the audit (pin passes) | AGREE |
| audit_text_no_break_before_period | the word and its period on line 2  | {"Some":[1,16]} | as the audit (pin passes) | AGREE |
| audit_text_line_break_anywhere_known_defect | four lines | 80 | 20 | AGREE |
| audit_text_align_left | at the left  | {"Some":[1,24]} | as the audit (pin passes) | AGREE |
| audit_text_align_right | at the right  | {"Some":[375,398]} | as the audit (pin passes) | AGREE |
| audit_text_align_center | centred  | {"Some":[188,211]} | as the audit (pin passes) | AGREE |
| audit_text_justify_fills_line | line 1 justified  | {"Some":[1,199]} | as the audit (pin passes) | AGREE |
| audit_text_justify_last_line_start | not justified  | {"Some":[1,115]} | as the audit (pin passes) | AGREE |
| audit_text_align_last_justify | justified  | {"Some":[1,199]} | as the audit (pin passes) | AGREE |
| audit_text_align_last_center | centred  | {"Some":[92,108]} | as the audit (pin passes) | AGREE |
| audit_text_align_start_rtl | at the right  | {"Some":[375,398]} | as the audit (pin passes) | AGREE |
| audit_text_align_end_ltr | at the right  | {"Some":[375,398]} | as the audit (pin passes) | AGREE |
| audit_text_align_end_rtl | at the left  | {"Some":[1,24]} | as the audit (pin passes) | AGREE |
| audit_text_indent_first_line_known_defect | line 1 ink from x 40 | {"Some":[41,195]} | per the assert (not indented) | AGREE |
| audit_text_indent_not_second_line | line 2 not indented  | {"Some":[1,155]} | as the audit (pin passes) | AGREE |
| audit_text_indent_hanging_known_defect | line 1 at x < 3, line 2 at 40 | {"Some":[1,235]} | per the assert (line 1 at the padding edge) | AGREE |
| audit_text_indent_percent_known_defect | ink from 40 | {"Some":[41,64]} | per the assert (not indented) | AGREE |
| audit_text_letter_spacing_adds | +20  | 20 | as the audit (pin passes) | AGREE |
| audit_text_letter_spacing_negative | -4  | -4 | as the audit (pin passes) | AGREE |
| audit_text_word_spacing_adds | +20  | 20 | as the audit (pin passes) | AGREE |
| audit_text_transform_dom_unchanged | abc | abc | as the audit (pin passes) | AGREE |
| audit_text_transform_uppercase_widens | wider  | 25.796875 vs 32.90625 | as the audit (pin passes) | AGREE |
| audit_text_transform_capitalize | equal  | 82.40625 vs 82.40625 | as the audit (pin passes) | AGREE |
| audit_text_transform_lowercase | equal  | 25.796875 vs 25.796875 | as the audit (pin passes) | AGREE |
| audit_text_transform_computed | uppercase | uppercase | as the audit (pin passes) | AGREE |
| audit_text_transform_inner_text_known_defect | "ABC" (the rendered text) | ABC | abc | AGREE |
| audit_text_small_caps_paints | small capitals  | 25.796875 / 22.625 / 32.90625 | as the audit (pin passes) | AGREE |
| audit_text_decoration_underline_band | under the text  | [19,20], h 22 | as the audit (pin passes) | AGREE |
| audit_text_decoration_line_through_band | through the middle  | [11,12], h 22 | as the audit (pin passes) | AGREE |
| audit_text_decoration_overline_band_known_defect | `overline` | rows -2..-1 from the box top (above the box; none on the surface at top 0) | per the assert (inside the box's top 0.3) | AUDIT-WRONG: flipped from the pin audit_text_decoration_overline_band, owed AETHER-TEXT-OVERLINE-POSITION |
| audit_text_decoration_color_longhand | a blue underline | holds | as the audit (pin passes) | AGREE |
| audit_text_decoration_thickness | thicker  | 2 vs 4 rows | as the audit (pin passes) | AGREE |
| audit_text_decoration_underline_offset | lower  | [19,20] vs [26,27] | as the audit (pin passes) | AGREE |
| audit_text_decoration_wavy | a wave  | 2 vs 5 rows | as the audit (pin passes) | AGREE |
| audit_text_decoration_dotted | dots  | 132 vs 68 px | as the audit (pin passes) | AGREE |
| audit_text_decoration_dashed | dashes  | 132 vs 84 px | as the audit (pin passes) | AGREE |
| audit_text_decoration_propagates_inline | underlined | holds | as the audit (pin passes) | AGREE |
| audit_text_decoration_not_into_inline_block | 0 | 2 red px, column 27 only (the space underline ending at 27.8 under floor(left)) | as the audit (pin passes) | NOT-COMPARABLE: edge pixel: no underline inside the inline-block |
| audit_text_decoration_none_on_link | [true,false] | [true,false] | as the audit (pin passes) | AGREE |
| audit_text_shadow_offset | shadow 6px right  | {"Some":3} / {"Some":9} | as the audit (pin passes) | AGREE |
| audit_text_line_height_unitless_inherits_factor | 64 | 64 | as the audit (pin passes) | AGREE |
| audit_text_line_height_length | 30 | 30 | as the audit (pin passes) | AGREE |
| audit_text_line_height_percent_inherits_computed | 20 | 20 | as the audit (pin passes) | AGREE |
| audit_text_line_height_normal | about 18  | 18 | as the audit (pin passes) | AGREE |
| audit_text_line_height_normal_computed | normal | normal | as the audit (pin passes) | AGREE |
| audit_text_line_height_unitless_computed | 32px | 32px | as the audit (pin passes) | AGREE |
| audit_text_half_leading_centres | centred  | [14,15,16,17,18,19,20,21,22,23,24] | as the audit (pin passes) | AGREE |
| audit_text_tall_span_grows_line | about 37  | 37 | as the audit (pin passes) | AGREE |
| audit_text_tall_inline_block_grows_line | about 54  | 55 | as the audit (pin passes) | AGREE |
| audit_text_valign_top | 0  | 0 | as the audit (pin passes) | AGREE |
| audit_text_valign_bottom | 30  | 30 | as the audit (pin passes) | AGREE |
| audit_text_valign_middle | about +0.85  | 0.765625 | as the audit (pin passes) | AGREE |
| audit_text_valign_length | -10  | -10 | as the audit (pin passes) | AGREE |
| audit_text_valign_negative_length | +5  | 5 | as the audit (pin passes) | AGREE |
| audit_text_valign_percent | -20  | -20 | as the audit (pin passes) | AGREE |
| audit_text_valign_sub | about +4  | 4.1875 | as the audit (pin passes) | AGREE |
| audit_text_valign_super | about -6  | -6.328125 | as the audit (pin passes) | AGREE |
| audit_text_valign_text_top | about -4.5  | -4 | as the audit (pin passes) | AGREE |
| audit_text_strut_br_line | 30 | 30 | as the audit (pin passes) | AGREE |
| audit_text_strut_empty_inline_no_line | 0 | 0 | as the audit (pin passes) | AGREE |
| audit_text_inline_block_space_gap | 24.45  | 24.453125 | as the audit (pin passes) | AGREE |
| audit_text_font_size_zero_collapses_gap | 20  | 20 | as the audit (pin passes) | AGREE |
| audit_text_font_shorthand_longhands | italic\|700\|20px\|30px | italic\|700\|20px\|30px | as the audit (pin passes) | AGREE |
| audit_text_font_shorthand_family | serif | serif | as the audit (pin passes) | AGREE |
| audit_text_font_shorthand_resets_line_height | normal | normal | as the audit (pin passes) | AGREE |
| audit_text_font_system_keyword | the system size  | 16px | as the audit (pin passes) | AGREE |
| audit_text_font_family_fallback_order | monospace  | 28.90625 vs 28.90625 | as the audit (pin passes) | AGREE |
| audit_text_font_family_monospace_advance | about 96  | 96.328125 | as the audit (pin passes) | AGREE |
| audit_text_font_family_serif_differs | different  | 76.875 vs 79.140625 | as the audit (pin passes) | AGREE |
| audit_text_font_family_system_ui | a different face  | 85.40625 vs 79.140625 | as the audit (pin passes) | AGREE |
| audit_text_font_weight_bold_wider | wider  | 79.140625 vs 86.234375 | as the audit (pin passes) | AGREE |
| audit_text_font_weight_relative | 700\|400\|900 | 700\|400\|900 | as the audit (pin passes) | AGREE |
| audit_text_font_weight_numeric_computed | 550 | 550 | as the audit (pin passes) | AGREE |
| audit_text_synthetic_bold | emboldened  | 252 vs 372 px | as the audit (pin passes) | AGREE |
| audit_text_upright_no_slant | upright  | {"Some":0} | as the audit (pin passes) | AGREE |
| audit_text_italic_slants | slanted  | {"Some":6} | as the audit (pin passes) | AGREE |
| audit_text_oblique_slants | slanted  | {"Some":6} | as the audit (pin passes) | AGREE |
| audit_text_synthetic_italic | slanted  | {"Some":7} | as the audit (pin passes) | AGREE |
| audit_text_font_stretch_computed_known_defect | "75%" (Chrome serializes the percentage) | 75% | condensed | AGREE |
| audit_text_font_size_keywords | 16px\|13px\|24px\|9px | 16px\|13px\|24px\|9px | as the audit (pin passes) | AGREE |
| audit_text_font_size_larger_smaller | 19.2\|13.33 | 19.2\|13.33 | as the audit (pin passes) | AGREE |
| audit_text_font_size_rem_em_percent | 32px\|30px\|30px | 32px\|30px\|30px | as the audit (pin passes) | AGREE |
| audit_text_tabular_nums_equal_widths | equal  | 26.703125 vs 26.703125 | as the audit (pin passes) | AGREE |
| audit_text_font_variant_numeric_computed | tabular-nums | tabular-nums | as the audit (pin passes) | AGREE |
| audit_text_font_kerning_none_wider_known_defect | about 8px wider than the kerned default (Liberation Sans A-V about -1.2px; unsure of the exact pair value) | 77.0625 vs 85.375 | per the assert (kerned both ways) | AGREE |
| audit_text_font_kerning_computed | none | none | as the audit (pin passes) | AGREE |
| audit_text_font_feature_settings_supported_known_defect | true | true | false | AGREE |
| audit_text_font_size_adjust_supported_known_defect | true (Chrome 127+) | true | false | AGREE |
| audit_text_font_size_adjust_scales_known_defect | about 1.93x as wide (x-height made 16px) | 32 vs 60.53125 | per the assert (unscaled) | AGREE |
| audit_text_rtl_paragraph_right | at the right  | {"Some":[366,398]} | as the audit (pin passes) | AGREE |
| audit_text_bidi_rtl_run_in_ltr_known_defect | the first word right of the second (the RTL run reorders) | 27.140625 vs 0 | per the assert (logical order) | AGREE |
| audit_text_bidi_ltr_run_in_rtl | LTR order  | 347.5 vs 377.75 | as the audit (pin passes) | AGREE |
| audit_text_dir_auto_hebrew | at the right  | {"Some":[366,398]} | as the audit (pin passes) | AGREE |
| audit_text_bdo_reverses_known_defect | "b" left of "a" | 8.90625 vs 0 | per the assert (not reversed) | AGREE |
| audit_text_rtl_numbers_ltr | LTR digits  | 364.40625 vs 382.203125 | as the audit (pin passes) | AGREE |
| audit_text_inline_split_two_rects | 2 | 2 | as the audit (pin passes) | AGREE |
| audit_text_inline_slice_first_has_left_border | red  | [255,0,0] | as the audit (pin passes) | AGREE |
| audit_text_inline_slice_second_no_left_border | not red  | [0,0,0] | as the audit (pin passes) | AGREE |
| audit_text_inline_clone_second_left_border_known_defect | the second fragment gets its own red left border | [255,0,0] | per the assert (not red) | AGREE |
| audit_text_inline_background_per_fragment | green in both fragments  | [401,888] | as the audit (pin passes) | AGREE |
| audit_text_inline_vertical_margin_no_effect | 20 | 20 | as the audit (pin passes) | AGREE |
| audit_text_inline_block_last_line_baseline | x on line 2  | 0 / 22 px | as the audit (pin passes) | AGREE |
| audit_text_inline_block_empty_baseline | about 4.2  | 5 | as the audit (pin passes) | AGREE |
| audit_text_inline_block_overflow_hidden_baseline | about 4.2  | 5 | as the audit (pin passes) | AGREE |
| audit_text_first_line_color_known_defect | a red first line | 451 | 0 | AGREE |
| audit_text_first_line_only_first | line 2 black  | 0 red px | as the audit (pin passes) | AGREE |
| audit_text_first_line_font_size_known_defect | a taller first line (paragraph over 50px) | 77 | 40 | AGREE |
| audit_text_first_letter_size_known_defect | the line about 55px | 55; browser: about 55 | per the assert (unchanged) | AGREE |
| audit_text_first_letter_color_known_defect | a red H | 109 | 0 | AGREE |
| audit_text_first_letter_drop_cap_known_defect | line 2 starts right of the cap (x > 20) | ink from x 2 (the cap itself, x 2..29); text beside the cap from x 30 | per the assert (no drop cap) | AUDIT-WRONG: the stated browser value does not hold under this probe; doc corrected, probe owed a re-aim |
| audit_text_initial_letter_supported_known_defect | true (Chrome 110+) | true | false | AGREE |
| audit_text_list_disc_marker | a disc | holds | as the audit (pin passes) | AGREE |
| audit_text_list_none_marker | 0 | 0 | as the audit (pin passes) | AGREE |
| audit_text_list_ol_start | wider marker  | 43 vs 26 | as the audit (pin passes) | AGREE |
| audit_text_list_upper_roman | roman wider  | 43 vs 27 | as the audit (pin passes) | AGREE |
| audit_text_list_lower_alpha_computed | lower-alpha | lower-alpha | as the audit (pin passes) | AGREE |
| audit_text_list_outside_text_at_edge | 40  | 40 | as the audit (pin passes) | AGREE |
| audit_text_list_inside_moves_text_known_defect | the text starts after the in-box marker (x > 50) | 62; browser: past 50 | per the assert (40) | AGREE |
| audit_text_list_reversed | 10 first  | 34 vs 43 | as the audit (pin passes) | AGREE |
| audit_text_list_li_value | wider marker  | 43 vs 26 | as the audit (pin passes) | AGREE |
| audit_text_list_nested_counters | about 13.35  | 13.34375 | as the audit (pin passes) | AGREE |
| audit_text_list_marker_color | red marker | holds | as the audit (pin passes) | AGREE |
| audit_text_list_marker_content | the string  | 48 | as the audit (pin passes) | AGREE |
| audit_text_q_quotes_paint | quoted  | 18.65625 vs 8 | as the audit (pin passes) | AGREE |
| audit_text_custom_quotes | the custom marks  | 45.375 vs 18.65625 | as the audit (pin passes) | AGREE |
| audit_text_wrap_balance_known_defect | 6 / 5, line 1 ending before x 260 | {"Some":[1,235]} | per the assert (greedy) | AGREE |
| audit_text_wrap_pretty_supported_known_defect | true (Chrome 117+) | true | false | AGREE |
| audit_text_rendering_supported_known_defect | true | true | false | AGREE |
| audit_text_font_smoothing_supported_known_defect | true (fairly sure Blink parses it everywhere) | true | false | AGREE |
| audit_text_caret_color_computed | rgb(255, 0, 0) | rgb(255, 0, 0) | as the audit (pin passes) | AGREE |
| audit_text_white_space_collapse_preserve | 17.8 wider  | 17.78125 | as the audit (pin passes) | AGREE |
| audit_text_wrap_mode_nowrap | 20 | 20 | as the audit (pin passes) | AGREE |
| audit_text_br_clear_attribute | below the float  | 50 | as the audit (pin passes) | AGREE |
| audit_text_br_clear_style | below the float  | 50 | as the audit (pin passes) | AGREE |
| audit_text_pre_in_flex | 40 | 40 | as the audit (pin passes) | AGREE |
| audit_text_min_content_longest_word_float_known_defect | its min-content, the longest word (53) | 53.390625 vs 53.390625 | per the assert (max-content) | AGREE |
| audit_text_min_content_keyword | equal  | 53.390625 vs 53.390625 | as the audit (pin passes) | AGREE |
| audit_text_max_content_keyword | equal  | 106.78125 vs 106.78125 | as the audit (pin passes) | AGREE |
| audit_text_unit_ch | 89  | 88.984375 | as the audit (pin passes) | AGREE |
| audit_text_unit_ex | about 83  | 84.53125 | as the audit (pin passes) | AGREE |
| audit_text_unit_lh_known_defect | 50 | 50 | 0 | AGREE |
| audit_text_range_client_rects_known_defect | 2 | 2 | throw:TypeError: undefined is not a function | AGREE |
| audit_text_range_bounding_rect_known_defect | height about 38.4 | height 37 (rects y 1 h 17, y 21 h 17) | throw:TypeError: undefined is not a function | AUDIT-WRONG: audit said about 38.4; in-flight SR1284 (Range rects), not edited here |
| audit_text_caret_position_from_point_known_defect | "3:1" (the text node, offset 1; Chrome 128+) | 3:1 | throw:TypeError: undefined is not a function | AGREE |
| audit_text_caret_range_from_point_known_defect | "3:1" | 3:1 | throw:TypeError: undefined is not a function | AGREE |
| audit_text_selection_to_string_blocks | "one\ntwo" | "one\ntwo" | as the audit (pin passes) | AGREE |
| audit_text_inner_text_blocks | "one\ntwo" | "one\ntwo" | as the audit (pin passes) | AGREE |
| audit_text_inner_text_br | "a\nb" | "a\nb" | as the audit (pin passes) | AGREE |
| audit_text_inner_text_paragraphs | "a\n\nb" | "a\n\nb" | as the audit (pin passes) | AGREE |
| audit_text_text_content_keeps_whitespace | " a b " | " a b " | as the audit (pin passes) | AGREE |
| audit_text_inner_text_collapses_whitespace | "a b" | "a b" | as the audit (pin passes) | AGREE |
| audit_text_offset_width_wrapped_inline_known_defect | its fragments' bounding width (about 75.6) | 76; browser: about 75.6 | per the assert (the first fragment) | AGREE |

## audit_css_ (117 tests)

| test | audit said | Chromium 158 | engine | verdict |
|---|---|---|---|---|
| audit_css_sticky_in_scroller_known_defect | `getBoundingClientRect().top` 0 | 0 | 30 | AGREE |
| audit_css_sticky_in_scroller_paint | [0,255,0] | [0,255,0] | as the audit (pin passes) | AGREE |
| audit_css_flex_gap_row | [0,70,140] | [0,70,140] | as the audit (pin passes) | AGREE |
| audit_css_flex_wrap_gap | [70,0] ; [0,30] | [70,0] ; [0,30] | as the audit (pin passes) | AGREE |
| audit_css_grid_repeat_fr_gap | three 100-wide columns at x 0 / 110 / 220. Was: `display: grid` was dropped by `apply_display`'s `other =>` arm, so the box stayed a block a | [[0,100],[110,100],[220,100]] | as the audit (pin passes) | AGREE |
| audit_css_grid_span_two | 210 wide. Was: `display: grid` was dropped by `apply_display`'s `other =>` arm, so the box stayed a block and its items stacked full width;  | 210 | as the audit (pin passes) | AGREE |
| audit_css_grid_template_areas | `#m` at (100, 20), 200 wide. Was: `display: grid` was dropped by `apply_display`'s `other =>` arm, so the box stayed a block and its items s | [100,20,200] | as the audit (pin passes) | AGREE |
| audit_css_grid_auto_fill_minmax | columns 116.67 wide, item 4 on row 2 at x 0. Was: `display: grid` was dropped by `apply_display`'s `other =>` arm, so the box stayed a block | 117 ; [0,20] | as the audit (pin passes) | AGREE |
| audit_css_custom_prop_fallback | rgb(255, 0, 0) | rgb(255, 0, 0) | as the audit (pin passes) | AGREE |
| audit_css_custom_prop_inherited | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_custom_prop_calc | 42 | 42 | as the audit (pin passes) | AGREE |
| audit_css_selector_has | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_selector_where_specificity | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_selector_is_specificity | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_selector_not_list | rgb(0, 0, 0) ; rgb(0, 0, 0) ; rgb(0, 128, 0) | rgb(0, 0, 0) ; rgb(0, 0, 0) ; rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_selector_nth_child_of | rgb(0, 128, 0) ; rgb(0, 0, 0) ; rgb(0, 128, 0) | rgb(0, 128, 0) ; rgb(0, 0, 0) ; rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_object_fit_contain_known_defect | the side bars empty (white at x 10) | [255,255,255] | [255,0,0] | AGREE |
| audit_css_object_fit_cover | [255,0,0] | [255,0,0] | as the audit (pin passes) | AGREE |
| audit_css_object_position_known_defect | red at x 10, white at x 190 | [255,0,0] ; [255,255,255] | [255,0,0] ; [255,0,0] | AGREE |
| audit_css_aspect_ratio | 90 | 90 | as the audit (pin passes) | AGREE |
| audit_css_clamp_font_size | 20px | 20px | as the audit (pin passes) | AGREE |
| audit_css_min_width_fn | 150 | 150 | as the audit (pin passes) | AGREE |
| audit_css_max_width_fn | 100 | 100 | as the audit (pin passes) | AGREE |
| audit_css_scroll_snap_mandatory | 100 | 100 | as the audit (pin passes) | AGREE |
| audit_css_scroll_behavior_smooth | at0 ; 200 | at0 ; 200 | as the audit (pin passes) | AGREE |
| audit_css_text_overflow_ellipsis_known_defect | the line ends in "…", so its last 16 columns differ from the `clip` line's | 0 ; [[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255, | 0 ; [[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255,255],[255,255, | AGREE |
| audit_css_line_clamp_known_defect | 40 tall | 40 | 100 | AGREE |
| audit_css_fixed_in_transformed_known_defect | at (30, 50) (a transformed ancestor is the fixed box's containing block) | [30,50] | [0,0] | AGREE |
| audit_css_stacking_control | [255,0,0] | [255,0,0] | as the audit (pin passes) | AGREE |
| audit_css_stacking_opacity | [0,255,0] | [0,255,0] | as the audit (pin passes) | AGREE |
| audit_css_stacking_isolation_known_defect | green (a stacking context, so its z-index 100 child stays under the z-index 1 sibling) | [0,255,0] | [255,0,0] | AGREE |
| audit_css_stacking_transform | [0,255,0] | [0,255,0] | as the audit (pin passes) | AGREE |
| audit_css_inset_shorthand | [10,0,200,100] | [10,0,200,100] | as the audit (pin passes) | AGREE |
| audit_css_margin_inline | [20,360] | [20,360] | as the audit (pin passes) | AGREE |
| audit_css_padding_block | 10px ; 20 | 10px ; 20 | as the audit (pin passes) | AGREE |
| audit_css_inset_inline_start | 15 | 15 | as the audit (pin passes) | AGREE |
| audit_css_media_min_width | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_media_range_syntax | rgb(0, 128, 0) ; rgb(255, 0, 0) | rgb(0, 128, 0) ; rgb(255, 0, 0) | as the audit (pin passes) | AGREE |
| audit_css_media_hover | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_media_prefers_dark | rgb(255, 0, 0) | rgb(255, 0, 0) | as the audit (pin passes) | AGREE |
| audit_css_matchmedia_range | true | true | as the audit (pin passes) | AGREE |
| audit_css_container_query | rgb(0, 128, 0) ; rgb(0, 0, 0) | rgb(0, 128, 0) ; rgb(0, 0, 0) | as the audit (pin passes) | AGREE |
| audit_css_supports_decl | holds. Was: `@supports` answers from `declaration_supported` (handlers/aether/src/css/mod.rs `property_supported` + the SR1048 value check), | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_supports_selector | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_supports_not | does not hold. Was: `@supports` answers from `declaration_supported` (handlers/aether/src/css/mod.rs `property_supported` + the SR1048 value | rgb(255, 0, 0) | as the audit (pin passes) | AGREE |
| audit_css_layer_order | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_layer_unlayered_wins | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_nesting_ampersand | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_nesting_relaxed | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_nesting_pseudo | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_transition_opacity_end | te ; 1 | te ; 1 | as the audit (pin passes) | AGREE |
| audit_css_transition_transform_end_known_defect | `getComputedStyle().transform` = `matrix(1, 0, 0, 1, 50, 0)` | te ; matrix(1, 0, 0, 1, 50, 0) | te ; translatex(50px) | AGREE |
| audit_css_keyframes_fill_both | 0.2 | 0.2 | as the audit (pin passes) | AGREE |
| audit_css_translate_centring_known_defect | `getBoundingClientRect()` at (80, 40) (it includes transforms) | [80,40] | [100,50] | AGREE |
| audit_css_translate_centring_paint | [0,0,255] ; [255,255,255] | [0,0,255] ; [255,255,255] | as the audit (pin passes) | AGREE |
| audit_css_margin_auto_flex | [150,40] | [150,40] | as the audit (pin passes) | AGREE |
| audit_css_margin_auto_grid | [150,40] | [150,40] | as the audit (pin passes) | AGREE |
| audit_css_radius_overflow_clip | [255,255,255] ; [255,0,0] | [255,255,255] ; [255,0,0] | as the audit (pin passes) | AGREE |
| audit_css_box_shadow_spread | [0,0,255] | [0,0,255] | as the audit (pin passes) | AGREE |
| audit_css_linear_gradient | left [251,0,3] ; right [4,0,252] | holds ; holds | as the audit (pin passes) | AGREE |
| audit_css_multiple_backgrounds_known_defect | green on the left half, blue on the right | [0,255,0] ; [0,0,255] | [0,255,0] ; [0,255,0] | AGREE |
| audit_css_background_size_cover | [255,0,0] ; [255,0,0] | [255,0,0] ; [255,0,0] | as the audit (pin passes) | AGREE |
| audit_css_filter_blur | 2px outside the box is tinted, got [255,163,163] | holds | as the audit (pin passes) | AGREE |
| audit_css_backdrop_filter | [0,0,0] | [0,0,0] | as the audit (pin passes) | AGREE |
| audit_css_writing_mode_vertical_rl | the first block is right of the second  | 20 vs 0 | as the audit (pin passes) | AGREE |
| audit_css_table_border_collapse_known_defect | the cells abut (cell b's rect starts where a's ends: the shared border is split half and half) | 55 | 53 | AGREE |
| audit_css_table_colspan | 124 | 124 | as the audit (pin passes) | AGREE |
| audit_css_table_rowspan | 74 | 74 | as the audit (pin passes) | AGREE |
| audit_css_table_layout_fixed | 100 ; 200 | 100 ; 200 | as the audit (pin passes) | AGREE |
| audit_css_multicol | [200,0] | [200,0] | as the audit (pin passes) | AGREE |
| audit_css_float_clear | 50 | 50 | as the audit (pin passes) | AGREE |
| audit_css_clearfix | 50 | 50 | as the audit (pin passes) | AGREE |
| audit_css_shape_outside_known_defect | the first line wraps the circle (an inline-block there starts near x 88) | 88 | 100 | AGREE |
| audit_css_before_attr | four W's wide | holds | as the audit (pin passes) | AGREE |
| audit_css_counters | '1' then '10'  | 8.90625 vs 17.796875 | as the audit (pin passes) | AGREE |
| audit_css_focus_visible | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_focus_within | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_placeholder_known_defect | red placeholder ink | 402 | 0 | AGREE |
| audit_css_selection_pseudo_known_defect | a green selection background | 1464 | 0 | AGREE |
| audit_css_pointer_events_none_hit | u | u | as the audit (pin passes) | AGREE |
| audit_css_pointer_events_none_click_known_defect | the click lands on `#u` under it | u | o | AGREE |
| audit_css_user_select_none | none | none | as the audit (pin passes) | AGREE |
| audit_css_cursor_pointer | pointer | computed cursor at the point: pointer | as the audit (pin passes) | NOT-COMPARABLE: the engine reads its UI cursor (e.cursor()); the computed value agrees |
| audit_css_visibility_hidden_hit | base | base | as the audit (pin passes) | AGREE |
| audit_css_display_none_hit | base | base | as the audit (pin passes) | AGREE |
| audit_css_opacity_zero_hit_known_defect | the overlay (opacity 0 is still a hit-test target) | o | base | AGREE |
| audit_css_width_fit_content | about 76, got 76.484375 | holds | as the audit (pin passes) | AGREE |
| audit_css_width_min_content | about 53, got 53.390625 | holds | as the audit (pin passes) | AGREE |
| audit_css_width_max_content | about 172, got 171.671875 | holds | as the audit (pin passes) | AGREE |
| audit_css_line_height_unitless | 40px | 40px | as the audit (pin passes) | AGREE |
| audit_css_baseline_gap_inline_block | about 55, got 54 | holds | as the audit (pin passes) | AGREE |
| audit_css_baseline_gap_img | about 55, got 54 | holds | as the audit (pin passes) | AGREE |
| audit_css_vertical_align_top | 50 | 50 | as the audit (pin passes) | AGREE |
| audit_css_unit_rem | 40 | 40 | as the audit (pin passes) | AGREE |
| audit_css_unit_em | 30 | 30 | as the audit (pin passes) | AGREE |
| audit_css_unit_vw | 200 | 200 | as the audit (pin passes) | AGREE |
| audit_css_unit_vh | 100 | 100 | as the audit (pin passes) | AGREE |
| audit_css_unit_dvh | 200 | 200 | as the audit (pin passes) | AGREE |
| audit_css_unit_ch | about 96, got 96.328125 | holds | as the audit (pin passes) | AGREE |
| audit_css_colour_hsl | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_colour_mix_known_defect | (128, 0, 128) | [128,0,128] | [255,255,255] | AGREE |
| audit_css_colour_oklch_known_defect | sRGB red | [255,0,0] | [255,255,255] | AGREE |
| audit_css_colour_current_color | rgb(0, 128, 0) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_css_accent_color_known_defect | a red check box | 32 | 0 | AGREE |
| audit_css_outline_offset | [255,0,0] ; [255,255,255] | [255,0,0] ; [255,255,255] | as the audit (pin passes) | AGREE |
| audit_css_border_image_known_defect | the border paints red | [255,0,0] | [0,0,0] | AGREE |
| audit_css_abs_left_right_width | 350 | 350 | as the audit (pin passes) | AGREE |
| audit_css_abs_shrink_to_fit | about 76, got 76.484375 | holds | as the audit (pin passes) | AGREE |
| audit_css_inline_block_text_after_block_known_defect | shrink-to-fit, about 76 for "hello world" | 76 | 400 | AGREE |
| audit_css_flex_child_min_height_zero | 150 | 150 | as the audit (pin passes) | AGREE |
| audit_css_flex_child_min_height_auto | 500 | 500 | as the audit (pin passes) | AGREE |
| audit_css_box_sizing_border_box | 200 ; 250 | 200 ; 250 | as the audit (pin passes) | AGREE |
| audit_css_flex_justify_align | [0,175,350] ; 40 | [0,175,350] ; 40 | as the audit (pin passes) | AGREE |
| audit_css_img_max_width_auto_height | [400,200] | [400,200] | as the audit (pin passes) | AGREE |
| audit_css_inline_block_whitespace_gap | about 54.4, got 54.453125 | holds | as the audit (pin passes) | AGREE |
| audit_css_hidden_attribute | none ; [0,0] | none ; [0,0] | as the audit (pin passes) | AGREE |
| audit_css_display_contents_known_defect | its children are flex items: `#b` at (50, 0) | [50,0] | [0,10] | AGREE |

## audit_forms_ (144 tests)

| test | audit said | Chromium 158 | engine | verdict |
|---|---|---|---|---|
| audit_forms_typing_sets_value | "abc". | abc | as the audit (pin passes) | AGREE |
| audit_forms_typing_fires_input_per_key | "in:a,in:ab". | in:a,in:ab | as the audit (pin passes) | AGREE |
| audit_forms_input_event_input_type_known_defect | "insertText:a" (an InputEvent) | insertText:a | undefined:undefined | AGREE |
| audit_forms_maxlength_truncates_typing | "abc". | abc | as the audit (pin passes) | AGREE |
| audit_forms_readonly_ignores_typing | "x". | x | as the audit (pin passes) | AGREE |
| audit_forms_readonly_is_focusable | activeElement "i". (SR1261, AETHERTEXTCHANGEFOCUSSYNC, made click / keyboard / script focus one road; pinned on the merged tree.) | i | as the audit (pin passes) | AGREE |
| audit_forms_disabled_not_focused_by_click | activeElement stays the body. | true | as the audit (pin passes) | AGREE |
| audit_forms_disabled_not_submitted | `/go?a=1`. | Get https://example.com/go?a=1 - - | as the audit (pin passes) | AGREE |
| audit_forms_disabled_ignores_typing | "". |  | as the audit (pin passes) | AGREE |
| audit_forms_placeholder_painted_when_empty | grey ink in the box (#757575 placeholder ink). | holds | as the audit (pin passes) | AGREE |
| audit_forms_placeholder_hidden_after_typing | the placeholder is hidden as soon as the value is non-empty. (A click on blank page blurs the field first, so the focus ring is not counted. | holds | as the audit (pin passes) | AGREE |
| audit_forms_autofocus_on_load | activeElement "b". (SR1261, AETHERTEXTCHANGEFOCUSSYNC, made click / keyboard / script focus one road; pinned on the merged tree.) | b | as the audit (pin passes) | AGREE |
| audit_forms_value_vs_default_value_after_typing | "xy\|x". | xy\|x | as the audit (pin passes) | AGREE |
| audit_forms_default_value_set_on_dirty_keeps_value | "xy". | xy | as the audit (pin passes) | AGREE |
| audit_forms_default_value_set_on_clean_changes_value | "z". | z | as the audit (pin passes) | AGREE |
| audit_forms_select_selects_all | "0,5". | 0,5 | as the audit (pin passes) | AGREE |
| audit_forms_set_selection_range | "1,3". | 1,3 | as the audit (pin passes) | AGREE |
| audit_forms_selection_start_after_typing_known_defect | "3" | 3 | 0 | AGREE |
| audit_forms_caret_at_click_position | "Zabcdefghij". | Zabcdefghij | as the audit (pin passes) | AGREE |
| audit_forms_label_for_focuses_input | activeElement "i". (SR1261, AETHERTEXTCHANGEFOCUSSYNC, made click / keyboard / script focus one road; pinned on the merged tree.) | i | as the audit (pin passes) | AGREE |
| audit_forms_wrapping_label_toggles_checkbox | true. | true | as the audit (pin passes) | AGREE |
| audit_forms_wrapping_label_focuses_input | activeElement "i". (SR1261, AETHERTEXTCHANGEFOCUSSYNC, made click / keyboard / script focus one road; pinned on the merged tree.) | i | as the audit (pin passes) | AGREE |
| audit_forms_label_control_and_labels | "i,2". | i,2 | as the audit (pin passes) | AGREE |
| audit_forms_checkbox_checked_vs_default_checked | "true,false". | true,false | as the audit (pin passes) | AGREE |
| audit_forms_checkbox_click_clears_indeterminate | "false,true". | false,true | as the audit (pin passes) | AGREE |
| audit_forms_checkbox_space_toggles | false. | false | as the audit (pin passes) | AGREE |
| audit_forms_checkbox_default_value_on | "on". | on | as the audit (pin passes) | AGREE |
| audit_forms_checkbox_click_input_change_order | "click:true,input,change". | click:true,input,change | as the audit (pin passes) | AGREE |
| audit_forms_radio_group_scoped_to_form_known_defect | "true,true" (a different group) | true,true | false,true | AGREE |
| audit_forms_radio_arrow_down_moves_and_checks | "b,true". | b,true | as the audit (pin passes) | AGREE |
| audit_forms_radio_arrow_wraps | "a,true". | a,true | as the audit (pin passes) | AGREE |
| audit_forms_radio_group_one_tab_stop | "x,b,y". | x,b,y | as the audit (pin passes) | AGREE |
| audit_forms_select_value_selected_index | "b,1". | b,1 | as the audit (pin passes) | AGREE |
| audit_forms_select_set_value | "0". | 0 | as the audit (pin passes) | AGREE |
| audit_forms_select_keyboard_change_known_defect | picks B and fires change ("ch:b") | ["ch:b","b"] | ["","a"] | AGREE |
| audit_forms_select_keyboard_skips_disabled_option_known_defect | "c" | c | a | AGREE |
| audit_forms_select_multiple_selected_options_known_defect | "2,A" (the FIRST selected option) | 2,A | 2,C | AGREE |
| audit_forms_select_optgroup_flattened | "3,C". | 3,C | as the audit (pin passes) | AGREE |
| audit_forms_select_size_list_box_height_known_defect | a list box about four rows tall (about 70 px vs the dropdown's 19) | 70 | 19 | AGREE |
| audit_forms_select_paints_selected_text | the button shows the selected option's label. | holds | as the audit (pin passes) | AGREE |
| audit_forms_select_width_fits_longest_option_known_defect | the width fits the LONGEST option (b far wider than a) | 179 | 29 | AGREE |
| audit_forms_textarea_rows_height | rows=6 more than twice rows=2. | holds | as the audit (pin passes) | AGREE |
| audit_forms_textarea_cols_width_known_defect | cols=40 more than twice cols=10 (about 323 vs 101 px) | [102,343] | [400,400] | AGREE |
| audit_forms_textarea_crlf_normalized | length 3. | 3 | as the audit (pin passes) | AGREE |
| audit_forms_textarea_enter_inserts_newline | "a\nb". | ["true","none"] | as the audit (pin passes) | AGREE |
| audit_forms_textarea_default_value_text_content | "hi,z". | hi,z | as the audit (pin passes) | AGREE |
| audit_forms_textarea_leading_newline_dropped | length 2. | 2 | as the audit (pin passes) | AGREE |
| audit_forms_button_default_type_submit | "submit,submit". | submit,submit | as the audit (pin passes) | AGREE |
| audit_forms_disabled_button_no_submit | none. | none | as the audit (pin passes) | AGREE |
| audit_forms_disabled_button_no_click_event_known_defect | no click event |  | click | AGREE |
| audit_forms_button_enter_submits | `/go?q=1`. | Get https://example.com/go?q=1 - - | as the audit (pin passes) | AGREE |
| audit_forms_button_space_submits | `/go?q=1`. | Get https://example.com/go?q=1 - - | as the audit (pin passes) | AGREE |
| audit_forms_nested_span_in_button_submits | `/go?q=1`. | Get https://example.com/go?q=1 - - | as the audit (pin passes) | AGREE |
| audit_forms_formaction | `/other?q=1`. | Get https://example.com/other?q=1 - - | as the audit (pin passes) | AGREE |
| audit_forms_formmethod_post | POST body "q=1". | Post https://example.com/go application/x-www-form-urlencoded q=1 | as the audit (pin passes) | AGREE |
| audit_forms_formnovalidate | `/go?q=`. | Get https://example.com/go?q= - - | as the audit (pin passes) | AGREE |
| audit_forms_implicit_submit_with_button | `/go?q=x&act=go`. | Get https://example.com/go?q=x&act=go - - | as the audit (pin passes) | AGREE |
| audit_forms_implicit_submit_single_field | `/go?q=x`. | Get https://example.com/go?q=x - - | as the audit (pin passes) | AGREE |
| audit_forms_implicit_submit_blocked_two_fields | none. | none | as the audit (pin passes) | AGREE |
| audit_forms_implicit_submit_disabled_default_button | none. | none | as the audit (pin passes) | AGREE |
| audit_forms_enter_submit_prevented | none, the listener ran. | ["sub","none"] | as the audit (pin passes) | AGREE |
| audit_forms_request_submit_fires_submit | "submit" then `/go?q=1`. | ["submit","Get https://example.com/go?q=1 - -"] | as the audit (pin passes) | AGREE |
| audit_forms_request_submit_validates | "invalid", none. | ["invalid","none"] | as the audit (pin passes) | AGREE |
| audit_forms_submit_method_no_event_no_validation | "", `/go?q=`. | ["Get https://example.com/go?q= - -",""] | as the audit (pin passes) | AGREE |
| audit_forms_submitter_clicked_button_known_defect | "by:b" (one event) | by:b | by:b,by:null | AGREE |
| audit_forms_submitter_implicit_default_button_known_defect | "by:a" (one event) | by:a | by:a,by:null | AGREE |
| audit_forms_request_submit_with_submitter | `/go?q=1&act=b`. | Get https://example.com/go?q=1&act=b - - | as the audit (pin passes) | AGREE |
| audit_forms_get_space_plus | `q=a+b`. | Get https://example.com/go?q=a+b - - | as the audit (pin passes) | AGREE |
| audit_forms_get_utf8_and_reserved | `q=%C3%A9&r=%26%3D%2B`. | Get https://example.com/go?q=%C3%A9&r=%26%3D%2B - - | as the audit (pin passes) | AGREE |
| audit_forms_get_multiple_values | `t=1&t=2&s=A&s=C`. | Get https://example.com/go?t=1&t=2&s=A&s=C - - | as the audit (pin passes) | AGREE |
| audit_forms_get_unchecked_omitted_hidden_sent | `h=x`. | Get https://example.com/go?h=x - - | as the audit (pin passes) | AGREE |
| audit_forms_get_only_submitter_button | `q=1&b=two`. | Get https://example.com/go?q=1&b=two - - | as the audit (pin passes) | AGREE |
| audit_forms_get_replaces_action_query | `/go?q=1`. | Get https://example.com/go?q=1 - - | as the audit (pin passes) | AGREE |
| audit_forms_get_no_action_is_document_url | `https://example.com/?q=1`. | Get https://example.com/?q=1 - - | as the audit (pin passes) | AGREE |
| audit_forms_get_image_button_coordinates | `q=1&i.x=<n>&i.y=<n>`. | holds | as the audit (pin passes) | AGREE |
| audit_forms_post_urlencoded_body | `q=a+b&r=%C3%A9` under application/x-www-form-urlencoded. | Post https://example.com/go application/x-www-form-urlencoded q=a+b&r=%C3%A9 | as the audit (pin passes) | AGREE |
| audit_forms_post_multipart_body | content type `multipart/form-data; boundary=...`, a part `Content-Disposition: form-data; name="q"` CRLF CRLF `v`. | holds ; holds | as the audit (pin passes) | AGREE |
| audit_forms_enctype_method_reflect | "application/x-www-form-urlencoded,post,get". | application/x-www-form-urlencoded,post,get | as the audit (pin passes) | AGREE |
| audit_forms_target_blank_staged | the shell's call). Chromium: "_blank" and a navigation to `/go?q=1` (in a new browsing context). | ["_blank","Get https://example.com/go?q=1 - -"] | as the audit (pin passes) | AGREE |
| audit_forms_novalidate_form | `/go?q=`. | Get https://example.com/go?q= - - | as the audit (pin passes) | AGREE |
| audit_forms_formdata_entries_order | "a,b,c". | a,b,c | as the audit (pin passes) | AGREE |
| audit_forms_formdata_append_set_getall | "1,2\|3". | 1,2\|3 | as the audit (pin passes) | AGREE |
| audit_forms_formdata_empty_file_entry | "true\|\|application/octet-stream". | true\|\|application/octet-stream | as the audit (pin passes) | AGREE |
| audit_forms_formdata_submitter_argument | "save". | save | as the audit (pin passes) | AGREE |
| audit_forms_urlsearchparams_from_formdata | "q=a+b&r=%C3%A9". | q=a+b&r=%C3%A9 | as the audit (pin passes) | AGREE |
| audit_forms_formdata_request_body_multipart | the text holds `name="q"` and `v`. | mp:true:true | as the audit (pin passes) | AGREE |
| audit_forms_required_blocks_submit_known_defect | no navigation | none | Get https://example.com/go?a= - - | AGREE |
| audit_forms_required_focuses_first_invalid_known_defect | activeElement "a" (and the validation bubble) | a | s | AGREE |
| audit_forms_invalid_event_on_click_submit | "inv:a,inv:b". | inv:a,inv:b | as the audit (pin passes) | AGREE |
| audit_forms_set_custom_validity | "nope,true,false". | nope,true,false | as the audit (pin passes) | AGREE |
| audit_forms_custom_validity_blocks_submit_known_defect | no navigation | none | Get https://example.com/go?q=x - - | AGREE |
| audit_forms_report_validity | "inv,false". | inv,false | as the audit (pin passes) | AGREE |
| audit_forms_form_check_validity | "false". | false | as the audit (pin passes) | AGREE |
| audit_forms_value_missing_message | "true,true". | true,true | as the audit (pin passes) | AGREE |
| audit_forms_email_type_mismatch | "true,false". | true,false | as the audit (pin passes) | AGREE |
| audit_forms_url_type_mismatch | "true,false". | true,false | as the audit (pin passes) | AGREE |
| audit_forms_number_range_step_flags | "true,true,true". | true,true,true | as the audit (pin passes) | AGREE |
| audit_forms_pattern_anchored | "12a" mismatches, "12" matches: "true,false". | true,false | as the audit (pin passes) | AGREE |
| audit_forms_minlength_after_user_edit_known_defect | script value false, typed true ("false,true") | false,true | false,false | AGREE |
| audit_forms_will_validate | "false,false,false,true". | false,false,false,true | as the audit (pin passes) | AGREE |
| audit_forms_number_arrow_up_steps_known_defect | "3" | 3 | 1 | AGREE |
| audit_forms_number_arrow_down_steps_known_defect | "4" | 4 | 5 | AGREE |
| audit_forms_number_value_as_number | "2.5,NaN". | 2.5,NaN | as the audit (pin passes) | AGREE |
| audit_forms_number_sanitizes_text | "". |  | as the audit (pin passes) | AGREE |
| audit_forms_range_default_midpoint | "50,5". | 50,5 | as the audit (pin passes) | AGREE |
| audit_forms_range_clamp_and_step | "100,20". | 100,20 | as the audit (pin passes) | AGREE |
| audit_forms_date_value_and_value_as_date | "\|2024-03-05T00:00:00.000Z". | \|2024-03-05T00:00:00.000Z | as the audit (pin passes) | AGREE |
| audit_forms_time_value_as_number | "13:45,49500000". | 13:45,49500000 | as the audit (pin passes) | AGREE |
| audit_forms_color_normalization_known_defect | "#ff0000,#000000,#000000" (a value that is not a valid simple colour becomes #000000, HTML §4.10.5.1.15; Chromium `ColorInputType::SanitizeV | #ff0000,#000000,#ff0000 (and bogus -> #000000) | #ff0000,#000000,#ff0000 | AUDIT-WRONG: audit said #000000 for red; Chromium 158 accepts any CSS colour, so the engine value EQUALS Chromium; in-flight SR1279 (color), not edited h |
| audit_forms_password_masked_paint | bullets. | holds | as the audit (pin passes) | AGREE |
| audit_forms_type_reflection | "search,tel,text". | search,tel,text | as the audit (pin passes) | AGREE |
| audit_forms_file_input_empty_and_click | "0", none. | ["0","none"] | as the audit (pin passes) | AGREE |
| audit_forms_autocomplete_inputmode_enterkeyhint | "email,numeric,go,on". | email,numeric,go,on | as the audit (pin passes) | AGREE |
| audit_forms_elements_named_access | "1,1,2". | 1,1,2 | as the audit (pin passes) | AGREE |
| audit_forms_radio_node_list_value | "2". | 2 | as the audit (pin passes) | AGREE |
| audit_forms_form_attribute_association | "f,f". | f,f | as the audit (pin passes) | AGREE |
| audit_forms_form_attribute_submitted | `/go?x=1`. | Get https://example.com/go?x=1 - - | as the audit (pin passes) | AGREE |
| audit_forms_fieldset_disabled_except_legend | "true,false". | true,false | as the audit (pin passes) | AGREE |
| audit_forms_fieldset_disabled_not_submitted | `/go?a=1`. | Get https://example.com/go?a=1 - - | as the audit (pin passes) | AGREE |
| audit_forms_fieldset_disabled_ignores_typing | "". |  | as the audit (pin passes) | AGREE |
| audit_forms_reset_restores_defaults | "x,false". | x,false | as the audit (pin passes) | AGREE |
| audit_forms_reset_event | "reset". | reset | as the audit (pin passes) | AGREE |
| audit_forms_reset_button_click | "x". | x | as the audit (pin passes) | AGREE |
| audit_forms_reset_restores_select | "b". | b | as the audit (pin passes) | AGREE |
| audit_forms_output_element | "5\|5,7,f". | 5\|5,7,f | as the audit (pin passes) | AGREE |
| audit_forms_output_not_submitted | `/go?q=1`. | Get https://example.com/go?q=1 - - | as the audit (pin passes) | AGREE |
| audit_forms_datalist_input | "d,ab". | d,ab | as the audit (pin passes) | AGREE |
| audit_forms_details_summary_click | "true". | true | as the audit (pin passes) | AGREE |
| audit_forms_details_summary_enter | "s,true". | s,true | as the audit (pin passes) | AGREE |
| audit_forms_details_toggle_event | "attr:true,sync,toggle:open". | attr:true,sync,toggle:open | as the audit (pin passes) | AGREE |
| audit_forms_dialog_method_closes_known_defect | the dialog closes with returnValue "ok" ("false,ok"), no navigation | ["false,ok","none"] | ["true,","none"] | AGREE |
| audit_forms_tab_order_skips | "a,d,e,d". | a,d,e,d | as the audit (pin passes) | AGREE |
| audit_forms_tab_order_positive_tabindex | "b,a". | b,a | as the audit (pin passes) | AGREE |
| audit_forms_tab_from_clicked_field | "b". | b | as the audit (pin passes) | AGREE |
| audit_forms_pseudo_focus | green background. (SR1261, AETHERTEXTCHANGEFOCUSSYNC, made click / keyboard / script focus one road; pinned on the merged tree.) | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_forms_pseudo_focus_paints | green pixels. (SR1261, AETHERTEXTCHANGEFOCUSSYNC, made click / keyboard / script focus one road; pinned on the merged tree.) | holds | as the audit (pin passes) | AGREE |
| audit_forms_pseudo_disabled | green. | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_forms_pseudo_checked_after_click_known_defect | rgb(0, 128, 0) | rgb(0, 128, 0) | rgba(0, 0, 0, 0) | AGREE |
| audit_forms_pseudo_required | green. | rgb(0, 128, 0) | as the audit (pin passes) | AGREE |
| audit_forms_pseudo_read_only | "true,true,false". | true,true,false | as the audit (pin passes) | AGREE |
| audit_forms_pseudo_default_known_defect | "true,false,true" | true,false,true | false,false,true | AGREE |
| audit_forms_pseudo_indeterminate_known_defect | "true,true" | true,true | false,false | AGREE |
| audit_forms_pseudo_optional | "true,false". | true,false | as the audit (pin passes) | AGREE |
| audit_forms_pseudo_enabled | "true,false". | true,false | as the audit (pin passes) | AGREE |

## audit_js_ (90 tests)

| test | audit said | Chromium 158 | engine | verdict |
|---|---|---|---|---|
| audit_js_fetch_json | json:true:200:7 | json:true:200:7 | as the audit (pin passes) | AGREE |
| audit_js_fetch_404_not_ok | 404:false:404 | 404:false:404 | as the audit (pin passes) | AGREE |
| audit_js_fetch_abort_controller | abort:AbortError | abort:AbortError | as the audit (pin passes) | AGREE |
| audit_js_xhr_json_onload | xhr:200:7:4 | xhr:200:7:4 | as the audit (pin passes) | AGREE |
| audit_js_xhr_onerror_refused | err:0 | err:0 | as the audit (pin passes) | AGREE |
| audit_js_web_storage | ls:v:null:w,rm:null,end | ls:v:null:w,rm:null,end | as the audit (pin passes) | AGREE |
| audit_js_history_push_replace_popstate | push:#/p1:1,repl:#/p3:3,sync,pop:{"a":1}:#/p1 | push:#/p1:1,repl:#/p3:3,sync,pop:{"a":1}:#/p1 | as the audit (pin passes) | AGREE |
| audit_js_location_hash_hashchange | sync:#x,hc:#x:#x | sync:#x,hc:#x:#x | as the audit (pin passes) | AGREE |
| audit_js_intersection_observer_scroll | rm:true,io:false,io:true | rm:true,io:false,io:true | as the audit (pin passes) | AGREE |
| audit_js_resize_observer | ro:100,ro:150 | ro:100,ro:150 | as the audit (pin passes) | AGREE |
| audit_js_mutation_observer_subtree | mo:childList\|attributes\|characterData | mo:childList\|attributes\|characterData | as the audit (pin passes) | AGREE |
| audit_js_raf_loop_cancel | raf:3,t | raf:3,t | as the audit (pin passes) | AGREE |
| audit_js_request_idle_callback | idle:number:false | idle:number:false | as the audit (pin passes) | AGREE |
| audit_js_task_microtask_order | sync,pr,qm,t0,iv1,iv2 ; sync,pr,qm,t0,iv1,iv2 | sync,pr,qm,t0,iv1,iv2 ; sync,pr,qm,t0,iv1,iv2 | as the audit (pin passes) | AGREE |
| audit_js_event_delegation_closest_matches | cap,tgt,bub:i1:true:3 | cap,tgt,bub:i1:true:3 | as the audit (pin passes) | AGREE |
| audit_js_link_click_prevent_default | a:true,hash: | a:true,hash: | as the audit (pin passes) | AGREE |
| audit_js_listener_once_passive | once:1,passive:false | once:1,passive:false | as the audit (pin passes) | AGREE |
| audit_js_custom_event_detail_composed | ce:1:true:true | ce:1:true:true | as the audit (pin passes) | AGREE |
| audit_js_classlist_toggle_replace | cl:true:false:true:b:true | cl:true:false:true:b:true | as the audit (pin passes) | AGREE |
| audit_js_dataset_round_trip | ds:x:y | ds:x:y | as the audit (pin passes) | AGREE |
| audit_js_custom_property_set_get | cp:4px:4px | cp:4px:4px | as the audit (pin passes) | AGREE |
| audit_js_bounding_rect_offset_parent | rect:40:60:50,op:p:10:20 | rect:40:60:50,op:p:10:20 | as the audit (pin passes) | AGREE |
| audit_js_scroll_into_view_center | siv:1400 | siv:1400 | as the audit (pin passes) | AGREE |
| audit_js_window_scroll_to_sync | st:200 | st:200 | as the audit (pin passes) | AGREE |
| audit_js_element_scroll_to | `el:50` | el:50 | el:0 | AGREE (flipped to a passing pin by SR1263 after this measurement; the pin re-measured in Chromium 158 on the merged tree: passes) |
| audit_js_form_data_entries | fd:a=1&h=2&c=on&s=y | fd:a=1&h=2&c=on&s=y | as the audit (pin passes) | AGREE |
| audit_js_form_request_submit | submit:null:true | submit:null:true | as the audit (pin passes) | AGREE |
| audit_js_constraint_validation | `inv,cv:false:true:true,pm:true,ok:true:true:true` | inv,cv:false:true:true,pm:true,ok:true:true:true | inv,cv:false:true:false,pm:true,ok:true:true:false | AGREE (flipped to a passing pin by SR1263 after this measurement; the pin re-measured in Chromium 158 on the merged tree: passes) |
| audit_js_input_change_typing_order | `input:a,input:ab,change:ab`. Was SR1256's known defect (no text control ever committed `change`); built by AETHERTEXTCHANGEFOCUSSYNC (SR126 | input:a,input:ab,change:ab ; input:a,input:ab,change:ab | as the audit (pin passes) | AGREE |
| audit_js_checkbox_click_event_order | click,input,change,cb:true | click,input,change,cb:true | as the audit (pin passes) | AGREE |
| audit_js_radio_group_exclusive | false:true | false:true | as the audit (pin passes) | AGREE |
| audit_js_label_for_activation | true | true | as the audit (pin passes) | AGREE |
| audit_js_select_value_option_added | sel:1,len:3,val:c,end | sel:1,len:3,val:c,end | as the audit (pin passes) | AGREE |
| audit_js_details_toggle | open:true,toggle:true ; open:true,toggle:true,toggle:false | open:true,toggle:true ; open:true,toggle:true,toggle:false | as the audit (pin passes) | AGREE |
| audit_js_dialog_show_modal_close | modal:true:true,close:ok | modal:true:true,close:ok | as the audit (pin passes) | AGREE |
| audit_js_dialog_escape_closes | cancel,close:false | cancel,close:false | as the audit (pin passes) | AGREE |
| audit_js_popover_show_hide | pop:true,toggle:open ; pop:true,toggle:open,hide:false,toggle:closed | pop:true,toggle:open ; pop:true,toggle:open,hide:false,toggle:closed | as the audit (pin passes) | AGREE |
| audit_js_contenteditable_typing_known_defect | `ce:insertText:x` | ce:insertText:x |  | AGREE |
| audit_js_exec_command_insert_text_known_defect | `ex:true:ayz` | ex:true:ayz ; function | throw:TypeError: undefined is not a function ; undefined | AGREE |
| audit_js_clipboard_write_text | t:function,clip:settled | t:function,clip:settled | as the audit (pin passes) | AGREE |
| audit_js_focus_blur_events | focus,focusin,f:a,blur,focusout,act:b | focus,focusin,f:a,blur,focusout,act:b | as the audit (pin passes) | AGREE |
| audit_js_tabindex_order | `b`. Was SR1256's known defect (`c`: a script `focus()` never reached `engine.focused_node`, so Tab began at the document); built by AETHERT | b | as the audit (pin passes) | AGREE |
| audit_js_template_fragment_adjacent_outer | tpl:2,frag:0:3,iah:S,oh:EM:false | tpl:2,frag:0:3,iah:S,oh:EM:false | as the audit (pin passes) | AGREE |
| audit_js_inner_html_script_not_executed | set,end | set,end | as the audit (pin passes) | AGREE |
| audit_js_custom_elements_lifecycle | conn,up:true,attr:k:null:v,disc,wd | conn,up:true,attr:k:null:v,disc,wd | as the audit (pin passes) | AGREE |
| audit_js_shadow_slots_slotchange | as:1,slotchange:1 ; as:1,slotchange:1,slotchange:2 | as:1,slotchange:1 ; as:1,slotchange:1,slotchange:2 | as the audit (pin passes) | AGREE |
| audit_js_shadow_style_encapsulation_host_known_defect | `(120, "rgb(0, 0, 0)\|rgb(255, 0, 0)")` | [120,"rgb(0, 0, 0)\|rgb(255, 0, 0)"] | [400,"rgb(0, 0, 0)\|"] | AGREE |
| audit_js_shadow_event_retargeting_known_defect | `rt:hs3:BUTTON` | rt:hs3:BUTTON | rt::BODY | AGREE |
| audit_js_shadow_event_retargeting_script_click | rt:hs4:BUTTON | rt:hs4:BUTTON | as the audit (pin passes) | AGREE |
| audit_js_url_search_params | https://x.test/p/a?b=1#c\|x=1&y=a+b\|1 | https://x.test/p/a?b=1#c\|x=1&y=a+b\|1 | as the audit (pin passes) | AGREE |
| audit_js_text_encoder_decoder | 2:233 | 2:233 | as the audit (pin passes) | AGREE |
| audit_js_structured_clone | true:2:true:5 | true:2:true:5 | as the audit (pin passes) | AGREE |
| audit_js_crypto_random | true:16:true | true:16:true | as the audit (pin passes) | AGREE |
| audit_js_base64 | aGk=:hi | aGk=:hi | as the audit (pin passes) | AGREE |
| audit_js_intl_number_format | 1,234,567.891\|$1,234.50\|1,234.5 | 1,234,567.891\|$1,234.50\|1,234.5 | as the audit (pin passes) | AGREE |
| audit_js_intl_date_time_format | 1/2/2020\|January 2, 2020 | 1/2/2020\|January 2, 2020 | as the audit (pin passes) | AGREE |
| audit_js_date_iso_parse | 1577934245000:2 | 1577934245000:2 | as the audit (pin passes) | AGREE |
| audit_js_performance_timing | true\|true\|1\|1\|measure\|function | true\|true\|1\|1\|measure\|function | as the audit (pin passes) | AGREE |
| audit_js_match_media_change | `mm:false,change:true` | mm:false,change:true | mm:false,throw:TypeError: Illegal invocation | AGREE (flipped to a passing pin by SR1263 after this measurement; the pin re-measured in Chromium 158 on the merged tree: passes) |
| audit_js_post_message_srcdoc_iframe | bc:function,msg:hi:true:https://example.com | bc:function,msg:hi:true:https://example.com | as the audit (pin passes) | AGREE |
| audit_js_blob_object_url_img_known_defect | `url:blob:,load:3` | url:blob:,load:3 | url:blob:,error | AGREE |
| audit_js_file_reader_read_as_text | fr:5:233,bt:5 | fr:5:233,bt:5 | as the audit (pin passes) | AGREE |
| audit_js_canvas_fill_get_image_data_paints | gid:255\|0\|0\|255 ; [255,0,0] | gid:255\|0\|0\|255 ; [255,0,0] | as the audit (pin passes) | AGREE |
| audit_js_canvas_to_data_url_measure_text | true | true | as the audit (pin passes) | AGREE |
| audit_js_canvas_draw_image | di:255 | di:255 | as the audit (pin passes) | AGREE |
| audit_js_script_defer_module_order | inline,defer,module,dcl | inline,defer,module,dcl | as the audit (pin passes) | AGREE |
| audit_js_dynamic_import_meta_url | imp:42:true | imp:42:true | as the audit (pin passes) | AGREE |
| audit_js_inline_onclick_javascript_href | b:click,js | b:click,js | as the audit (pin passes) | AGREE |
| audit_js_window_onerror_unhandledrejection | err:true,unh:r | err:true,unh:r | as the audit (pin passes) | AGREE |
| audit_js_cookie_navigator_basics | `true\|true\|true\|true\|true` | true\|true\|true\|true\|true | true\|false\|true\|true\|true | AGREE (flipped to a passing pin by SR1263 after this measurement; the pin re-measured in Chromium 158 on the merged tree: passes) |
| audit_js_element_animate_finished | t:true,fin:finished:true | t:true,fin:finished:true | as the audit (pin passes) | AGREE |
| audit_js_ready_state_dcl_load_order | rs:loading,defer:interactive,dcl:interactive,load:complete | rs:loading,defer:interactive,dcl:interactive,load:complete | as the audit (pin passes) | AGREE |
| audit_js_selection_range_selectionchange | sel:ell:1,sc | sel:ell:1,sc | as the audit (pin passes) | AGREE |
| audit_js_pointer_capture | down:true,move:pad,up,lost | down:true,move:pad,up,lost | as the audit (pin passes) | AGREE |
| audit_js_drag_event_touch_action | function:none | function:none | as the audit (pin passes) | AGREE |
| audit_js_websocket_refused | ws:error,close:1006 | ws:error,close:1006 | as the audit (pin passes) | AGREE |
| audit_js_event_source_refused | es:error:0 | es:error:0 | as the audit (pin passes) | AGREE |
| audit_js_worker_blob_url | w:42 | w:42 | as the audit (pin passes) | AGREE |
| audit_js_service_worker_register_settles | sw:true,reg:settled | sw:true,reg:settled | as the audit (pin passes) | AGREE |
| audit_js_window_open | true | true | as the audit (pin passes) | AGREE |
| audit_js_alert_confirm_prompt_no_hang | undefined\|boolean\|true | undefined\|boolean\|true | as the audit (pin passes) | AGREE |
| audit_js_layout_read_after_style_write | ow:123,cs:123px,cls:200:200 | ow:123,cs:123px,cls:200:200 | as the audit (pin passes) | AGREE |
| audit_js_query_selector_all_iteration | qsa:3\|arr:a:b:c\|forof:3\|static:3\|live:2\|spread:2 | qsa:3\|arr:a:b:c\|forof:3\|static:3\|live:2\|spread:2 | as the audit (pin passes) | AGREE |
| audit_js_dom_convenience_methods | U:S:STRONG:EM:SPAN:I\|true:true | U:S:STRONG:EM:SPAN:I\|true:true | as the audit (pin passes) | AGREE |
| audit_js_hidden_inner_text | `0\|tH\|t` | 0\|tH\|t | 0\|tH\|tH | AGREE (flipped to a passing pin by SR1263 after this measurement; the pin re-measured in Chromium 158 on the merged tree: passes) |
| audit_js_modern_syntax | \|d\|2\|s\|true\|3\|true\|a+b+c\|5\|18446744073709551616\|3\|1\|..x | \|d\|2\|s\|true\|3\|true\|a+b+c\|5\|18446744073709551616\|3\|1\|..x | as the audit (pin passes) | AGREE |
| audit_js_for_await_async_generator | fa:3 | fa:3 | as the audit (pin passes) | AGREE |
| audit_js_promise_combinators_abort_timeout | as:fulfilled\|rejected,any:2,race:1,to:TimeoutError | as:fulfilled\|rejected,any:2,race:1,to:TimeoutError | as the audit (pin passes) | AGREE |
| audit_js_window_scroll_event | scroll:100 ; scroll:100 | scroll:100 ; scroll:100 | as the audit (pin passes) | AGREE |
| audit_js_json_and_dates | {"d":"1970-01-01T00:00:00.000Z"}\|20\|2020-02-29T00:00:00.000Z\|{"n":null}\|[null] | {"d":"1970-01-01T00:00:00.000Z"}\|20\|2020-02-29T00:00:00.000Z\|{"n":null}\|[null] | as the audit (pin passes) | AGREE |

## audit_api_ (151 tests)

| test | audit said | Chromium 158 | engine | verdict |
|---|---|---|---|---|
| audit_api_fetch_text | `txt:hello`. | txt:hello | as the audit (pin passes) | AGREE |
| audit_api_fetch_blob | `blob:5:text/plain`. | blob:5:text/plain | as the audit (pin passes) | AGREE |
| audit_api_fetch_array_buffer | `ab:5:true`. | ab:5:true | as the audit (pin passes) | AGREE |
| audit_api_fetch_status_text | `418:I'm a teapot:false`. | 418:I'm a teapot:false | as the audit (pin passes) | AGREE |
| audit_api_fetch_headers_get | `h:r1:application/json`. | h:r1:application/json | as the audit (pin passes) | AGREE |
| audit_api_fetch_headers_iteration | `it:true:true:true`. | it:true:true:true | as the audit (pin passes) | AGREE |
| audit_api_fetch_post_json | `post:POST:application/json:{"a":1}`. | post:POST:application/json:{"a":1} | as the audit (pin passes) | AGREE |
| audit_api_fetch_form_data_body | `fd:true:true`. | fd:true:true | as the audit (pin passes) | AGREE |
| audit_api_fetch_url_search_params_body | `usp:application/x-www-form-urlencoded;charset=UTF-8:a=1&b=x+y`. | usp:application/x-www-form-urlencoded;charset=UTF-8:a=1&b=x+y | as the audit (pin passes) | AGREE |
| audit_api_fetch_redirect_follow | `rd:true:true:200`. | rd:true:true:200 | as the audit (pin passes) | AGREE |
| audit_api_fetch_network_failure_type_error | `nf:TypeError:true`. | nf:TypeError:true | as the audit (pin passes) | AGREE |
| audit_api_fetch_network_failure_message | `msg:Failed to fetch`. | msg:Failed to fetch | as the audit (pin passes) | AGREE |
| audit_api_fetch_abort_signal_state | `true:AbortError:true`. | true:AbortError:true | as the audit (pin passes) | AGREE |
| audit_api_fetch_abort_signal_timeout | `to:TimeoutError`. | to:TimeoutError | as the audit (pin passes) | AGREE |
| audit_api_fetch_init_options_accepted | `opt:true`. | opt:true | as the audit (pin passes) | AGREE |
| audit_api_request_constructor | `POST:true:v`. | POST:true:v | as the audit (pin passes) | AGREE |
| audit_api_request_clone | `true:PUT`. | true:PUT | as the audit (pin passes) | AGREE |
| audit_api_response_constructor | `resp:201:true:v:1`. | resp:201:true:v:1 | as the audit (pin passes) | AGREE |
| audit_api_response_json_static | `rj:application/json:2`. | rj:application/json:2 | as the audit (pin passes) | AGREE |
| audit_api_headers_constructor_ops | `1, 2\|false\|3`. | 1, 2\|false\|3 | as the audit (pin passes) | AGREE |
| audit_api_fetch_response_clone | `cl:hello:hello`. | cl:hello:hello | as the audit (pin passes) | AGREE |
| audit_api_fetch_body_used_twice | `used:true,second:TypeError`. | used:true,second:TypeError | as the audit (pin passes) | AGREE |
| audit_api_fetch_body_reader_chunks | `rd:true:aaabbbccc`. | rd:true:aaabbbccc | as the audit (pin passes) | AGREE |
| audit_api_request_stream_body_duplex | `up:true`. | up:true | as the audit (pin passes) | AGREE |
| audit_api_request_stream_body_needs_duplex_known_defect | `throw:TypeError` | throw:TypeError | constructed | AGREE |
| audit_api_xhr_ready_state_sequence | `rs:1234`. | rs:1234 | as the audit (pin passes) | AGREE |
| audit_api_xhr_event_order | `ev:loadstart,progress,load,loadend` (the NUMBER of progress events is left open: XHR §3.6.9 fires one per chunk at most every 50 ms plus on | ev:loadstart,progress,load,loadend | as the audit (pin passes) | AGREE |
| audit_api_xhr_response_text | `rt::hello`. | rt::hello | as the audit (pin passes) | AGREE |
| audit_api_xhr_array_buffer | `xab:true:5`. | xab:true:5 | as the audit (pin passes) | AGREE |
| audit_api_xhr_blob | `xb:true:5:text/plain`. | xb:true:5:text/plain | as the audit (pin passes) | AGREE |
| audit_api_xhr_document | `xd:true:doc`. | xd:true:doc | as the audit (pin passes) | AGREE |
| audit_api_xhr_set_request_header | `srh:v`. | srh:v | as the audit (pin passes) | AGREE |
| audit_api_xhr_get_response_header | `gr:r1:true`. | gr:r1:true | as the audit (pin passes) | AGREE |
| audit_api_xhr_abort | `abort:4:0,after:0`. | abort:4:0,after:0 | as the audit (pin passes) | AGREE |
| audit_api_xhr_timeout | `to:4`. | to:4 | as the audit (pin passes) | AGREE |
| audit_api_xhr_upload_present | `true:function`. | true:function | as the audit (pin passes) | AGREE |
| audit_api_xhr_form_data_post | `xfd:POST:true`. | xfd:POST:true | as the audit (pin passes) | AGREE |
| audit_api_cors_simple_get_allowed_known_defect | `cors:cors:true` | cors:cors:true | rej:TypeError | AGREE |
| audit_api_cors_missing_header_rejects | `nocors:TypeError`. (Today the refusal comes at the preflight AETHER-CORS-PSEUDO-HEADER-PREFLIGHT forces, not at the response check; the pag | nocors:TypeError | as the audit (pin passes) | AGREE |
| audit_api_cors_preflight_allowed_known_defect | `pf:v` | pf:v | rej:TypeError | AGREE |
| audit_api_cors_preflight_refused | `pfno:TypeError`. (Today it would reject for `:cache-mode` alone: AETHER-CORS-PSEUDO-HEADER-PREFLIGHT.) | pfno:TypeError | as the audit (pin passes) | AGREE |
| audit_api_cors_no_cors_opaque | `nc:opaque:0`. | nc:opaque:0 | as the audit (pin passes) | AGREE |
| audit_api_websocket_open_echo_text | `open:1:,msg:hi`. | open:1:,msg:hi | as the audit (pin passes) | AGREE |
| audit_api_websocket_binary_array_buffer | `bin:true:3:2`. | bin:true:3:2 | as the audit (pin passes) | AGREE |
| audit_api_websocket_binary_blob_default | `bt:blob:true:3`. | bt:blob:true:3 | as the audit (pin passes) | AGREE |
| audit_api_websocket_close_code | `close:4000:bye:true`. | close:4000:bye:true | as the audit (pin passes) | AGREE |
| audit_api_event_source_message | `sse:hi:1`. | sse:hi:1 | as the audit (pin passes) | AGREE |
| audit_api_send_beacon_true | `true`. | true | as the audit (pin passes) | AGREE |
| audit_api_local_storage_length_key_clear | `2:a,b:null\|0`. | 2:a,b:null\|0 | as the audit (pin passes) | AGREE |
| audit_api_local_storage_string_coercion | `string:1\|[object Object]\|q`. | string:1\|[object Object]\|q | as the audit (pin passes) | AGREE |
| audit_api_local_storage_one_megabyte | `1048576`. | 1048576 | as the audit (pin passes) | AGREE |
| audit_api_session_storage_length_clear | `2:0`. | 2:0 | as the audit (pin passes) | AGREE |
| audit_api_cookie_max_age_delete | `true:false`. | true:false | as the audit (pin passes) | AGREE |
| audit_api_cookie_expires_delete | `true:false`. | true:false | as the audit (pin passes) | AGREE |
| audit_api_cookie_same_site_accepted | `true:true`. | true:true | as the audit (pin passes) | AGREE |
| audit_api_cookie_join_separator | `true`. | true | as the audit (pin passes) | AGREE |
| audit_api_cookie_http_only | `dc:true:false,sent:true`. | dc:true:false,sent:true | as the audit (pin passes) | AGREE |
| audit_api_idb_open_upgrade | `up:0:1,ok:true`. | up:0:1,ok:true | as the audit (pin passes) | AGREE |
| audit_api_idb_put_get | `get:5`. | get:5 | as the audit (pin passes) | AGREE |
| audit_api_idb_cursor | `cur:a,b,c`. | cur:a,b,c | as the audit (pin passes) | AGREE |
| audit_api_idb_index | `idx:1`. | idx:1 | as the audit (pin passes) | AGREE |
| audit_api_idb_delete_database | `del,re:0`. | del,re:0 | as the audit (pin passes) | AGREE |
| audit_api_cache_put_match | `cache:true:x`. | cache:true:x | as the audit (pin passes) | AGREE |
| audit_api_service_worker_controller_null | `null`. | null | as the audit (pin passes) | AGREE |
| audit_api_storage_estimate | `est:number:true`. | est:number:true | as the audit (pin passes) | AGREE |
| audit_api_history_push_state_path | `/a/b\|?x=1\|https://example.com/a/b?x=1`. | /a/b\|?x=1\|https://example.com/a/b?x=1 | as the audit (pin passes) | AGREE |
| audit_api_history_push_state_cross_origin | `throw:SecurityError`. | throw:SecurityError | as the audit (pin passes) | AGREE |
| audit_api_history_back_forward | `pop:1,pop:2`. | pop:1,pop:2 | as the audit (pin passes) | AGREE |
| audit_api_hashchange_old_url | `old:https://example.com/`. | old:https://example.com/ | as the audit (pin passes) | AGREE |
| audit_api_location_assign_staged | navigates to `https://example.com/next`. | {"Some":"https://example.com/next"} | as the audit (pin passes) | AGREE |
| audit_api_location_replace_staged | navigates to `https://example.com/r`. | {"Some":"https://example.com/r"} | as the audit (pin passes) | AGREE |
| audit_api_location_reload_staged | reloads `https://example.com/`. | {"Some":"https://example.com/"} | as the audit (pin passes) | AGREE |
| audit_api_location_parts | `https://example.com\|example.com\|https:\|/p\|?q=1\|#h`. | origin/host/protocol of the loopback page (http://127.0.0.1:<port>); /p ?q=1 #h agree | as the audit (pin passes) | NOT-COMPARABLE: the engine page is https://example.com/, the oracle page is loopback |
| audit_api_url_relative_resolution | `https://a.test/x/c\|https://b.test/p`. | https://a.test/x/c\|https://b.test/p | as the audit (pin passes) | AGREE |
| audit_api_url_search_params_updates_href | `https://a.test/p?y=2+3`. | https://a.test/p?y=2+3 | as the audit (pin passes) | AGREE |
| audit_api_url_search_params_sort_iterate | `a=1&a=0&b=2\|3`. | a=1&a=0&b=2\|3 | as the audit (pin passes) | AGREE |
| audit_api_url_special_characters | `k=a%26b%3Dc%2Bd+%C3%A9\|/a%20b`. | k=a%26b%3Dc%2Bd+%C3%A9\|/a%20b | as the audit (pin passes) | AGREE |
| audit_api_url_can_parse | `false:true:true`. | false:true:true | as the audit (pin passes) | AGREE |
| audit_api_history_scroll_restoration_known_defect | `auto:manual` | auto:manual | auto:auto | AGREE |
| audit_api_navigation_api_present | `object:https://example.com/`. | object:https://example.com/ | as the audit (pin passes) | AGREE |
| audit_api_timer_nested_clamp | `clamp:true`. | clamp:true | as the audit (pin passes) | AGREE |
| audit_api_timer_interval_cadence | `iv:true`. | iv:true | as the audit (pin passes) | AGREE |
| audit_api_raf_timestamp_increasing | `raf:true:true:number`. | raf:true:true:number | as the audit (pin passes) | AGREE |
| audit_api_idle_callback_timeout_cancel | `idle:boolean`. | idle:boolean | as the audit (pin passes) | AGREE |
| audit_api_scheduler_post_task | `pt:7`. | pt:7 | as the audit (pin passes) | AGREE |
| audit_api_performance_time_origin | `true`. | true | as the audit (pin passes) | AGREE |
| audit_api_performance_navigation_entry | `1:navigate`. | 1:navigate | as the audit (pin passes) | AGREE |
| audit_api_performance_resource_entry | `res:1:fetch`. | res:1:fetch | as the audit (pin passes) | AGREE |
| audit_api_performance_observer_mark | `po:auditapi_m`. | po:auditapi_m | as the audit (pin passes) | AGREE |
| audit_api_intersection_root_element | `io:true:100`. | io:true:100 | as the audit (pin passes) | AGREE |
| audit_api_intersection_disconnect | `end`. | end | as the audit (pin passes) | AGREE |
| audit_api_intersection_ratio_half | `r:0.5`. | r:0.5 | as the audit (pin passes) | AGREE |
| audit_api_intersection_entry_fields | `f:true:20:true:400`. | f:true:20:true:400 | as the audit (pin passes) | AGREE |
| audit_api_resize_observer_box_sizes | `ro:100:130:100:10`. | ro:100:130:100:10 | as the audit (pin passes) | AGREE |
| audit_api_resize_observer_unobserve | `ro,end`. | ro,end | as the audit (pin passes) | AGREE |
| audit_api_mutation_attribute_old_value | `mo:class:a`. | mo:class:a | as the audit (pin passes) | AGREE |
| audit_api_mutation_character_data_old_value | `cd:x:y`. | cd:x:y | as the audit (pin passes) | AGREE |
| audit_api_mutation_take_records | `tr:1:childList,end`. | tr:1:childList,end | as the audit (pin passes) | AGREE |
| audit_api_mutation_attribute_filter | `af:1:data-a`. | af:1:data-a | as the audit (pin passes) | AGREE |
| audit_api_mutation_disconnect | `end`. | end | as the audit (pin passes) | AGREE |
| audit_api_structured_clone_set_cycle | `true:2:true:true`. | true:2:true:true | as the audit (pin passes) | AGREE |
| audit_api_structured_clone_function_throws | `DataCloneError`. | DataCloneError | as the audit (pin passes) | AGREE |
| audit_api_text_decoder_streaming | `\|233`. | \|233 | as the audit (pin passes) | AGREE |
| audit_api_text_decoder_fatal | `TypeError`. | TypeError | as the audit (pin passes) | AGREE |
| audit_api_text_decoder_labels | `utf-8\|windows-1252\|hi`. | utf-8\|windows-1252\|hi | as the audit (pin passes) | AGREE |
| audit_api_atob_invalid | `InvalidCharacterError`. | InvalidCharacterError | as the audit (pin passes) | AGREE |
| audit_api_btoa_non_latin1 | `InvalidCharacterError`. | InvalidCharacterError | as the audit (pin passes) | AGREE |
| audit_api_blob_size_type_slice | `5:text/plain:2:2`. | 5:text/plain:2:2 | as the audit (pin passes) | AGREE |
| audit_api_blob_array_buffer_stream | `ab:5,st:true:5`. | ab:5,st:true:5 | as the audit (pin passes) | AGREE |
| audit_api_file_constructor | `n.txt:42:true:1`. | n.txt:42:true:1 | as the audit (pin passes) | AGREE |
| audit_api_file_reader_data_url | `du:data:text/plain;base64,aGk=`. | du:data:text/plain;base64,aGk= | as the audit (pin passes) | AGREE |
| audit_api_file_reader_array_buffer_events | `ev:loadstart,progress,load,loadend:2`. | ev:loadstart,progress,load,loadend:2 | as the audit (pin passes) | AGREE |
| audit_api_object_url_fetch_revoke | `ou:ob,after:TypeError`. | ou:ob,after:TypeError | as the audit (pin passes) | AGREE |
| audit_api_subtle_digest_sha256 | the hex below. | d:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad | as the audit (pin passes) | AGREE |
| audit_api_get_random_values_quota | `QuotaExceededError`. | QuotaExceededError | as the audit (pin passes) | AGREE |
| audit_api_compression_stream_round_trip_known_defect | `cs:hello` | cs:hello | throw:ReferenceError: CompressionStream is not defined | AGREE |
| audit_api_post_message_self | `sync,pm:1:true:https://example.com:true`. | sync,pm:1:true:https://example.com:true | as the audit (pin passes) | AGREE |
| audit_api_post_message_target_origin_mismatch | `m:y`. | m:y ; m:y | as the audit (pin passes) | AGREE |
| audit_api_message_channel_ports | `mc:p:true`. | mc:p:true | as the audit (pin passes) | AGREE |
| audit_api_message_channel_transfer | `det:0,got:8`. | det:0,got:8 | as the audit (pin passes) | AGREE |
| audit_api_broadcast_channel_pair | `bc:z,end`. | bc:z,end | as the audit (pin passes) | AGREE |
| audit_api_worker_import_scripts | `w:5`. | w:5 | as the audit (pin passes) | AGREE |
| audit_api_worker_error_event | `we:true`. | we:true | as the audit (pin passes) | AGREE |
| audit_api_worker_terminate | `n:1`. | n:1 | as the audit (pin passes) | AGREE |
| audit_api_shared_worker_present | `function`. | function | as the audit (pin passes) | AGREE |
| audit_api_event_target_constructor | `true:1`. | true:1 | as the audit (pin passes) | AGREE |
| audit_api_listener_signal_option | `1`. | 1 | as the audit (pin passes) | AGREE |
| audit_api_stop_immediate_propagation | `a`. | a | as the audit (pin passes) | AGREE |
| audit_api_composed_path_light | `6:SPAN:true`. | 6:SPAN:true | as the audit (pin passes) | AGREE |
| audit_api_lifecycle_visibility | `true\|true\|true\|visible\|false`. | true\|true\|true\|visible\|false | as the audit (pin passes) | AGREE |
| audit_api_current_script | `cs:cs,t:null`. | cs:cs,t:null | as the audit (pin passes) | AGREE |
| audit_api_module_top_level_await | `m1,m2`. | m1,m2 | as the audit (pin passes) | AGREE |
| audit_api_inline_module_meta_url_known_defect | `mu:https://example.com/` | mu:https://example.com/ | mu:https://example.com/#inline-module-1 | AGREE |
| audit_api_intl_plural_rules | `one\|other\|two\|few\|other`. | one\|other\|two\|few\|other | as the audit (pin passes) | AGREE |
| audit_api_intl_collator | `a,a2,a10,b,C`. | a,a2,a10,b,C | as the audit (pin passes) | AGREE |
| audit_api_intl_relative_time_format | `1 day ago\|yesterday\|in 2 hours`. | 1 day ago\|yesterday\|in 2 hours | as the audit (pin passes) | AGREE |
| audit_api_intl_list_format | `a, b, and c\|a or b`. | a, b, and c\|a or b | as the audit (pin passes) | AGREE |
| audit_api_date_to_locale_string | `1/2/2020, 3:04:05 AM`. | 1/2/2020, 3:04:05 AM | as the audit (pin passes) | AGREE |
| audit_api_date_timezone_offset | `true`. | true | as the audit (pin passes) | AGREE |
| audit_api_hardware_concurrency | `true`. | true | as the audit (pin passes) | AGREE |
| audit_api_permissions_query_known_defect | `perm:true` | perm:true | throw:TypeError: Cannot read properties of undefined (reading 'query') | AGREE |
| audit_api_match_media_reduced_motion | `false:true:(prefers-color-scheme: dark)`. | false:true:(prefers-color-scheme: dark) | as the audit (pin passes) | AGREE |
| audit_api_window_metrics | `400\|300\|1\|true\|true\|true\|400`. | 400\|300\|1\|true\|true\|true\|400 | as the audit (pin passes) | AGREE |
| audit_api_console_methods | `ok`. | ok | as the audit (pin passes) | AGREE |
| audit_api_notification_permission_known_defect | `function:default` | function:denied | throw:ReferenceError: Notification is not defined | NOT-COMPARABLE: headless Chromium answers denied where a profile answers default (stated); in-flight SR1283, not edited here |
| audit_api_geolocation_present_known_defect | `true:function` | true:function | throw:TypeError: Cannot read properties of undefined (reading 'getCurrentPosition') | AGREE |
| audit_api_request_fullscreen_rejects | `fs:TypeError`. | fs:TypeError | as the audit (pin passes) | AGREE |
| audit_api_navigator_share_check | `true:true`. | true:true | as the audit (pin passes) | AGREE |
| audit_api_fonts_ready | `fr:true:loaded`. | fr:true:loaded | as the audit (pin passes) | AGREE |
| audit_api_report_error | `re:rx:true,after`. | re:rx:true,after | as the audit (pin passes) | AGREE |
| audit_api_window_onerror_arguments | `oe:5:true:number`. | oe:5:true:number | as the audit (pin passes) | AGREE |
