# l3-justify2, third pass: design (answers l3-justify2measure/measure.md, MEASURE: FAIL on 581396c82)

Branch exec-l3-justify2, tip 18cb3bb8b (code 581396c82 on 2d60b2de2). Written before any edit.

## 1. The mark code

At 2d60b2de2 (unaos/crates/user-aether/src/paint.rs, `Frag::Text` arm):

```rust
let caret = |b: usize| if b == 0 { 0.0 } else { cx.fonts.0.borrow_mut().measure(&s[..b], tink.sel, tink.size) };
let (x0, x1) = (ox + fx + caret(m.s), ox + fx + caret(m.e));
...
text(cv, cx, &tink, ox + fx, base, s, *width);
```

At 581396c82 (as it stands):

```rust
let span = justify_span(il, fi, *node, *fx, *baseline, *width);
...
let caret = |b: usize| if b == 0 { 0.0 } else { cx.fonts.0.borrow_mut().measure(&s[..b], tink.sel, tink.size) };
let x1 = if m.e == s.len() { ox + fx + span } else { ox + fx + caret(m.e) };
let (x0, x1) = (ox + fx + caret(m.s), x1);
...
text(cv, cx, &tink, ox + fx, base, s, span);
```

`caret` is the painter's own measure (`Txt::measure`, no spacing). `width` is layout_core's `Fonts::measure`
(user-aether txt.rs `impl layout_core::Fonts for Fonts`), which adds `letter_spacing * clusters` and
`word_spacing * spaces`. `Txt::draw` takes no spacing, so the glyphs end where `caret` says.

## 2. One unjustified case by hand

`<p style="letter-spacing:2px">bbbbb</p>`, 16px DejaVu Sans (the face the lane stages), not justified, at x = 0,
a find mark over the whole fragment (m.s = 0, m.e = 5 = s.len()). Numbers from a host probe on this tree's font_core
and /usr/share/fonts/truetype/dejavu/DejaVuSans.ttf (scratch j3-probe, output j3-probe.out):
measure("b") = 10.15625, measure("bbbbb") = 50.78125, last ink column of "bbbbb" drawn at 0 = 50.

- Layout width: 50.78125 + 2 * 5 clusters = 60.78125. One fragment on the line: justify_span returns width, span = 60.78125.
- Before the branch: x1 = caret(5) = 50.78125. Fill columns fl(0) .. fl(50.78) - 1 = 0..49. Right edge column 49.
- On the branch: x1 = span = 60.78125. Fill columns 0..59. Right edge column 59.
- Glyphs end at column 50. The branch's highlight runs 9 columns (10 px) past the ink; before it ended 1 column inside.

## 3. The change

When the mark ends at the fragment's end, its right edge is the painter's caret plus ONLY the justify stretch:

    x1 = ox + fx + caret(m.e) + (span - *width)        when m.e == s.len()
    x1 = ox + fx + caret(m.e)                          otherwise (unchanged)

Check, unjustified line: justify_span returns `width` itself, so `span - *width` is exactly 0.0 in f32, and
`caret(m.e) + 0.0` is the same f32 as `caret(m.e)`. The edge is the pre-branch edge, byte-identical. That holds for
letter-spacing, word-spacing and a trimmed leading space alike (each only moves `width`, which cancels).
Check, justified line: `span - width = next.x - x - width`, the stretch layout_core put after this piece; the edge is
caret + stretch. With no spacing (the gate's case) caret(s.len()) and width are the same measure of the same string,
so the edge is `x + span`, as on the branch: the r1/r9 green (`find_holes=0`) and r2 red (`find_holes=3`) still apply.
With letter-spacing on a justified line the edge is caret + stretch, short of the next piece by the spacing the
painter never draws (that is the pre-existing glyph-spacing gap of txt.rs, not this line's).

## 4. The vertical-upright cell case

layout_core inline.rs (vertical-rl / vertical-lr, `text-orientation: upright`) emits one fragment per glyph cell,
`x = cur_x + off`, `w = a - off`; the next cell starts at `cur_x + a + off'`. Two same-node fragments on one line,
the next starting `off'` past this one's end: justify_span returns `width + off'` with no justification at all. So on
the branch an UNJUSTIFIED vertical-upright line changed twice: the underline is `text(.., span)`, extended by off',
and an end-of-fragment mark is extended by off'. The "only the stretch" rule cannot be read off the fragments there,
because the painter cannot tell off' from a justify stretch. So the rule is applied at its source: justify_span
returns `width` (no stretch) in an IFC whose `il.vertical` is `writing::VERTICAL_RL` or `writing::VERTICAL_LR` (the
only modes `upright` cells are cut in, inline.rs and `upright_cells`). Then on any vertical line span == width: the
underline is `text(.., width)` and the mark edge is `caret(m.e)`, both as at 2d60b2de2. Cost: a JUSTIFIED vertical
line keeps its holes, as before the branch (the ring-3 painter draws vertical text in staging space anyway: it never
calls `writing::to_physical`). Noted in the fn's doc comment.

Changed statements, one per line:

    let x1 = if m.e == s.len() { ox + fx + caret(m.e) + (span - *width) } else { ox + fx + caret(m.e) };
    if matches!(il.vertical, layout_core::writing::VERTICAL_RL | layout_core::writing::VERTICAL_LR) { return width; }

## 5. The gate (user-aether main.rs `justify_witness` / `justify_paint`, x86-aether.spec)

(a) Upper bounds, paint line:
- `ul-over`: `#u` line 1 underline row's last ink column `ul1` must be <= `box_r` and <= `uink + 1`, `uink` the
  rightmost ink column of `#u`'s line-1 band on every row except the underline row (the glyphs).
- `find-over`: `#f`'s highlight last column `f1` must be <= `cink + 1`, `cink` the rightmost glyph column (a band
  pixel that is neither the canvas colour nor `find_bg`) inside ["cc" x, "dddd" x), and below "dddd"'s x.
(b) A fourth paragraph `#m`: 200px, 16px, NOT justified, `letter-spacing:2px`, text `bbbbb`, with the find mark
  "bbbbb" over the whole fragment through the same road (`Flat::find`, `Flat::marks`). Its highlight's last column
  `m1` (band top row, `find_bg`) must lie in [`mink - 3`, `mink + 1`], `mink` its rightmost glyph column. No mark
  or out of range: FAIL `plain-mark`. By section 2: fixed tree m1 = 49, mink = 50; the branch's original line gives
  m1 = 59, red. New wire fields at the line's end: ` plain=<m0>..<m1> plain_ink=<mink>`.
(c) Doc comment: "letters of this text leave at most 2" becomes "line 1's letters leave at most 2 (line 2's ii and
  llll leave 3; line 2 is not read)".
Spec: the paint REQUIRE gains ` plain=\d+\.\.\d+ plain_ink=\d+ ::`; the FAIL line, whatever its reasons, stays
FORBIDden by the existing `FORBID :: AETHER: justify-paint -> FAIL` (it covers ul-over, find-over and plain-mark
as it covers the others). Nothing loosened. Page 240x160 holds the fourth paragraph (three two-line paragraphs
plus one line).

## 6. Runs (one QEMU at a time, load checked first)

g1 green; m1 the branch's original mark line back (plain-mark red); m2 find highlight +10 px (find-over red);
m3 underline +20 px past the box (ul-over red); m4 glyphs drawn 3 px right (ink_r > box_r + 1, ragged-ink red);
g2 green. Each reverted with `git apply -R`, `git diff` empty before the next. Scored by the sidecar's
`completion=complete` and by a hand replay: `python3 unaos/scripts/mbench.py --replay <serial> --spec
unaos/scripts/specs/x86-aether.spec` (the earlier author's window.sh).
