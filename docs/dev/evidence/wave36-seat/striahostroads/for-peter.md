# With nothing selected: what changes (NOSEL-VERBS-ALL, as built)

Every other command does exactly what it does today.

## The clip under the playhead
Each of these used to refuse with nothing selected. Now each changes the clip the picture shows at the playhead (the sound
clip there, for the sound ones), as one undo step, and nothing is selected after.

- `fade-in` now fades the clip under the playhead in, from its start up to the playhead.
- `fade-out` now fades the clip under the playhead out, from the playhead to its end.
- `env-curve` now switches the volume line's curve on the clip under the playhead.
- `pip` now shrinks the picture under the playhead into the bottom-right quarter of the frame.
- `pip left`, `pip right`, `pip up` and `pip down` now nudge the picture under the playhead.
- `scale-` and `scale+` now shrink or grow the picture under the playhead.
- `crop` now clears the crop of the picture under the playhead.
- `title-size-`, `title-size+`, `title-align`, `title-ink` and `title-style` now restyle the title under the playhead.
- `opacity-ease` now changes how the fade point at the playhead eases, on the clip under the playhead.
- `pitch` now keeps the pitch of the clip under the playhead at its speed.
- `reset-attrs` now resets the volume, fades and opacity of the clip under the playhead.
- `attrs` now shows the volume, fades and opacity of the clip under the playhead.

## The track under the playhead
These used to refuse with nothing selected. Now each works on the track of the clip under the playhead. With the playhead
in a gap on every track, they still refuse.

- `close-gaps` now closes the gaps on that track.
- `close-gaps keep` now closes the gaps on that track, keeping the faded ones.
- `fill-gaps` now stretches that track's clips forward over the gaps after them.
- `fill-gaps-before` now stretches that track's clips back over the gaps before them.

## The transition at the nearest cut
These used to refuse with nothing selected. Now each changes the transition at the cut nearest the playhead, the earlier
one if two are equally near.

- `kind` now changes that transition's type.
- `ease` now changes how that transition eases.

## Clearer refusals
- `select-same-attrs` still refuses with nothing selected. It now says to select a clip, instead of talking about copying
  attributes.
- `lift`, `split-sel`, `goto-sel`, `move-here`, `duration-`, `duration+`, `select-label`, `transition-all` and
  `transition-none` still refuse with nothing selected. They now also say to select the clip they act on.
- `gain` and `track-gain` already acted on the clip and track under the playhead. Their message now names that clip or track.
- When nothing is under the playhead, every command that works on the clip or track under the playhead says so, and says to
  select the clip it acts on.
