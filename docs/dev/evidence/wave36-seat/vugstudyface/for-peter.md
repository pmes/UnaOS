# The analysis in the CAD app: what a person sees (VUGSTUDYFACE)

Peter asked how the analysis is going in the CAD app. These are the screens, in the order a person meets them. Each
is a real frame from the app's own drawing, made by a test (frames/). The words under each image are what the screen
itself says.

1. ![](frames/01-no-study-yet.png) **`x`** opens the study screen over a part with no study yet. Enter makes one,
   and it asks for the material first.
2. ![](frames/02-material-chooser.png) **Enter**: the material list, each with its published stiffness and strengths
   and the word "recalled" where a figure is not yet checked against its document.
3. ![](frames/03-picking-a-face.png) **+ support, fixed**, then the pointer over a face: it lights up and the panel
   names it, its kind and its area. A click picks it; nothing is typed that can be picked.
4. ![](frames/04-a-study-set-up.png) A load added the same way (bearing on the hole, 2000 N typed). The held face is
   green, the loaded face red-brown, each row in plain words with units.
5. ![](frames/05-mid-solve.png) **`r`** runs it. The bar and the words come from the solver itself, the part can still
   be turned, and Esc stops it.
6. ![](frames/06-lug-result.png) The result: stress as colour (cividis, readable by colour-blind people: dark blue low,
   yellow high), the legend in the result's own MPa, the peak marked, and how far the peak can be trusted in words. The
   factor of safety says this lug yields at 2000 N. A click pins the stress and movement at a point.
7. ![](frames/07-round-hole-result.png) A bar with a drilled hole, the same way. Its check on a coarser mesh could not
   be made at this setting, and it says so.
8. ![](frames/08-bracket-singular.png) An L-bracket with a sharp inside corner: the highest stress there is not a
   real number (it grows as the mesh is refined). The screen gives no number for it anywhere and says why, and what to
   do.
9. ![](frames/09-lug-stale.png) Change the part or the study and the old colours vanish: "the result is out of date",
   never shown as if it were current.
10. ![](frames/10-refused-no-support.png) Forgot to hold the part: the solver's own words on how it would float, and
    what to add.
11. ![](frames/11-refused-too-big.png) Too big for the machine: what it needs, the machine's limit, and what to change.
12. ![](frames/12-lug-deformed.png) **`v`**: the bent shape, with how much it is exaggerated said in the legend.
13. ![](frames/13-lug-result-640x480.png) The same result in a small window: nothing runs off, and the words page.
14. ![](frames/14-bracket-singular-640x480.png) The bracket in a small window.

15. ![](frames/15-plate-at-the-floor.png) A thin plate (2 mm over 120 mm) bent at its end. Before, the app refused it:
    no method could get the numbers to balance to a billionth. Now it is solved as far as the computer's arithmetic
    allows, and the screen says exactly how far: "the forces balance to 2 parts in a billion".

On the Mac, Escape does not arrive yet (nor Tab): the Mac window drops both keys before the app sees them. Until the
fix (owed, QUARTZITE-MAC-ESC-TAB), stop a running study or leave the screen with `x`.
