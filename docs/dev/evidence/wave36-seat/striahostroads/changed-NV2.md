# NOSEL-VERBS-ALL NV2 (SR1390): changed expectations and behaviour

What a person sees: no edit moves. With nothing selected the refusals now name what to select:
- 11 Need rows (lift, split-sel, goto-sel, move-here, duration-, duration+, select-label, transition-all, transition-none,
  clips-to, select-same-attrs): a `NoClip` refusal reads `<w>: no such clip; select the clip it acts on`;
- Q3: a kind-3 / track word with nothing selected and nothing under the playhead refuses `EditError::NothingUnder`
  (`acting_clip`'s not-found; was `NoClip` / `NoTrack`): `<w>: no such clip; nothing under the playhead (select the clip it
  acts on)`. A refusal WITH a selection is unchanged (nle.rs:10264 `pan: no such clip`, the set holding no audio clip, stays);
- Q4: `select-same-attrs` with nothing selected refuses `NoClip` (was `Attrs`, a text about attrs-copy);
- the seat's grant: the host's 25 `format!("{x}: {e}")` EditError refusals (nle_face.rs, listed in hostnote.py) call
  `editor::refusal_note`, the ONE text the UnaOS face already shows; the five export refusals (lines 10237 / 10244 /
  10257 / 11563 / 12944, not EditError) keep theirs.

Pins, old -> new (every red of the whole timeline_core and stria binaries, the font red aside; the first seven listed to the
seat before the change, the last two after the grant):

| # | file:line | test | old | new |
|---|---|---|---|---|
| 1 | timeline_core tests/nosel.rs:502 | strianosel_boundaries | gap: `Err(if mute NoTrack else NoClip)` | `Err(NothingUnder)` (Q3) |
| 2 | timeline_core tests/ops.rs:9050 | striaselectsameattrs_selects_matches | `Err(Attrs)` | `Err(NoClip)` (Q4) |
| 3 | handlers/stria/tests/nle.rs:4431 | striaclipspeed_face_speed_word_halves… | "speed: no such clip" | "speed: no such clip; nothing under the playhead (select the clip it acts on)" |
| 4 | nle.rs:13088 | striaclipspeedthree_face_rspeed_button… | "rspeed: no such clip" | "rspeed: no such clip; nothing under the playhead (select the clip it acts on)" |
| 5 | nle.rs:24641 | striaclipstotrack_refusals_by_name | "clips-to V2: no such clip" | "clips-to V2: no such clip; select the clip it acts on" |
| 6 | nle.rs:22028 | striamovetoplayhead_word_before_help | "move-here: no such clip" | "move-here: no such clip; select the clip it acts on" |
| 7 | nle.rs:27871 | striaselectsameattrs_face_word | "select-same-attrs: attrs: attrs-copy one selected clip, then attrs-paste onto selected clips (gain, fades, opacity)" | "select-same-attrs: no such clip; select the clip it acts on" |
| 8 | nle.rs:34002 | striaclipdurstepripplebuttons_face_button_words | "duration+: no such clip" | "duration+: no such clip; select the clip it acts on" |
| 9 | nle.rs:22331 | striadurationface_face_note_and_steps | "duration: no such clip" | "duration: no such clip; select the clip it acts on" (bare `duration` takes duration-'s Need row by the lookup) |

Host pins moved by the grant: 3 (7 again, 8, 9), within the seat's five. Every pin line was edited by a line-addressed
script that checks the old line exactly and is proven by its reverse (nv2pins.py, hostnote.py; sha256 -c OK).

Test lines added: tests/nosel.rs TABLE + 11 (250 -> 261), NOSEL_VERBS_ALL 39 -> 28, NOSEL_VERBS_ALL_KINDED 39 -> 50,
`nosel_verbs_all_nv2_refusals_say_what_to_select` (Q3 on opacity- / gain+ / mute / track-lock past the end, nothing
committed; Q4; the Need sentence for lift and `clips-to V2`; select-same-attrs with a selection as before).
