# STRIAEXPORT-WORDS — measure and design (executor striaexport, read at b7a4406a2 and 00eac8ae0; ledger SR1418-SR1420)

## ALIGN
- **Handler and seat:** Stria (A/V); shared-core.
- **R104 / BP-shape-2:** the words that choose an export become ONE table and ONE parse in the export core
  (`export_core::words`). The host CLI, the host editor face and STRIA.ELF all read it.
- **timeline_core keeps only names:** each word's NAME and its class (`face::words` WORDS: `export` and its family are
  `Platform(Plat::Export)` at 00eac8ae0). The face core already asks its exporter for the words through
  `EntryFacts::{export_words, aac_rates, export_usage}`, so the tail goes to export_core with no new seam.
  timeline_core names no encoder, and export_core already depends on timeline_core (not the reverse).
- **The preset rows stay in timeline_core** (`export_presets::PRESETS`, `export_presets_user`), because the kernel's
  `nle export --preset` reads them. The table parses their words; it does not copy them.
- **Kernel:** nothing under unaos/crates. The kernel shell has its own export parser; see finding K below, owed.

## 1. MEASURED: every export word, by road (read at b7a4406a2)
Three roads take export words:
- **CLI:** `nle export`, in tools/nle/src/main.rs, parsed in `main`'s flag loop at :126-163 plus `export_verb` :212 and
  `two_pass_of` :316.
- **FACE:** the host editor's entry line and commands, in handlers/stria/src/nle_face.rs:
  - `export_verb` :2179;
  - `export_args` :10156;
  - `export_audio_word` :2358;
  - `striaexportaacbitrate_refusal` :4605;
  - `export_plan_words` :20972;
  - `rate_words_check` / `rate_needs_h264` / `plan_check` :21009-21060;
  - `export_preset_words` :3498;
  - `preset_plan_refusal` :21126.
- **KERNEL:** the shell's `nle export`, `video/export.rs:318` at a764e87ca.

Shared helpers both host roads call live in handlers/stria/src/nle_export.rs:
- `VIDEO_NAMES` :262, `qcomp_of` :272, `AUDIO_NAMES` :286, `audio_named` :291, `audio_word` :308;
- `qblur_of` :325, `qpstep_of` :336, `Pass2Cli` :344, `PASS2_KEYS` :368, `pass2_cli_of` :373;
- `knob_what` :456, `knob_or_default` :465, `rate_word_into` :474, `PresetOpts` :449.
- From timeline_core: `aac_kbps_word` (lib.rs:8718) and `export_presets` (lib.rs:4477).

stria-view has no parser: it reads the face's state as JSON. There is no other bus road.

| choice | CLI spelling, value, default | FACE spelling, value, default | Options field | refusal texts (CLI `nle: ...` / FACE `export: ...`) |
|---|---|---|---|---|
| output | `--out <dir>`, required | positional `<dir>`, default `<doc dir>/<stem>-export` | (the Files root) | `export: --out <dir> is required` / `no directory (no document path)` |
| video | `--video h264\|png\|i420\|y4m\|raw`, `--png`; **default png** | positional format word; **default h264** | `Options::video` (`video_named_with`) | `--video X: one of h264\|png\|i420\|y4m\|raw` / `unknown format X (h264\|png\|i420\|y4m\|raw)` |
| audio | `--audio wav\|aac\|mp4\|none\|aac:K`, `--aac` (= aac 128); default wav | positional last word, same words; default wav | `Options::audio` | `--audio X: one of wav\|aac\|mp4\|none\|aac:KBPS` / `unknown audio X; the words are <usage>`, `aac rate "K": <AAC_RATE_RULE>; the words are <usage>`, the cap (SR9867) |
| container | `--mkv`; default mp4 | **none** (mp4 only) | `Options::container` | — |
| qp | `--qp N` (u8); default 26 | `qp N` | `H264Opts::qp` | `--qp X: not a whole number within 0..=255` / `qp X: ...` (the same `knob_what`) |
| gop | `--gop N` (u32); default fps | `gop N` | `gop` | the same, 0..=4294967295 |
| bitrate | `--bitrate N` (u32, **0 taken**) | `bitrate N` (> 0) | `bitrate` | `--bitrate X: not a whole number ...` / `bitrate X: not a positive integer` |
| crf | `--crf N` | `crf N` | `crf` | `--bitrate and --crf are exclusive` / `bitrate and crf are exclusive` |
| scenecut | `--scenecut [K]`, default K 40 | `scenecut [K]` | `scenecut` | (none: an optional value) |
| min-keyint | `--min-keyint N` | `min-keyint N` | `min_keyint` | CLI: **none**, ignored without scenecut / FACE: `min-keyint needs scenecut` |
| aq | `--aq [K]`, default K 10 | `aq [K]` | `aq` | — |
| hrd | `--hrd` | `hrd` | `hrd` | CLI: **none**, ignored without bitrate / FACE: `hrd needs bitrate` |
| two-pass | `--two-pass` | `two-pass` | `two_pass_stats` (pass 1 run) | `--two-pass needs --bitrate`, `--two-pass and --pass are exclusive` / `two-pass needs bitrate`, `two-pass needs h264` |
| pass file | `--pass 1\|2 --stats <file>` | **none** | `two_pass_stats` from a file | `--pass needs --stats <file>`, `--stats needs --pass 1\|2`, `--pass takes 1 or 2`, `--pass needs --bitrate`, `--pass needs --video h264` |
| plan knobs | `--qcomp F` `--cplxblur N` `--qblur F` `--qpstep N`, `--pass2 k=v,...` | `qcomp F` `cplxblur N` `qblur F` `qpstep N` (no `pass2`) | `qcomp` `cplxblur` `qblur_q8` `qpstep` | `--qcomp X: not a fraction within 0..=1` ... / `qcomp X: ...` (from `pass2_cli_of`); CLI: **none** without --two-pass / FACE: `qcomp needs two-pass` |
| any rate word on a non-h264 video | silently ignored | `<word> needs h264` | — | — |
| preset | `--preset web\|archive\|proxy` (built-ins only) | `--preset <name>` and the picked `preset <name>` (built-ins + operator rows) | video, audio, `H264Opts`, scale | `--preset X: one of web\|archive\|proxy` / `unknown preset X (...)` |
| preset + a rate word | **last written wins** (SR948: a `--bitrate` after a crf preset drops its crf) | **refused** (SR10233: `<w> cannot go with --preset <p>: the preset sets the H.264 options (drop <w> or the preset)`) | — | — |
| scale | `--scale N` | **none** (a preset's only) | the encoder's divisor | `--scale X: not a whole number ...` |
| range | `--range IN..OUT` (ticks or timecode), `--all`; default the marked range | `--all` only; default the marked range | the render range | `--range` refusals (STRIACLIRANGE) / — |
| **fragmented (new)** | — | — | `Options::fragmented` | — |
| B pictures | **none** | **none** | (`H264Encoder::with_bframes` exists, enc.rs:87) | — |
| KERNEL | `<edl> <out.mp4\|out.mkv> [--qp N] [--gop N] [--bframes N] [--bitrate KBPS \| --crf N] [--aac KBPS] [--preset NAME]` | | its own `Opts` | any bad flag: the usage line, unnamed |

Help texts:
- CLI: `USAGE_LINES` "export" (main.rs:1098) with `{video}` / `{audio}` filled from `VIDEO_NAMES` / `AUDIO_NAMES`;
  `nle export --help` lists one line per `FLAGS` word (main.rs:411, 28 flags); completions read `FLAGS`.
- FACE: `export_usage()` (nle_face.rs:2674), which is the entry line's usage and the refusals' "the words are".
- KERNEL: its own `USAGE`.

## 2. DIFFERENCES between the roads (findings, each with a proposed verdict; the decisions are yours)
- **F1, the default video:** the CLI's is png, the face's is h264. Verdict: ONE default, **h264** (a person's export is
  a movie). The CLI's png default is a script default from ADOPTPNG (SR405). Cost: CLI calls that omit `--video` and
  read the output change; I list them at build by name. Alternatively, keep png for the CLI as an explicit CLI default
  row.
- **F2, `--bitrate 0`:** taken on the CLI, refused on the face. Verdict: refused on both
  (`bitrate 0: not a positive integer`).
- **F3, words a road ignores silently:** `--min-keyint` without `--scenecut`, `--hrd` without `--bitrate`, plan knobs
  without `--two-pass`, rate words on a non-h264 video, `--two-pass` with `--video png`. The CLI ignores all of these;
  the face refuses each by name. Verdict: refused on both, with the face's sentence in the spelling the person typed.
  CLI tests that pass such words get the refusal; I list them at build.
- **F4, a preset beside a rate word:** the CLI and the kernel take the last word written (SR948, pinned by
  `cli_export_preset_bitrate_overrides_its_crf` and `striaexportpresetsnext_cli_preset_scale_then_knob_wins`). The face
  refuses (SR10233, pinned by the keeperpresetplan tests). These are opposite rules. **YOUR DECISION.**
  - My lean: **last written wins on both.** A preset is a starting point, and a word after it changes that one knob.
  - SR10233's refusal came from a parse that read a lone `scenecut` as the directory. One grammar with valued words
    removes that ambiguity.
  - Cost: the face's keeper pins move (listed in section 5).
- **F5, container:** the face has no Matroska word. Verdict: the table's `mkv` word (CLI `--mkv`) on both roads.
- **F6, presets:** the CLI reads only the built-ins; the face reads built-ins plus operator rows. Verdict: `parse` takes
  the preset table as an argument. Each road passes its own; the CLI passes the built-ins until it has an operator
  file. The lookup is one.
- **F7, words on one road only:**
  - `--scale`, `--range` and `--pass2`: CLI only. Verdict: on both (`scale N`, `range IN..OUT`, `pass2 k=v,...`).
  - `--pass 1|2 --stats <file>`: CLI only. Verdict: stays CLI-only, a row the table marks `cli` (a face has no stats
    file to name).
  - `--png` and `--aac`: CLI aliases. Verdict: they stay as CLI spellings of the `video png` / `audio aac` rows.
  - `--out`, `--fps`, `--src`: CLI inputs, not export choices; they stay in tools/nle.
  - `--all`: on both already.
- **F8, B pictures:** only the kernel has `--bframes`. export_core's encoder takes `with_bframes`, but no host word
  reaches it. Verdict: a `bframes N` row (0..=4, h264). It needs one `H264Opts` field; I can drop it if you want this
  arc to add no new choice besides the fragmented word.
- **F9, refusal spelling:** the CLI says `--qp X: ...`, the face says `qp X: ...`, and the exclusivity sentences differ
  by the `--`. Verdict: ONE sentence template, filled with the spelling the person TYPED. So every pinned sentence on
  both roads stays byte-identical.
- **K, the kernel road:** `--bframes`, `--aac KBPS` with a value (the host's `--aac` takes none), no audio word other
  than AAC, and an unnamed refusal. It is outside this arc's files (unaos/crates). Owed: STRIAEXPORT-WORDS-KERNEL,
  where the kernel reads the same table. export_core is not kernel-linked today, so the table's parse half would need
  to sit no_std where the kernel can link it. export_core is no_std already.

## 3. THE TABLE (export_core, a new sibling `src/words.rs`, re-exported as `export_core::words`)
```text
pub struct Word {
    name: &'static str,          // the row: "qp", "video", "audio", "fragmented", ...
    spell: &'static [&'static str], // every spelling: "qp", "--qp"; "--png" for `video png`; "--aac" for `audio aac`
    arg: Arg,                    // None | Opt(U8 default) | U8 | U32 | Pos32 | Frac01 | Q8(max) | Qp | OneOf(&[..]) | Audio | Preset | Dir | Range | File | KV(&[..])
    default: &'static str,       // as help shows it: "26", "fps", "wav", "off"
    needs: &'static [Need],      // H264, Bitrate, TwoPass, Scenecut, Not(&[rows]) (exclusive), CliOnly
    help: &'static str,          // one line, a person's words
}
pub const WORDS: &[Word];        // the rows, in help order
pub struct Choice { video, h264: H264Opts, bframes, scale, audio: AudioOut, container, fragmented: bool,
                    two_pass: TwoPass {Off, InProcess, Pass1(file), Pass2(file)}, range: Span {Marked, All, Ticks(a..b), Tc(..)},
                    dir: Option<String>, preset: Option<&'static ExportPreset> }
pub struct Refusal(String);      // the sentence, in the typed spelling
pub fn parse(words: &[&str], presets: &[ExportPreset]) -> Result<Choice, Refusal>;
impl Choice {
    pub fn options(&self, tb: Timebase) -> Options;          // the encoder through video_named_with / h264_with, scaled
    pub fn estimate(&self, ticks: u64, tb: Timebase, audio_fmt: Option<(u32, u16)>) -> Option<u64>; // SR1365's seam, before the run
    pub fn words(&self) -> String;                           // the inverse: the face's result line and export-again
}
pub fn usage(presets) -> String;                     // the face's export_usage and the CLI's USAGE line, both from WORDS
pub fn help_lines() -> impl Iterator<Item = &str>;  // `nle export --help` and the face's help: one line per row
pub fn completions(k: usize) -> Vec<&str>;          // EntryFacts::export_words; aac_rates from the cap
```
- **Grammar:** both roads take the SAME token stream.
  - A word is its row's spelling, with or without `--`, followed by its value when its `arg` takes one.
  - The face keeps its positional sugar: a lone format word is the video, a last audio word is the audio, a lone other
    word is the directory. These are three rows with `positional: true`, so every face line parses as today.
  - The CLI's argv goes through `parse` whole, after tools/nle takes its own inputs (`--fps`, `--src`, `--out`).
- **Order:** the last word written wins (F4 pending), and a refusal is checked after all words are read.
- **Moved into the table, with their texts kept byte for byte:**
  - from the host: `audio_named`, `audio_word`, `qcomp_of`, `qblur_of`, `qpstep_of`, `pass2_cli_of`, `Pass2Cli`,
    `knob_what`, `knob_or_default`, `rate_word_into`, `PresetOpts`, `VIDEO_NAMES`, `AUDIO_NAMES`, `PASS2_KEYS`;
  - from the face: `export_args`, `export_audio_word`, `striaexportaacbitrate_refusal`, `export_plan_words`,
    `rate_words_check`, `rate_needs_h264`, `plan_check`, `export_preset_words`, `preset_plan_refusal`,
    `picked_preset_in_force`;
  - from the CLI: the export arms of `main`'s loop, `two_pass_of`'s refusals and `what`'s rows.
  nle_export.rs keeps `pub use export_core::words::...` names only where another crate imports them. tools/nle and
  nle_face call `words::parse`.
- **The run stays the host's:** `pass1_stats` and the stats file read stay in nle_export.rs and tools/nle. The parse
  only says what was asked.

**THE NEW CHOICE (default off):**
- Word: `crash-safe` (CLI `--crash-safe`), with `fragmented` as a second spelling for those who know the term.
- Help: "can be played while it is being written; safe if interrupted".
- `mp4` only: with `mkv` it is refused by name ("crash-safe needs mp4"; Matroska's own interrupted file is owed
  separately).
- The words of a stopped export already say what is kept (SR1406).

**The fit seam:** `Choice::estimate(ticks, tb, fmt)` is SR1365's `estimate`, answered from the parse before any run or
encoder: the video's kb/s from `bitrate`, PCM from the format, the container's boxes not counted, None for quality, QP
or still streams. A face asks "will it fit" before it starts. The call into usage_core stays owed (another line).

## 4. WHAT A FACE MUST SUPPLY TO RUN AN EXPORT FROM A TYPED WORD (the call table, for the bench)
1. `export_core::words::parse(&words, presets)`: `Choice`, or a `Refusal` to show. `presets`: `PRESETS` or the
   operator's table.
2. Optionally `choice.estimate(ticks, tb, Renderer::format())`: the bytes, for a fit check.
3. `let o = choice.options(tb)`, plus `chapters` (`Timeline::chapter_starts`), `reels` (`reels_colour`) and `audio_fmt`.
4. A `Files` impl: `create(name) -> File` (a `demux_core::build::Sink`: `write_at(off, bytes)`) and `remove(name)`.
   - A `crash-safe` movie needs only appends.
   - A progressive MP4, a WAV, a raw / Y4M file with its sidecar, and Matroska write below the end (sizes, headers,
     Cues).
5. A renderer: `timeline_core::render::Renderer::new(tl, range, src, src, Budget, Options)` over the face's `Source`
   (its decoders: STRIARENDER).
6. `let mut x = Export::new(files, o, tb)`, then `export_core::drive(&mut r, &mut src, &mut x, &mut progress)`, where
   `progress: FnMut(done, total) -> bool` and false stops.
7. `x.finish() -> Report`. On `Err(DriveFail)`, `x.stop(fail.why()) -> Left`, and the face shows `left.words()`.
8. Two-pass: the face runs step 6 once into `export_core::Discard` with a CBR H.264 at `bitrate` (its `PicStat`s), then
   again planned (`H264Opts::two_pass_stats`). This is the host's `pass1_stats` order; a face writes no `pass1/`
   directory.

## 5. THE PINS THAT MOVE (measured: 84 tests name an export parse, refusal or usage today)
- **The counts:**
  - handlers/stria/tests/nle.rs: 49 (export_plan_of, the preset tests, refusals, usage, aac rate);
  - tests/nle_export.rs: 11 (`qcomp_of`, `qblur_of`, `qpstep_of`, `pass2_cli_of`, `audio_word`, the table);
  - tools/nle/tests/cli.rs: 17 (refusals, usage, completions, presets);
  - nle_face.rs: 7 (entry words, hints, keeper).
- **Unchanged:** every sentence they pin stays byte-identical (F9: the typed spelling) EXCEPT the verdicts' changes.
- **What changes, listed old -> new at build with each test's name:**
  - F1, if h264: the CLI's default output;
  - F2: `--bitrate 0` is refused;
  - F3: the CLI's silent words are refused;
  - F4: either the face's keeper tests or the CLI's last-wins tests;
  - F5 / F7 / F8 / new: the face's usage line gains `mkv`, `scale N`, `range`, `pass2`, `bframes N`, `crash-safe`;
    `striafaceusageexact_export_usage_is_the_tables` and `cli_usage_lists_every_flag` read the table, so they move with
    it.
- **The moved functions' own unit pins** move into export_core tests with the same inputs and outputs.

## 6. PROOF
- **First, before any move (SR1418 step 1):** a corpus test in handlers/stria/tests pins today's answers, measured at
  the base and committed alone. It covers about 150 word lines through the face's `export_verb` (its message) and the
  CLI's argv (the `nle` binary's stderr and exit), every refusal in section 1 included.
- **After the move:** every corpus line answers the same, except the rows the verdicts change, which the corpus lists
  old -> new.
- **export_core `tests/words.rs`:**
  - every row parses its default and its range edges;
  - every refusal's sentence, in both spellings;
  - `parse(choice.words())` round-trips;
  - `estimate` equals `export_core::estimate` on the built Options for every rate row;
  - `crash-safe` sets `Options::fragmented`, and `crash-safe mkv` is refused.
- **Go-reds:**
  - a row's spelling dropped: the corpus reds;
  - a refusal sentence changed: its pin reds;
  - the CLI's own flag arm kept beside the table: a table-equality test (`FLAGS` == the table's `--` spellings) reds;
  - estimate off by a kb/s: reds.
- **Both faces drive the parse:**
  - a host test exports through `nle_face`'s `export crash-safe` and through `nle export --crash-safe`, and both files
    are fragmented and equal in samples;
  - `EntryFacts::export_words` == `words::completions`.
- **no_std:** export_core builds no_std, with a go-red.
- R143, as always.

## 7. COMMITS AND FILES
- **SR1418, `export_core: STRIAEXPORT-WORDS — ONE export word table and parse`.**
  - Step 1: the corpus pins (handlers/stria/tests/export_words_corpus.rs, new), committed alone.
  - Step 2: export_core `src/words.rs` (new; options.rs's `video_named_with` / `H264Opts` read by it), `tests/words.rs`.
- **SR1419, `stria: STRIAEXPORT-WORDS — both host roads on the table`.**
  - handlers/stria/src/nle_export.rs: the parsers deleted, re-exports kept where imported.
  - handlers/stria/src/nle_face.rs: the export word road onto `words::parse`; the deleted functions listed above.
  - tools/nle/src/main.rs: the export arms onto `words::parse`; `FLAGS`, usage and completions from the table.
  - The verdicts applied, and the corpus old -> new list.
- **SR1420, `docs: STRIAEXPORT-WORDS — the words a person uses`.**
  - `EntryFacts` from the table (the host's impl, nle_face.rs:10862 / :10871);
  - for-peter.md;
  - evidence `docs/dev/evidence/wave36-seat/striaexportwords/` (the inventory, the corpus, the call table);
  - export_core memory.md unchanged;
  - the one final run.
- Every commit: LEDGER rows at the end, gates, ledger-check, whole touched binaries.
- **Not touched:** unaos/crates (owed K), timeline_core (its `EntryFacts` seam and the preset rows as they are at the
  join base), demux_core.
- **Base:** the joined sha you send with the PASS (00eac8ae0's face core and 85672260e's render). I re-read
  `face::words` and `EntryFacts` there before step 2.

## 8. for-peter.md (the words a person can use to export; one line each, as help will read)
- `export [<folder>]`: export the marked range (all of it with `--all`) into a folder next to the project, or the one
  you name.
- `h264` / `png` / `i420` / `y4m` / `raw`: the picture: an H.264 movie (the default), or a PNG per frame, or raw frames.
- `wav` / `aac` / `aac:K` / `mp4` / `none`: the sound: a WAV file beside it (the default), AAC in the movie at 128 kb/s
  or at K, PCM in the movie, or no sound.
- `mkv`: a Matroska file instead of MP4.
- `crash-safe`: can be played while it is being written; safe if interrupted.
- `--preset web` / `archive` / `proxy` (or your own): a ready mix of the words above.
- `bitrate K`: aim at K kb/s; `crf N`: aim at a quality instead (lower is better, 23 is good).
- `two-pass`: look at the whole range first, then spend the bitrate where it is needed (needs `bitrate`).
- `qp N`: a fixed quality step when no bitrate or crf is given (26).
- `gop N`: a full picture every N frames (one a second by default).
- `scenecut [K]`: start a full picture at a cut; `aq [K]`: give flat areas more care.
- `bframes N`: let up to N pictures borrow from the next one (smaller files).
- `hrd`: keep the stream within a player's buffer (needs `bitrate`).
- `scale N`: make the picture N times smaller.
- `range IN..OUT`: export these frames or timecodes instead of the marked range.
- The expert's knobs for `two-pass` (`qcomp`, `cplxblur`, `qblur`, `qpstep`, `pass2 k=v,...`) and the CLI's
  `--pass 1|2 --stats <file>` stay in the full help.

## 9. DECISIONS I NEED
1. F1: one default h264, or keep png for the CLI.
2. F4: last written wins on both (my lean), or refuse on both.
3. F8: add `bframes N` now, or leave it owed.
4. The new word's name: `crash-safe` (my proposal, `fragmented` as its second spelling), or another.
