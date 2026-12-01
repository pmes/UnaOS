# STRIA-WITNESS — the headless witness's one JSON line

LEDGER SR1118. Code: `vessels/stria-view/src/main.rs` (`witness`, the one writer of the line, printing through
`witness_out`; the pieces `transition_json`, `meters_json`, `help_json`, `presses_json`, `blits_json`, `export_json`,
`range_json`, `reel_json`; the key lists `WITNESS_KEYS` and `EXPORT_JSON_KEYS`). Guard: stria-view's test
`nlefaceexportjsondocos_witness_keys` walks the default line's top-level keys against `WITNESS_KEYS` and a held export's
object against `EXPORT_JSON_KEYS`; `nlefacewitnessscriptwordsonetable_optional_keys` arms all nine conditional keys in one run against `WITNESS_OPTIONAL_KEYS`: a new key changes the const, this page and the test in one commit.

## 1. Running it
`stria-view` runs headless when given `--do`, `--out` or `--two-surfaces` (or built without a window backend): it drives
`stria::nle_face::Face` with the messages a window would send, prints ONE line on stdout and exits 0 (1: no frame drawn, or
`--out` not writable).

```text
stria-view --synth --size 320x160 --do at:12:0,split,delete,undo [--out shot.rgba] [--labels]
stria-view --synth (--two-surfaces | --split) --do <script>
stria-view <edl> [--fps N] --src REEL=<media> ... --do <script> [--mute]
```

## 2. The top-level keys in emitted order: the first eighteen on every line (`WITNESS_KEYS`), the rest only as named (`WITNESS_OPTIONAL_KEYS`)
| key | type | when | added by |
|---|---|---|---|
| `playhead` | integer (tick) | always | NLE2 SR201 |
| `tracks` / `clips` | integer | always | NLE2 SR201 |
| `selection` | `"<track>:<idx>"` or null | always | NLE2 SR201 |
| `clip` | `"<at>:<src_in>:<src_out>"` or null | always | NLE2B SR208 |
| `playing` / `rate` | bool / integer | always | NLE2B SR208 |
| `undo` / `redo` / `zoom` | integer | always | NLE2 SR201 (`redo` STRIAUNDOCOUNT SR9311) |
| `w` / `h` / `fnv` | integer / integer / 16 hex digits | always (the last blit; with `--split` the tracks blit's) | NLE2 SR201 |
| `errors` | string (`; `-joined, `"` written `'`) | always | NLE2 SR201 |
| `set` | integer (multi-select size) | always | NLE2C SR217 |
| `transition` | object (`track`, `idx`, `at`, `dur`, `kind`, `ease`, `from_black`, `still`) or null | always | NLE3D SR302 (`ease` SR691) |
| `dirty` | bool | always | NLEHOSTSAVE SR677 |
| `stats` | object (`Timeline::info_json`: tracks, video, audio, clips, end, timecode, transitions, xfades, reels, unused) | always | STRIASTATSMORE SR9252 (moved beside `dirty` by the keeper fold, SR10233) |
| `meters` | array of `{"track":<n>\|"master","peak":<dBFS>,"rms":<dBFS>}` | the script has `meters` | NLE4C SR301 |
| `help` | `true` | the keys help shows | NLE5DKEYSHELP SR744 |
| `presses` | array of `[<surface>,<taken>]` | `--two-surfaces` or `--split` | SURFACEID SR332 |
| `surfaces` / `fnvs` | integer / array of hex strings | `--split` | NLE2-SPLIT SR339 |
| `export` | object (section 3) | an export job is on the face | NLEFACEEXPORT SR694 |
| `range` | `[<in>,<out>]` | both range marks set | NLE5DEXPORTRANGE SR717 |
| `reel` | string (the reel line) | a clip selected or a dwelt hover | STRIAINFOREEL SR743 |
| `audio` | `"none"` | `--mute` | NLEPLAYAUDIO SR676 |

## 3. The `export` object (`EXPORT_JSON_KEYS`)
`done`, `total` (frames, integer) and `audio` (the audio word) are always there; `pass` and `passes` together only for a
job with more than one pass (SR1097); `eta_secs` once the face has an eta, from the first frame on (SR796); `stalled_secs`
past the stall rule (SR825). Before the first frame the object is exactly `{"done":0,"total":N,"audio":"wav"}` (SR1110).

## 4. The `--do` script (`SCRIPT_WORDS`)
Comma-separated tokens: the transport verbs (`stria::nle_face::VERBS`), and these, regenerated from stria-view's
`SCRIPT_WORDS` (a word, or a prefix ending `:` / `=` that takes arguments; the table's third column is the set of argument
counts each takes, `REST` a free rest whose `:` are kept, `NEST` a whole token, `KEY` exactly one key name, the bare `:`
included, so `key::` is taken and `key:a:b` refused, keeperfix SR10234). The keeper fold (SR10233) wrote every word the
parser takes into the table, so `script_word`'s gate in `token` refuses nothing the parser reads:

- `at:<tick>:<track>`: a click on that track at that tick
- `ruler:<tick>`: a click on the ruler
- `press:<x>:<y>`: a button press at surface pixels
- `move:<x>:<y>`: the pointer moves there
- `release`: the button up and the click, at the last pointer
- `key:<name>`: the key as GTK sends it (key:space; key:Ctrl+a / key:Meta+a select all; key:: the colon key)
- `wheel:<n>`: n notches at the last pointer (n > 0 zooms in)
- `marquee:<x0>:<y0>:<x1>:<y1>`: a press, a move and the release
- `shift:<token>`: the token with MOD_SHIFT on its presses (add to the set)
- `alt:<token>`: the token with MOD_ALT on its presses (no snapping)
- `transition:<track>:<idx>`: a click on that transition (selects it)
- `kind:<code>`: the selected transition's kind (D, W007 ...)
- `ease:<name>`: the selected transition's ease (linear, in, out, inout)
- `meters`: feeds the meters the tick at the playhead (the line gains meters)
- `tick:<n>`: the face clock n times (playback steps, the hover dwell)
- `aux:<token>`: the token on the other Surface (--two-surfaces: aux; --split: preview)
- `clip:empty / clip:text`: the clipboard empty or holding text for the paste keys after it
- `recent`: a no-op that asks the line for the recent documents (`recent`)
- `bin:<row>`: a click on that bin row (bin:header, the header slot)
- `nudge:<frames|timecode>`: the face word `nudge <n>` (a timecode keeps its `:`)
- `nudge+`: the face word `nudge+` (a KEYS action)
- `nudge+10`: the face word `nudge+10` (a KEYS action)
- `nudge-`: the face word `nudge-` (a KEYS action)
- `nudge-10`: the face word `nudge-10` (a KEYS action)
- `binsize:<w>:<h>`: the bin Surface resized
- `binwheel:<n>`: n wheel notches on the bin
- `binpress:<x>:<y>`: a button press on the bin
- `binmove:<x>:<y>`: the pointer moves on the bin
- `binrelease:<x>:<y>`: the button up on the bin
- `source:<reel>`: the face word `source <reel>` (the source monitor loads it)
- `binload:<row>`: a Shift click on that bin row (its source loads)
- `binselect:<row>`: a Ctrl click on that bin row (that source's clips selected)
- `wait`: the face clock until no job is busy (bounded)
- `wait:<kind>[:<ticks>]`: the face clock until that job is idle (export, proxy, normalize, loudness, thumbs)
- `watch`: one media watch pass (its note goes to errors)
- `rawkey:<name>`: the key alone, never read as a copy / paste chord
- `emptykey:<name>`: the key as a surface sends it with the clipboard empty
- `goto=<timecode>`: the face word `goto <tc>` (its `:` kept)
- `top`: the face word `top`
- `tail`: the face word `tail`
- `top-ripple`: the face word `top-ripple`
- `tail-ripple`: the face word `tail-ripple`
- `extend-in`: the face word `extend-in`
- `extend-out`: the face word `extend-out`
- `extend-in-ripple`: the face word `extend-in-ripple`
- `extend-out-ripple`: the face word `extend-out-ripple`
- `clip-pick:<arg>`: the face word `clip-pick ...`
- `transition-pick:<arg>`: the face word `transition-pick ...`
- `select-here:<kind>[:alone]`: the face word `select-here ...`
- `marker-every:<n|HH:MM:SS:FF>`: the face word `marker-every ...`
- `key-for:<arg>`: the face word `key-for ...`
- `words:<arg>`: the face word `words ...`
- `key-of:<arg>`: the face word `key-of ...`
- `dur:<frames|SS:FF|MM:SS:FF|HH:MM:SS:FF>`: the face word `dur ...`
- `gap:<arg>`: the face word `gap ...`
- `track+:<arg>`: the face word `track+ ...`
- `track-:<arg>`: the face word `track- ...`
- `pan:<arg>`: the face word `pan ...`
- `help:<arg>`: the face word `help ...`
- `opacity:<arg>`: the face word `opacity ...`
- `tc:<arg>`: the face word `tc ...`
- `history:<arg>`: the face word `history ...`
- `close-gaps:<all|sync>`: close-gaps:keep:<all|sync>, the face word `close-gaps ...`
- `proxy:<arg>`: the face word `proxy ...`
- `recover:<arg>`: the face word `recover ...`
- `undo:<arg>`: the face word `undo ...`
- `redo:<arg>`: the face word `redo ...`
- `target:<arg>`: the face word `target ...`
- `pan-key:<arg>`: the face word `pan-key ...`
- `opacity-key:<arg>`: the face word `opacity-key ...`
- `fill-gaps:<arg>`: the face word `fill-gaps ...`
- `fill-gaps-before:<arg>`: the face word `fill-gaps-before ...`
- `doc-info:<arg>`: the face word `doc-info ...`
- `gaps:<arg>`: the face word `gaps ...`
- `seqrate:<arg>`: the face word `seqrate ...`
- `export-up:<arg>`: the face word `export-up ...`
- `export-down:<arg>`: the face word `export-down ...`
- `seq-holes:<arg>`: the face word `seq-holes ...`
- `export-drop:<arg>`: the face word `export-drop ...`
- `opacity-ease:<arg>`: the face word `opacity-ease ...`
- `keys-save:<arg>`: the face word `keys-save ...`
- `keys-save!:<arg>`: the face word `keys-save! ...`
- `keys-load:<arg>`: the face word `keys-load ...`
- `seq-retry:<arg>`: the face word `seq-retry ...`
- `find-clip:<arg>`: the face word `find-clip ...`
- `label:<arg>`: the face word `label ...`
- `select-label:<arg>`: the face word `select-label ...`
- `clip-name:<name>`: the face word `clip-name ...` (a `:` in the name kept)
- `stats:<arg>`: the face word `stats ...`
- `fade-both:<arg>`: the face word `fade-both ...`
- `snapshot:<arg>`: the face word `snapshot ...`
- `snapshot-restore:<arg>`: the face word `snapshot-restore ...`
- `snapshot-drop:<arg>`: the face word `snapshot-drop ...`
- `split-every:<n|HH:MM:SS:FF>`: the face word `split-every ...`
- `split-count:<arg>`: the face word `split-count ...`
- `swap-next:<arg>`: the face word `swap-next ...`
- `swap-prev:<arg>`: the face word `swap-prev ...`
- `move-here:<arg>`: the face word `move-here ...`
- `duration:<n>[:ripple]`: the face word `duration ...`
- `play-around:<pre>:<post> or a timecode`: the face word `play-around ...`
- `replace:<arg>`: the face word `replace ...`
- `select-short:<arg>`: the face word `select-short ...`
- `select-gaps-short:<arg>`: the face word `select-gaps-short ...`
- `used:<arg>`: the face word `used ...`
- `copy-here:<arg>`: the face word `copy-here ...`
- `track-clear:<arg>`: the face word `track-clear ...`
- `track-clear-after:<arg>`: the face word `track-clear-after ...`
- `track-clear-before:<arg>`: the face word `track-clear-before ...`
- `clips-to:<arg>`: the face word `clips-to ...`
- `attrs-paste:<arg>`: the face word `attrs-paste ...`
- `marker-move:<n|HH:MM:SS:FF>`: the face word `marker-move ...`
- `track-clear-marks:<arg>`: the face word `track-clear-marks ...`
- `track-cut-marks:<row> or :split:<row>`: the face word `track-cut-marks ...`
- `fill-gap:<arg>`: the face word `fill-gap ...`
- `fill-gap-before:<arg>`: the face word `fill-gap-before ...`
- `select-same-attrs:<arg>`: the face word `select-same-attrs ...`
- `source-select:<arg>`: the face word `source-select ...`
- `marker-pick:<arg>`: the face word `marker-pick ...`
- `grade-slider:<arg>`: the face word `grade-slider ...`
- `open-recent:<arg>`: the face word `open-recent ...`
- `export-again:<form>`: the face word (as-exported)
- `duration-:ripple`: the face word
- `duration+:ripple`: the face word
- `insert:<reel>:<in>:<out>`: the face word
- `overwrite:<reel>:<in>:<out>`: the face word
- `insert-all:<reel>:<in>:<out>`: the face word
- `track-gain:[<channel>:]<dB>`: the face word
- `gain:<dB>`: the face word (the selection's gain)
- `crop:<l>:<t>:<r>:<b>`: the face word
- `pip:<x>:<y>`: pip:off, pip:<corner|step|key|unkey|prev|next|ease>, the face word
- `scale:<n>`: the face word
- `mark:<name>`: the face word (a `:` in the name kept)
- `mute:<channel>`: the face word
- `solo:<channel>`: the face word
- `track-gain-:<channel>`: the face word
- `track-gain+:<channel>`: the face word
- `env:<dB>`: a gain point at the playhead
- `seq:<reel>:<pattern>`: the face word (a `:` in the path kept)
- `seq-relink:<reel>:<pattern>`: the face word (a `:` in the path kept)
- `transition-all:<args>`: the face word
- `transition-none:<args>`: the face word
- `bin-sort:<order>[:desc]`: the face word
- `bin-filter:<text>`: the face word
- `find:<q>`: the help field's Enter
- `color:<brightness>:<contrast>:<saturation>`: the selected clip's grade, the face word `color ...`
- `export-preset-run:<name>`: the face word `export-preset run <name>`
- `export-preset-save:<name>`: the face word `export-preset save <name>`
- `export-preset-drop:<name>`: the face word `export-preset drop <name>`
- `crop-l+`: the face word `crop-l+` (one side of the crop by a step)
- `crop-l-`: the face word `crop-l-` (one side of the crop by a step)
- `crop-t+`: the face word `crop-t+` (one side of the crop by a step)
- `crop-t-`: the face word `crop-t-` (one side of the crop by a step)
- `crop-r+`: the face word `crop-r+` (one side of the crop by a step)
- `crop-r-`: the face word `crop-r-` (one side of the crop by a step)
- `crop-b+`: the face word `crop-b+` (one side of the crop by a step)
- `crop-b-`: the face word `crop-b-` (one side of the crop by a step)
- `freeze:<len>`: the face word `freeze ...`
- `freeze-all:<len>`: the face word `freeze-all ...`
- `title:<text>`: the face word `title ...`
- `retitle:<text>`: the face word `retitle ...`
- `title-style:<words>`: the face word `title-style ...`

A token it cannot read adds `bad token <tok>` to `errors`. Guard: `nlefacewitnessscriptwordsonetable_words_parse`
(every word drives with an example, `bogus` is refused, every word is in USAGE).

## 5. Example
The default line (`stria-view --synth --size 320x160 --do ''`; `fnv` is that synth face's digest at 320x160):

```text
{"playhead":0,"tracks":2,"clips":6,"selection":null,"clip":null,"playing":false,"rate":1,"undo":0,"zoom":8,"w":320,"h":160,"fnv":"6bc0558370511857","errors":"","set":0,"transition":null,"dirty":false}
```
