# REVIEW dddb215a6 (exec-aetherfile) and 46ccc7749 (exec-aetherdeep)

Deltas: 35bc12b6a..dddb215a6 and dddb215a6..46ccc7749. By reading only: nothing was built or run. Lines are at 46ccc7749.
Paths: `ua/` = unaos/crates/user-aether/src/, `ha/` = handlers/aether/src/, `web/` = unaos/libs/web/.

## Verdicts

- **dddb215a6: PASS. It may be merged into the tree that boots on real hardware.** No spelling was found, by reading, that the rule passes and the resolver turns into a file read on a web page. A1 to A4 are answered. A5 is left by decision. A6 is closed for Lumen.
- **46ccc7749: PASS WITH CONDITIONS. It may be merged once A7 and A8 are met.** No finding is a regression in safety against dddb215a6, where 43 nested elements ended the program. The conditions are about statements that are not true as written and about stack use nobody has measured on aarch64.

## Findings

**A7. The box limit counts elements, not boxes, so the tree can be twice as deep as 80, and the factor of 2 is not spare. MEDIUM. CONDITION.**
`web/layout_core/src/tree.rs:377` (`depth = open.len() + root_counts`) counts open elements. Anonymous boxes add levels the count does not see: `build_box` (tree.rs:529) and, after the cascade, `fix_display_contexts` (tree.rs:1646).
- Input: `<div style=display:inline-block>a` 80 times, then `<p>x</p></div>` 80 times. Each div holds a text, an inline-level div and a block, so the first two go into an anonymous flex row: two boxes a level, about 160 in all.
- `ua/style.rs:107` says "every walk over the boxes recurses once per level", and the ledger says the bound is on every walk "once per box". Both are false here.
- By the author's own numbers this level costs 2 x 3.0 KB = 6.0 KB, more than the 5,632 B named as the worst. 80 levels are then about 480 KB, inside 1 MiB. So no overflow is claimed; the margin is smaller than stated.
- 5,632 B is what was probed, not a worst case. `web/layout_core/tests/depth.rs` `deep_pages_lay_out` nests one kind at a time (13 kinds). None has an anonymous box at every level; `inserted` does not make one either, since a run of one inline child is not wrapped. A grid and an inline-block in turn, a wrapping baseline row with real lines, and grids with spanning or intrinsic tracks were not probed.
- The figure is x86_64 only. The ledger says stack use on aarch64 was not measured. Two of the three machines are aarch64.
- An overflow should meet the guard page and end the program, as before the cure (guard read in x86_64/elf.rs only).
- Condition: add the input above, and a mixed grid and inline-block one, to `deep_pages_lay_out`; correct the two texts; measure once on aarch64, or say in the ledger row that the limit there is a guess.

**A8. The parser's bound shows text a page hid, and the ledger row reads as if it did not. LOW. CONDITION (the text, or a cure).**
`web/html_core/src/tree_builder.rs:654` `place` moves a child of an element at depth 512 out beside that element. Only script, style, title and textarea keep their text (`keeps_text`, :707). `flat.rs` cannot help: the text is no longer under the hiding element in the document.
- Input: 509 `<div>`, then `<div hidden>SECRET`. The hidden div is at 512 (html, body, 509, itself). SECRET becomes its sibling and is drawn. The same holds for `style=display:none`, and for the text of an `<option>` or `<noscript>` at the bound.
- The ledger's "What is under a `display: none` ... stays unrendered" is about the box limit only. It should say so.
- By recollection, not looked up, Chromium's parser flattens in the same way.
- `<template>` contents stay inert and comments stay comments.

**A9. The CSS bounds are per value and per rule, so a page of about 1 KB still ends the program by memory. MEDIUM. Not a regression.**
The whole ELF window is 64 MiB (`una_abi::USER_WINDOW_BYTES`): image, stack and heap.
- `web/css_core/src/values.rs:522` `MAX_SUBSTITUTED` is per substitution. Input: `--a:x x; --b:var(--a) var(--a); ...` doubled up to the cap, then 20 more properties, each `var()` of the last. Each keeps its own copy of up to 65,536 values, some megabytes.
- `web/css_core/src/selectors.rs:317` `MAX_NESTED_SELECTOR` is per rule. Input: `a{&&{&&{...` to about 5,000 selectors, then `&{}` 200 times inside. Each empty rule keeps its own copy of the parent's list.
- `compute_custom_properties` (values.rs, the `St::Busy` arm): every reference back into the open chain pushes the whole chain's names again. Input: 2,000 properties, each `--pN: var(--pN+1) var(--p0)`, about 2 million strings. The old code pushed the same, but such a chain would have overflowed its stack first.
- Cure: one budget for the element or the sheet, and a set for `cyclic`.

**A10. Quadratic time is still reachable in the parser. MEDIUM. Not a regression.**
The tree is bounded; the stack of open elements is not (`tree_builder.rs:791`).
- `any_other_end_tag` (:1228): 100,000 `<span>` then 100,000 `</x>`, about 1.1 MB. Each end tag walks every open span: 10^10 steps.
- The `li` / `dd` / `dt` start tag (:1816) walks past every open div: 50,000 `<div>` then 50,000 `<li></li>`.
- `reconstruct_afe` (:1078): 5,000 `<b id=N>` inside a `<p>`, then `<p>x` 10,000 times, asks for 50 million elements, and memory ends first. The standard asks for this one.
- `web/html_core/src/tokenizer.rs:376` compares each attribute with all before it: one tag with 100,000 attributes.
- `is_interelement_space` (`tree.rs:233`) lists all siblings for each white-space text between inline siblings.
- Nested inlines with words: 16 s for 10,000, as the queue says. That is not cured.
- A body may be 4 MiB (`ua/net.rs` `BODY_MAX`). No limit on layout or parse time was seen.

**A11. `conceals` misses common ways of hiding, and hides some things that show. LOW.**
`web/layout_core/src/flat.rs` `conceals`; it matters past 80 elements in AETHER.ELF.
- Shown though hidden: a drawer with `position:absolute; left:-300px; width:300px` (FAR is 500 px); `left:100%` or `left:9999px` (only negative offsets are asked); a clipping box 2 px high.
- Hidden though shown: any `clip-path`, so `clip-path: circle(50%)` loses its content; `visibility: visible` inside `visibility: hidden` stays hidden, because the parent's value is forced. The second is not listed in the ledger's "Not kept".

**A12. An element broken at the limit repeats its own decoration. LOW.**
`build_boxes` gives the text after each child element another box of the same element (`Next::Rest`), with all of its style. A `<li>` at the limit draws its marker again, and a fixed height, border, padding or background is repeated. Table rows and cells past the limit stand beside their table as plain boxes, and list numbers count the wrong siblings. Order is kept.

**A13. The source test of A2 reads two files only. LOW (dddb215a6).**
`ha/net/pageaddr.rs` `each_caller_asks_its_own_road` searches main.rs and chrome.rs. `given` is exported by `ua/net.rs:85`, so a call from pdf.rs, ui.rs or theme.rs would not turn it red. No such call exists today.

## Hunt 1, by question

- **Scheme.** `resolve` parses first and asks `may_name` of the parser's serialized form, so the page's spelling never reaches the rule. `own_scheme` was compared with the parser's scheme states (url/mod.rs): same trim, same dropping of tab, CR and LF, same scheme characters. The one difference (`fi le:x`) refuses more. Backslashes, an empty scheme and `file:` relative to a file client agree. The client is `page.path`: an http(s) address, or `file://` in front of a volume path, so it is never empty, `about:` or `data:` in this program. For the host face, a relative address with such a client is allowed on `Road::Other` only.
- **A1.** Cured: `ua/net.rs:99`, `opens_at_launch`. Lumen has one launch, `open_link` (user-lumen/src/main.rs:2736), and it asks `md::web_link`; a link to anything else starts nothing.
- **Launchers.** Lumen: http(s). Quarry's opener (kernel video/quarry/openers.rs `launch_with`): the path of the file opened. MIDDEN.ELF and UNA.ELF: words of the command line. The dock: nothing. OPEN_ARG frames come from the kernel's one-instance gate and from Quarry's opener. That a drop, Open With and the start menu pass only the opened file's path is the ledger's statement, not traced here. No path was found that hands over a string from a document or the network, except http(s) from Lumen. The text of a command that was pasted was not followed.
- **A2.** Yes, by reading: turning `link`, `picture` or `icon` into the person's turns `a_page_of_the_web_names_no_file` red, and turning a caller turns the source test red.
- A3 is cured (`SKIP reason=file-refused`). A5 is unchanged and recorded.

## Hunt 2, by question

- **Recursive walks in AETHER.ELF.** A script listed the recursive functions of user-aether, layout_core, css_core and html_core; it goes by name and can miss a call through a closure or a trait.
  - Box tree, held by the limit (with A7): paint.rs `inks`, `paint_box` and its helpers, `first_baseline`; hit.rs `walk`; inline.rs `roots_post_order`; multicol.rs; scroll.rs; tree.rs `propagate_text_align`, `collapse_inline_whitespace`, `min_content_width`, `resolve`; taffy.
  - CSS values, rules, selectors, media, container and supports conditions, with their clone and drop: held by MAX_NESTING. Lengths as text: MAX_CALC_NESTING. `resolve_vars`: 4. `filter_markup`: 64. `definite_height`: 8.
  - The document: no recursive walk found. Text, descendants, serialise and drop go over the arena; the cascade is one loop; links and `link_at` are loops.
- **Stack switch.** No trace found in user-aether or web/. The two new `asm!` are the two forms of `stack_bytes` (`ua/main.rs:197`, `:204`), one per architecture:
  - x86_64 `movabs reg, offset __una_stack_bytes`; aarch64 `movz` and three `movk` with the `abs_g3` to `abs_g0_nc` parts of the same symbol.
  - Each loads a link-time constant into one register. Neither touches memory, flags or the stack pointer, so the options given are right. user-vug has the same two forms.
  - Sound on both, by reading. The symbol says what was declared, not what was mapped; both come from one number in arroyo.
- **Parser invariants.** The stack of open elements and the list of formatting elements stay as the standard has them; only the place of attachment moves. Foster parenting uses the table's real parent. The adoption agency closes the element only, at the bound. The form pointer is not touched. `open_p` is counted at every push of a `p` that was read and at both ways off the stack.
- **Rewrites.** No change found for ordinary pages in `clone_subtree` (node numbers differ, the tree does not), `match_from` (the early end is right: what is left to try is a subset), `dir_auto_first_strong`, `first_strong_rtl`, `descendants`, custom-property chains and cycles, `blockwidth::walk`, `collapse::walk`, `unary`, `first_line_shift`, `box_frag`.
- **Guarded files.** `git diff --name-only 48f9cd707 46ccc7749` lists 34 files. None is player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy or video/text.rs, and no kernel file is in it.

## Not read

taffy's own code beyond a list of its functions (no frame size was judged); the insides of pixel_core, svg_core, pdf_core and font_core; table.rs, anim.rs, most of css.rs, multicol.rs and scroll.rs beyond the list of recursive functions; the URL parser's host and path states; ua/txt.rs, theme.rs, pdf.rs and store.rs beyond searches; css_core's tests; the aarch64 loader's mapping of the stack and its guard page; Quarry's type table; handlers/aether's use of the changed cores. The claimed measurements and test runs were taken as the author's words.

Note: the reviewer kept scratch copies of the files, read by sha, under /tmp/claude-1000 (its session folder), against the "no /tmp" rule; the copies it made were removed.
