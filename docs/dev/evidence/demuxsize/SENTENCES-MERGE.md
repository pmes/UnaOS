# What a person reads: joining exec-demuxsize with exec-codecsize

One home: `unaos/crates/user-stria/src/budget/words.rs` of exec-codecsize (read at 6861f363d; if its builder revises it again, its text
stands). Here every sentence is a constant in
`unaos/crates/user-stria/src/words.rs`. No sentence has a figure in it: sizes and codes are on the wire.

The merge, by hand in this order:

1. Move the second part of words.rs ("this branch's own") into `budget::words`. Delete words.rs and `mod words;` in main.rs. (Its own enum `Why` is not demux_core's: reader.rs names that one in full.)
2. Replace `crate::words` by `crate::budget::words` (edl/play.rs, edl/source.rs, poster.rs, reader.rs); in main.rs and reader.rs `words::` stays
   under a `use`.
3. Take the sites as the last table says.

## Already in budget/words.rs: same name, same text (delete ours)

FILM_NONE, FILM_MUTE, OPEN_ROOM, OPEN_LARGE, OPEN_LONG, OPEN_EMPTY, OPEN_READ, OPEN_KIND, OPEN_NOTHING, EDIT_ROOM, EDIT_DAMAGED, EDIT_SIZE,
EDIT_CLIP, EDIT_FILE, EDIT_SHORT, EDIT_WAY, EDIT_TEXT, EXPORT_ROOM, and the function `edl`.

## This branch's own: move them, names kept (none is taken there)

| Here | Said when | In budget/words.rs |
|---|---|---|
| OPEN_DAMAGED | the container is known and its bytes are damaged | new; it replaces OPEN_KIND there, where the cause is known |
| OPEN_OTHER | whole, and of a kind nothing here reads | new; as above |
| OPEN_PARTS | more samples, tracks or Clusters than the limits | new |
| FILM_NONE_STILL | the file's card: no decoder for the pictures | new (FILM_NONE speaks of bars; a card has none) |
| FILM_SKIPPED, FILM_SKIPPED_MUCH | damage passed over; more than a tenth of the file | new, beside FILM_WORK |
| FILM_OTHER_KIND | the film ended before its file: a recording of another kind is joined on behind it | new (round 9); said by ahead.rs, or by media.rs for a sound alone |
| PICTURES_READ, _ROOM, _LARGE, _PARTS, _DAMAGED | the pictures stopped before their end | new; not FILM_ROOM or FILM_LARGE, which speak of bars |
| SOUND_READ, _ROOM, _LARGE, _PARTS, _DAMAGED | the sound does not open, by cause | new; FILM_MUTE stays for a kind nothing plays |
| SOUND_NOT_FOUND | declared, and no packet met where Stria looked | new |
| SOUND_STOP_READ, _ROOM, _LARGE, _PARTS, _DAMAGED | the sound stopped before its end | new |

Two sentences are in neither table: SLOW_WORDS (main.rs, "This computer is too slow to show every picture of this film.") and "This edit
stopped." (edl/play.rs). Keep both where they are. Round 8 adds no sentence, round 9 FILM_OTHER_KIND. FILM_SKIPPED is now also said when a hole in the sound is
filled with 5 s because nothing around it agrees with it; EDIT_ROOM also when a file of the edit is refused memory (edl/source.rs `failed`).

## The sites

| Site | Take |
|---|---|
| reader.rs `say` (ours), `unopened` (theirs) | one function: theirs asks `FileAt::fault` first, then `say(e)`. `TooBig` is not always memory: `Error::why` tells |
| reader.rs `say_stop`, `say_sound`, `say_sound_stop` | ours |
| main.rs `Session::open`, `mute` | the same shape in both. The words from `say_sound` (ours), not FILM_MUTE for every cause |
| main.rs `news`, `told`, `facts` | ours; their FILM_* that come and go while it plays go into the same row (`told`) |
| poster.rs `look` | theirs, with `say` and `say_sound` for a known container |
| edl/play.rs `render_refusal`, `schedule_words`, `stop_words`, the open | the same text in both (copied from theirs) |
| edl/play.rs, the end of an edit | theirs (EDIT_DAMAGED, EDIT_LARGE, EDIT_MIXED by count); `Reels::passed_over` counts as damaged |
| edl/source.rs, a block of sound that fails | both: a cause that is not damage or kind ends the run |

Not touched here, theirs or older: edl/seq.rs, face/, export.rs beyond EXPORT_ROOM, "No file for reel ... beside the EDL.".
