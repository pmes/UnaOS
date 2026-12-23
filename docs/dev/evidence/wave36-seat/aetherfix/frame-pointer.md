# AETHER-FRAME-POINTER (SR1744): the design, passed, not built

A click never reaches a document in a frame: hit testing stops at the iframe's box. A person can type into a frame's field only after the page's own script has called `focus()`.

## What Chromium 158 does

[frame-pointer-chromium.log](frame-pointer-chromium.log), by real mouse and key events ([frame-pointer-chromium.py](frame-pointer-chromium.py)); each line is a step, what the page (T) and the frame (F) heard, and the state after it. It is the test's expected list, line by line. In short:

- A click in the frame is heard by the frame's document alone, `clientX/Y` counted from the frame's own corner. The page hears its window's blur.
- The page's `activeElement` is the iframe; the frame's is its field, or its body after a click on nothing.
- Over the frame's border the page hears `mouseover` at the iframe.
- A wheel scrolls the frame, and the page once the frame is at its end. Tab goes from the page's field into the frame.
- The two sandboxed runs at the end type as well; their event lists came out unlike each other and are not to be pinned.

## The design

1. `paint_frames` keeps each frame's laid-out tree and its copy-to-page map, replaced at each paint and dropped with the frame.
2. `hit_test_at` goes on into that tree at the point less the content box's corner, and again for a frame in a frame, and returns the PAGE-arena node, so press, click, label, checkbox, hover, cursor and keys work by the roads there are.
3. The geometry readers (`box_of`, `caret_from_point`, `control_insets`, `control_advancer`, the textarea rows, `a11y::tree::Rendering`) ask one `view_of(node)`: the page's tree or the frame's.
4. One `client_at(target, point)` in the engine at each place that hands a point to an event.
5. `activeElement` and `relatedTarget`: BUILT (SR1741). Left: window focus and blur at the two windows, `hasFocus`.
6. A link or GET form in a frame goes to the frame's own navigation (`js/frames.rs` `navigate_ctx`), resolved against the frame's address. Today's code would send the PAGE there.

It goes into a new file, `src/frame_view.rs`; `lib.rs` is far over the 1,500-line cap. My estimate is about 250 lines.

## The seat's conditions

1. The leak first: done, SR1741.
2. The node that point 2 returns never reaches the page's script as an event target: a capturing listener on the page's window and document sees nothing but the window's blur.
3. A link in a frame never moves the page but by `target=_top` or `_parent` under the sandbox rules (`allow-top-navigation`; `allow-forms` for a form). `javascript:` addresses, `target=_blank` and a named target follow the top page's rules for the FRAME's origin. What is not built is refused by name, never sent as the page's; POST is.
4. The kept trees are bounded. A frame removed between paint and click hits nothing and does not panic. The memory for a page of ten frames is stated.
5. Every commit green alone; the Chromium log is the expected list.

## What AETHER-FRAME-REALM gives, and what is left

| | another origin's frame (its own engine) | a same-origin frame |
|---|---|---|
| hit test, press, click, caret, hover, cursor inside | its engine does it; the page hands the point over, less the box's corner | points 1 to 4 |
| typing | its engine; the page hands keys to the frame in focus | works once focused |
| scroll, Tab inside, selection | its engine | AETHER-FRAME-SCROLL, -TAB, -SELECT |
| links and forms | its engine's own navigation | point 6 |
| Tab in and out, the wheel at its end, focus and blur at the two windows | through the mailbox | point 5 |

So the seam between page and frame (find the iframe under the point, take off its corner, move the focus) is wanted by both: build it once.

Owed after it: AETHER-FRAME-SCROLL (next), AETHER-FRAME-TAB, AETHER-FRAME-SELECT, AETHER-FRAME-FOCUS-TAKE, a POST form in a frame.
