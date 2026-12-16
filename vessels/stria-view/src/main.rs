// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `stria-view` — Stria's editor vessel (NLE2, LEDGER SR201): a window over `stria::nle_face`.
//!
//! Like every vessel this binary is wiring and lifecycle only (facet-view's shape). It opens an EDL (or NLE1's
//! synthetic fixture), starts a Synapse, serves `stria::nle_face::serve` on it and summons ONE Quartzite tetra tree —
//! the editor surface over a transport row — through `Backend::new_tetra_vessel`, which Quartzite's `eval_tetra`
//! evaluates on AppKit (macOS) and GTK (`--features gtk`; no Qt). The headless witness drives the very same `Face` with
//! the same messages and prints one JSON line:
//!
//! ```text
//! stria-view <edl> [--fps N] --src REEL=<media> ...            # the window
//! stria-view --synth                                           # NLE1's two-source fixture
//! stria-view --synth --size 320x160 --do at:12:0,split,delete,undo [--out shot.rgba] [--labels]
//! ```
//! `--do`: comma-separated transport verbs (`stria::nle_face::VERBS`), `at:<tick>:<track>` (a click on that track at
//! that tick) and `ruler:<tick>` (a click on the ruler); STRIAFREEZEMORE (SR970): `freeze:<len>`, `freeze-all:<len>`, `title:<text>`, `retitle:<text>` (the word, a space, everything after the first `:`); STRIAFREEZETHREE (SR9029): `title-style:<key=value ...>`. NLE2B (SR208), the gestures as a face sends them:
//! `press:<x>:<y>` / `move:<x>:<y>` (surface pixels), `release` (at the last pointer: `BrowserButton` up + `BrowserClick`),
//! `key:<name>` (as GTK sends it: `BrowserKey`, plus `BrowserText` for a one-character key; `key:space` types a space; a Ctrl / Meta chord on c, v or a is GTK's `BrowserCopy` / `BrowserPaste` / `BrowserSelectAll`, and `rawkey:<name>` is always the `BrowserKey`: STRIAWITNESSGTKKEYS SR9405; `emptykey:<name>` is GTK on an empty OS clipboard: a paste chord sends nothing, any other name as `key:` (STRIAWITNESSEMPTYPASTE SR9428); `clip:empty` makes every later `key:` behave as `emptykey:`, `clip:text` (the default) restores it (STRIAWITNESSCLIPTEXT SR9444))
//! and `wheel:<n>` (n notches at the last pointer, n > 0 up = zoom in). The JSON line also carries `playing`, `rate`
//! and the selected clip as `clip: "<at>:<src_in>:<src_out>"`. NLE2c (SR217): `shift:<token>` / `alt:<token>` set
//! `MOD_SHIFT` / `MOD_ALT` in the `mods` of every press the token sends (NLE2-MODS SR306, as both faces send them: add to
//! the set / no snapping), `marquee:<x0>:<y0>:<x1>:<y1>` is a press, a move and the release, `key:Ctrl+a` /
//! `key:Meta+a` is the `BrowserSelectAll` both faces send for it, and the JSON line ends with the set's size `set`.
//! NLE3d (SR302): `transition:<track>:<idx>` clicks that transition's widget (selecting it; `delete`, `[` / `]` then edit
//! it), and the JSON line ends with `transition` (the selected one and its thumbnail's size, or `null`).
//! STRIATRANSITIONLENGTH (SR870): `dur:<n>` gives the selected transition exactly n ticks (timeline_core's `dur <n>` word).
//! STRIATRANSITIONMORE (SR956): `dur:HH:MM:SS:FF` gives it a timecode count (the EDL's one parser, at the timeline's fps).
//! STRIATRANSITIONNEXT (SR991): `dur:SS:FF` / `dur:MM:SS:FF` are the short forms (two-digit fields, padded to the four).
//! NLE4C (SR301): `meters` feeds the face's meters the tick at the playhead (what one played tick feeds); the JSON line
//! then ends `"meters":[{"track":<n>,"peak":<dBFS>,"rms":<dBFS>},...,{"track":"master",...}]`.
//! SURFACEID (SR332): `--two-surfaces` puts a second Surface ([`AUX_SURFACE`]) above the editor's in the tree, so the
//! editor's Surface is number 1 (quartzite's `tetra::SurfaceMap`) and the face is routed to it; every token's pointer
//! messages carry the editor's number, `aux:<token>` the aux Surface's, and the JSON line ends
//! `"presses":[[<surface>,<taken>],...]` (each press, the Surface it carried and whether the face took it).
//! NLE2-SPLIT (SR339): `--split` builds the two-Surface tree ([`split_tree`]: the preview Surface over the transport row,
//! the tracks Surface under it) and the face splits over them (`Face::on_surfaces`); the window runs it, and the witness
//! stamps tokens with the tracks Surface's number (`aux:<token>`: the preview's), its line ending
//! `"presses":[...],"surfaces":2,"fnvs":["<preview>","<tracks>"]` (`w` / `h` / `fnv` are the tracks blit's).
//! NLEHOSTSAVE (SR677): the face keeps the `<edl>` path (`Face::with_doc`); `save` (the Save button, `--do save`) writes it back through `edl::write`, and the JSON line carries `"dirty"` after `transition`.
//! NLEFACEEXPORT (SR694): `export` (the Export button, `--do export`) runs the face's export off its thread; while it runs the JSON line carries `"export":{"done":<n>,"total":<m>,"audio":"<word>"[,"pass":<k>,"passes":<n>][,"eta_secs":<s>][,"stalled_secs":<s>]}` (the keys: [`EXPORT_JSON_KEYS`]) after the other fields (the default line unchanged).
//! STRIARECENTFILES (SR884): a window's `<edl>` goes first in Principia's `stria.recent` (the last five, `nle_face::remember_doc`); `--do recent` ends the JSON line with `"recent":[...]` read from it (the witness never writes it).
//! STRIAPLAYAROUNDTOKEN (SR9427): `play-around:<pre>:<post>` is `play-around:<pre> <post>` (the two parts joined by a space onto the one word; the spaced form keeps working).
//! STRIATRACKCUTSPLITDO (SR9456): `track-cut-marks:split:<row>` / `track-cut-marks:<row>:split` send `track-cut-marks split <row>` (the pair joined, parsed by the face as typed text); an empty part is a bad token.
//! NLEFACEEXPORTJSONDOCOS (SR1118): every field of the line (its order, type, when it appears and the arc that added it) and the `--do` words are docs/dev/OS/05_USER_EXPERIENCE/stria-witness.md; the keys every line carries are [`WITNESS_KEYS`].

use bandy::{SMessage, Synapse};
use quartzite::tetra::{SurfaceMap, TetraNode};
use stria::nle::Sources;
use stria::nle_face::{self, EditorState, Face, Layout, PixelOrder, PREVIEW_SURFACE, SURFACE, TRACKS_SURFACE};
use timeline_core::{Timeline, edl};

struct Cli {
    edl: Option<String>,
    synth: bool,
    fps: u32,
    srcs: Vec<(String, String)>,
    size: (u32, u32),
    script: Option<String>,
    out: Option<String>,
    labels: bool,
    two: bool,
    split: bool,
    mute: bool, keys: Option<String>, served: bool, clips: bool, // STRIAKEYSCONFIG (SR9161): `--keys <file>` rebinds the face's key table (file tail); STRIAWITNESSWAITMORE (SR9237): `--served` runs the face's threads as `serve` does (file tail); STRIAWITNESSTIMELINE (SR9292): `--clips` prints the timeline object (file tail)
    keymap: Option<String>, // STRIAKEYBOARDMAP (SR886): `--keys MAP`, the key overlay text handed to `Face::with_keys` // fold: renamed keymap; `--keys` is SR9161's file (KEYMAP-TWO-TABLES)
    bin: bool, // STRIAPROJECTBIN (SR885): `--bin` puts the source bin Surface under the split tree's tracks (file tail)
    peak_cache: bool, // STRIAWAVEMULTI (SR9071): `--peak-cache` keeps each reel's peak table beside its media (file tail)
}

/// SURFACEID (SR332): the second Surface of `--two-surfaces` (no painter: a press on it must not reach the editor).
const AUX_SURFACE: &str = "stria.nle.aux";

const USAGE_HEAD: &str = "usage: stria-view <edl> [--fps N] --src REEL=<media|dir/frame_%04d.png> ... | --synth  [--size WxH] [--do SCRIPT] [--out shot.rgba] [--labels] [--two-surfaces | --split [--bin]] [--mute] [--presets] [--keys MAP] [--peak-cache | --no-peak-cache] [--keys FILE] [--keys-dump] [--served] [--clips]  (SCRIPT: "; // keeper fold SR10233: THE usage text is `usage()`: this head, then every SCRIPT_WORDS word (the keeper line's hand-written USAGE const, a second text, is gone; its notes: STRIAWITNESSWAIT (SR9222): wait[:export|proxy|normalize|loudness|thumbs]; STRIAWITNESSWAITMORE (SR9237): `--served`, and a wait bound of TICKS (digits, at least 1; default 3000); STRIAWITNESSWATCH (SR9255): `watch`, one idle reel-watch pass)

fn die(msg: String) -> ! {
    eprintln!("stria-view: {msg}");
    std::process::exit(1)
}

fn cli() -> Cli {
    let mut c = Cli { edl: None, synth: false, fps: 25, srcs: Vec::new(), size: (960, 540), script: None, out: None, labels: false, two: false, split: false, mute: false, keys: None, served: false, clips: false, keymap: None, bin: false, peak_cache: false };
    let mut a = std::env::args().skip(1); let mut peak_off = false; // STRIAWAVECACHEPREF (SR9098): `--no-peak-cache` wins over the preference for one run (file tail)
    while let Some(arg) = a.next() {
        match arg.as_str() {
            "--synth" => c.synth = true,
            "--labels" => c.labels = true,
            "--two-surfaces" => c.two = true,
            "--split" => c.split = true,
            "--mute" => c.mute = true, "--paint-ms" => {} // NLEPLAYAUDIO (SR676): the window plays no sound
            "--bin" => c.bin = true, // STRIAPROJECTBIN (SR885): the source bin Surface (with --split)
            "--peak-cache" => c.peak_cache = true, // STRIAWAVEMULTI (SR9071): the peak table cached beside each reel's media (opt-in)
            "--no-peak-cache" => peak_off = true, // STRIAWAVECACHEPREF (SR9098): no peak cache this run, whatever the preference says
            "--served" => c.served = true, // STRIAWITNESSWAITMORE (SR9237): the witness face runs `Face::serve_threads` (file tail)
            "--clips" => c.clips = true, // STRIAWITNESSTIMELINE (SR9292): the whole timeline as data (file tail)
            "--fps" => c.fps = a.next().and_then(|s| s.parse().ok()).unwrap_or_else(|| die(usage())),
            "--size" => {
                let v = a.next().unwrap_or_default();
                let (w, h) = v.split_once('x').unwrap_or_else(|| die(usage()));
                c.size = (w.parse().unwrap_or(960), h.parse().unwrap_or(540));
            }
            "--src" => {
                let v = a.next().unwrap_or_else(|| die(usage()));
                let (r, p) = v.split_once('=').unwrap_or_else(|| die(usage()));
                c.srcs.push((r.to_string(), p.to_string()));
            }
            "--presets" => { print!("{}", presets_text()); std::process::exit(0) } // STRIAEXPORTPRESETS (SR871): the export presets, one line each, on stdout (file tail)
            "--do" => c.script = a.next(),
            "--out" => c.out = a.next(), "--keys" => c.keys = a.next(), // STRIAKEYSCONFIG (SR9161)
            "--help" | "-h" => {
                eprintln!("{}", usage());
                std::process::exit(0);
            }
            _ if !arg.starts_with('-') => c.edl = Some(arg),
            _ => die(usage()),
        }
    }
    if (c.edl.is_none() && !c.synth) || (c.two && c.split) || (c.bin && !c.split) { // STRIAPROJECTBIN (SR885): the bin rides the split tree
        die(usage());
    }
    c.peak_cache = !peak_off && (c.peak_cache || peak_cache_pref()); // STRIAWAVECACHEPREF (SR9098): the flag OR the saved preference, unless --no-peak-cache (file tail)
    c
}

/// The timeline and its media: the EDL's reels each from its `--src` (tools/nle's flag), or the synthetic fixture.
fn load(c: &Cli) -> (Timeline, Sources) {
    let Some(path) = c.edl.as_deref() else { return nle_face::synth_fixture() };
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| die(format!("{path}: {e}")));
    let tl = edl::parse(&text, c.fps).unwrap_or_else(|e| die(format!("{path}: {e}")));
    let mut sources = Sources::new(&tl); if c.peak_cache { if let Some(d) = stria::nle::peak_user_dir(std::env::var_os("XDG_CACHE_HOME"), std::env::var_os("HOME")) { stria::nle::prune_peak_dir(&d, stria::nle::PEAK_DIR_BUDGET); } } // STRIAWAVECACHEPRUNE (SR9123): the per-user peak dir pruned once at start (nle.rs file tail)
    nle_face::add_doc_reels(&mut sources, &tl, std::path::Path::new(path), &c.srcs.iter().map(|(r, p)| (r.clone(), p.into())).collect::<Vec<(String, std::path::PathBuf)>>(), c.peak_cache.then(|| stria::nle::peak_user_dir(std::env::var_os("XDG_CACHE_HOME"), std::env::var_os("HOME")))).unwrap_or_else(|e| die(e)); // STRIAWATCHRELINKSAVE (SR9931) / STRIARECENTMEDIAPATH (SR10081): `--src` first, then the document's `* UNA MEDIAPATH` files, chained inside the walk; STRIARECENTOPEN (SR9816): THE reel walk, lifted into nle_face so `open-recent` walks it too (its texts are the ones this fn died with: --src by reel, a `%0Nd` sequence, the document's `* UNA SEQPATH`, else `no --src for reel <reel>`)
    (tl, sources)
}

/// THE editor tree, declared once: the editor surface over the transport row. Every button fires
/// `SMessage::Input { target: SURFACE, text: <verb> }`.
fn editor_tree() -> TetraNode {
    editor_tree_for(false)
}

/// SURFACEID (SR332): the editor tree, with `two` a second Surface ([`AUX_SURFACE`]) first, above the editor's.
fn editor_tree_for(two: bool) -> TetraNode {
    let aux = two.then(|| TetraNode::Surface { id: AUX_SURFACE.into() });
    TetraNode::VStack(aux.into_iter().chain([TetraNode::Surface { id: SURFACE.into() }, transport()]).collect())
}

/// A `--do` token as the messages the window would send.
fn token(face: &mut Face, tok: &str) -> Option<Vec<SMessage>> {
    script_word(tok)?; // NLEFACEWITNESSTABLEDRIVENPARSER (SR1129) / NLEFACEWITNESSVERBSINTABLE (SR1132): ONE gate, the table and the verbs through script_word, the arms below parse the values (file tail); keeper fold SR10233: in force over the keeper line's parser, every word it takes in the table
    let num = |s: &str| s.parse::<i64>().ok();
    let px = |s: &str| s.parse::<f64>().ok();
    let l: Layout = face.layout();
    let (lx, ly) = face.pointer().unwrap_or((0.0, 0.0));
    for (prefix, bit) in [("shift:", bandy::MOD_SHIFT), ("alt:", bandy::MOD_ALT)] {
        if let Some(rest) = tok.strip_prefix(prefix) {
            let mut out = token(face, rest)?;
            for m in &mut out {
                if let SMessage::BrowserButton { down: true, mods, .. } = m {
                    *mods |= bit;
                }
            }
            return Some(out);
        }
    }
    if matches!(tok, "key:Ctrl+a" | "key:Meta+a") {
        return Some(vec![SMessage::BrowserSelectAll]);
    } if let Some(m) = striapastekeys_token(tok) { return Some(m); } if let Some(m) = striawitnessemptypaste_token(face, tok) { return Some(m); } // STRIAPASTEKEYS (SR921): `key:Ctrl+c` / `key:Ctrl+v` (and Meta) are the BrowserCopy / BrowserPaste the surfaces send (file tail); STRIAWITNESSEMPTYPASTE (SR9428): emptykey:<name> (file tail)
    if let Some(name) = tok.strip_prefix("key:").or_else(|| tok.strip_prefix("rawkey:")) {
        let (key, text) = if name == "space" { (name, " ") } else { (name, name) };
        let mut out = vec![SMessage::BrowserKey(key.to_string())];
        if text.chars().count() == 1 {
            out.push(SMessage::BrowserText(text.to_string()));
        }
        return Some(out);
    }
    if let Some(tc) = tok.strip_prefix("goto=") { return Some(vec![SMessage::Input { target: SURFACE.into(), text: format!("goto {tc}") }]); } let parts: Vec<&str> = tok.split(':').collect(); // STRIADROPFRAMEFACE (SR9078): `goto=<tc>` carries a timecode's colons verbatim
    let one = match parts.as_slice() {
        ["at", t, row] => {
            let (row, t) = (row.parse().ok()?, num(t)?); face.show_row(row); let (x, y) = face.layout().point(row, t); // STRIASCROLLFOLLOWAT (SR9415): a row scrolled out of view is shown first (a no-op when it shows or the rows fit)
            SMessage::BrowserClick(x, y, 0)
        }
        ["transition", t, i] => {
            let (t, i) = (t.parse::<usize>().ok()?, i.parse::<usize>().ok()?); let _ = face.state.timeline.tracks.get(t)?.transitions.get(i)?; face.show_row(t); let l = face.layout(); // STRIASCROLLFOLLOWATTRANS (SR9431): a hidden row is shown first (a no-op when it shows or the rows fit)
            let (x0, y0, x1, y1) = l.transition_rect(t, face.state.timeline.tracks.get(t)?.transitions.get(i)?);
            SMessage::BrowserClick((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0, 0)
        }
        ["ruler", t] => SMessage::BrowserClick(l.x_of(num(t)?) as f64 + 0.5, l.ruler_y as f64 + 1.0, 0),
        ["press", x, y] => SMessage::BrowserButton { down: true, x: px(x)?, y: px(y)?, mods: 0, surface: 0 },
        ["move", x, y] => SMessage::BrowserMouseMove(px(x)?, px(y)?, 0),
        ["release"] => return Some(vec![SMessage::BrowserButton { down: false, x: lx, y: ly, mods: 0, surface: 0 }, SMessage::BrowserClick(lx, ly, 0)]),
        ["marquee", x0, y0, x1, y1] => {
            let (x0, y0, x1, y1) = (px(x0)?, px(y0)?, px(x1)?, px(y1)?);
            return Some(vec![
                SMessage::BrowserButton { down: true, x: x0, y: y0, mods: 0, surface: 0 },
                SMessage::BrowserMouseMove(x1, y1, 0),
                SMessage::BrowserButton { down: false, x: x1, y: y1, mods: 0, surface: 0 },
                SMessage::BrowserClick(x1, y1, 0),
            ]);
        }
        ["wheel", n] => SMessage::BrowserScroll(0.0, -nle_face::WHEEL_STEP * px(n)?, 0),
        [v] if nle_face::VERBS.contains(v) => SMessage::Input { target: SURFACE.into(), text: v.to_string() },
        ["select-here", k, "alone"] => SMessage::Input { target: SURFACE.into(), text: format!("select-here {k} alone") }, // STRIASELECTHEREKINDALONE (SR9828): `select-here:video:alone` (the arg arm takes one arg only)
        [v @ ("top" | "tail" | "top-ripple" | "tail-ripple" | "extend-in" | "extend-out" | "extend-in-ripple" | "extend-out-ripple")] => SMessage::Input { target: SURFACE.into(), text: v.to_string() }, // STRIAEXTENDRIPPLE (SR9249): and the ripple extend words; STRIATOPTAILKEYS (SR9232): and the extend words; STRIATOPTAIL (SR9213): the trim-to-playhead words (timeline_core editor.rs file tail), typed words with no button
        [w @ ("kind" | "ease" | "clip-pick" | "transition-pick" | "select-here" | "marker-every" | "key-for" | "words" | "key-of" | "dur" | "gap" | "track+" | "track-" | "pan" | "help" | "opacity" | "tc" | "history" | "close-gaps" | "proxy" | "recover" | "undo" | "redo" | "target" | "pan-key" | "opacity-key" | "fill-gaps" | "fill-gaps-before" | "doc-info" | "gaps" | "seqrate" | "export-up" | "export-down" | "seq-holes" | "export-drop" | "opacity-ease" | "keys-save" | "keys-save!" | "keys-load" | "seq-retry" | "find-clip" | "label" | "select-label" | "clip-name" | "stats" | "fade-both" | "snapshot" | "snapshot-restore" | "snapshot-drop" | "split-every" | "split-count" | "swap-next" | "swap-prev" | "move-here" | "duration" | "play-around" | "replace" | "select-short" | "select-gaps-short" | "used" | "copy-here" | "track-clear" | "track-clear-after" | "track-clear-before" | "clips-to" | "attrs-paste" | "marker-move" | "track-clear-marks" | "play-around" | "track-cut-marks" | "fill-gap" | "fill-gap-before" | "select-same-attrs" | "source-select" | "marker-pick" | "grade-slider" | "open-recent"), arg @ ..] if arg.len() == 1 || (*w == "marker-move" && arg.len() == 4) => SMessage::Input { target: SURFACE.into(), text: format!("{w} {}", arg.join(":")) }, ["color", b, c, s] => SMessage::Input { target: SURFACE.into(), text: format!("color {b} {c} {s}") }, [w @ ("export-preset-run" | "export-preset-save" | "export-preset-drop"), name] => SMessage::Input { target: SURFACE.into(), text: format!("export-preset {} {name}", &w["export-preset-".len()..]) }, // STRIACOLORLIFT (SR869): `color:<b>:<c>:<s>` (file tail); STRIATRANSITIONLENGTH (SR870): `dur:7`; STRIAOPACITYFACE (SR898): `opacity:50`; STRIAAUTOSAVEKEEPREAD (SR933): `recover:1` (file tail); NLETRANSITIONFACE (SR691): `kind:W007`, `ease:in`; STRIAINSERTMARKSKEYSNEXT (SR985): `target:V2`; STRIAOPACITYKEYSFACE (SR9085): `opacity-key:40`; STRIASEQFACE (SR9088): `seqrate:12`, `seqrate:25/2`; STRIAEXPORTNAMES (SR9124): `export-up:2` / `export-down:1`; STRIAEXPORTREORDERKEY (SR9142): `export-drop:2`; STRIAOPACITYEASE (SR9192): `opacity-ease:hold`; STRIAKEYSLIVE (SR9195): `keys-save:<path>` / `keys-load:<path>`; STRIASEQHOLESALL (SR9194): `seq-retry:all`; STRIACLIPFIND (SR9211): `find-clip:B`; STRIACLIPLABEL (SR9203): `label:red`, `select-label:red`; STRIAEXPORTPRESETDIR (SR9218): `export-preset-run:<name>` runs a preset by name; STRIACLIPNAME (SR9221): `clip-name:Intro` (`clip-name:` clears); STRIATIMELINEINFO (SR9228): `stats:B`; STRIAFADEBOTH (SR9233): `fade-both:2`; STRIAEXPORTPRESETWITNESS (SR9234): `export-preset-save:<name>` / `export-preset-drop:<name>` through the same face words; STRIASNAPSHOTFACE (SR9258): `snapshot:a`, `snapshot-restore:a`, `snapshot-drop:a`; STRIASPLITEVERY (SR9259): `split-every:4` (ticks); STRIASPLITCOUNT (SR9277): `split-count:3`; STRIACLIPSWAPSYNC (SR9279): `swap-next:sync` / `swap-prev:sync`; STRIAMOVETOPLAYHEAD (SR9287): `move-here:end`; STRIACLIPDURATION (SR9286): `duration:15`; STRIAPLAYAROUNDMORE (SR9294): `play-around:3`; STRIAREPLACELINKED (SR9298): `replace:all`; STRIASELECTSHORT (SR9296): `select-short:5`, `select-gaps-short:5` (ticks: `:` splits tokens); STRIASOURCEUSED (SR9316): `used:all`; STRIAPASTEHERE (SR9318): `copy-here:insert`; STRIATRACKCLEAR (SR9321): `track-clear:1` (a row); STRIATRACKCLEARSIDE (SR9359): `track-clear-after:1`, `track-clear-before:1` (a row); STRIACLIPSTOTRACK (SR9381): `clips-to:V2`; STRIAATTRSCLIPKEYS (SR9384): `attrs-paste:gain`; STRIAMARKERMOVE (SR9385): `marker-move:20`; STRIATRACKCLEARMARKS (SR9380): `track-clear-marks:1` (a row); STRIAPLAYAROUNDLEN (SR9395): `play-around:5`; STRIAMARKERMOVETC (SR9401): `marker-move:00:00:00:20`; STRIATRACKCUTMARKS (SR9407): `track-cut-marks:1` (a row); STRIAGAPSNOTEALL (SR9437): `gaps:all`; STRIAMARKEREVERY (SR9459): `marker-every:<n>`; STRIADOCINFOPATH (SR9475): `doc-info:path`; STRIAFILLGAPSPARTIAL (SR9470): `fill-gaps:partial`; STRIASELECTHEREKIND (SR9496): `select-here:video`; STRIAFILLGAPPARTIAL (SR9498): `fill-gap:partial`; STRIAKEYOF (SR9502): `key-of:<key name>` (a key name holds no colon); STRIASELECTSAMEFAMILY (SR9503): `select-same-attrs:gain`; STRIACLIPPICK (SR9509): `clip-pick:<n>`; STRIASOURCESELECT (SR9510): `source-select:B`; STRIAMARKERPICK (SR9511): `marker-pick:2`; STRIAGRADESLIDER (SR9986): `grade-slider:bright`; STRIARECENTOPEN (SR9816): `open-recent:2`
        ["close-gaps", "keep", s @ ("all" | "sync")] => SMessage::Input { target: SURFACE.into(), text: format!("close-gaps keep {s}") }, // STRIAGAPSKEEPALL (SR9829): `close-gaps:keep:all` / `close-gaps:keep:sync`
        ["export-again", form] => SMessage::Input { target: SURFACE.into(), text: format!("export-again {form}") }, // STRIAEXPORTAGAINSNAPSHOT (SR9887): `export-again:as-exported` replays the timeline the last export rendered (any other form: the face's usage line)
        [w @ ("duration-" | "duration+"), "ripple"] => SMessage::Input { target: SURFACE.into(), text: format!("{w} ripple") }, // STRIACLIPDURSTEPRIPPLE (SR9878): `duration+:ripple` / `duration-:ripple`
        [w @ ("insert" | "overwrite" | "insert-all"), reel, a, b] => SMessage::Input { target: SURFACE.into(), text: format!("{w} {reel} {a} {b}") }, // STRIAINSERTOVERWRITE (SR852): `insert:A:13:23` (frames: `:` is the token separator); STRIAGAPCLOSE (SR857): `gap:5`; STRIATRACKADDREMOVE (SR856): `track+:audio`, `track-:V2`
        ["track-gain", db] => SMessage::Input { target: SURFACE.into(), text: format!("track-gain {db}") }, // STRIATRACKGAIN (SR864): `track-gain:-6`
        ["gain", db] => SMessage::Input { target: SURFACE.into(), text: format!("gain {db}") }, // STRIACLIPGAINSET (SR9815): `gain:-6` / `gain:-3.5` the selection's gain (a dB holds no `:`, so the part passes verbatim)
        ["crop", l, t, r, b] => SMessage::Input { target: SURFACE.into(), text: format!("crop {l} {t} {r} {b}") }, // STRIACROP (SR867): `crop:250:0:250:0`, the selected clip's crop
        [w] if w.starts_with("crop-") => SMessage::Input { target: SURFACE.into(), text: w.to_string() }, // STRIACROPFACE (SR900): `crop-l+` ... `crop-b-`, one side of the selection's crop by a step
        ["pip", x, y] => SMessage::Input { target: SURFACE.into(), text: format!("pip {x} {y}") }, ["pip", "off"] => SMessage::Input { target: SURFACE.into(), text: "pip off".into() }, ["scale", n] => SMessage::Input { target: SURFACE.into(), text: format!("scale {n}") }, ["pip", c @ ("tl" | "tr" | "bl" | "br" | "left" | "right" | "up" | "down" | "key" | "unkey" | "prev" | "next" | "ease")] => SMessage::Input { target: SURFACE.into(), text: format!("pip {c}") }, // STRIAXFORMPRESETS (SR938): `pip:tl` ... the corner presets; STRIAPOSITIONSCALE (SR879): `pip:725:725` / `pip:off` / `scale:250`, the selected clip's placement (bare `pip` is a VERBS word); STRIATCSET (SR908): `tc:frames` sets the readout; STRIAUNDOHISTORYDRAG (SR912): `history:<n>`; STRIAGAPSALLTRACKS (SR929): `close-gaps:all`; STRIAUNDOJUMP (SR934): `undo:<n>` / `redo:<n>`; STRIAXFORMMORE (SR975): `pip:left` ... the nudge words; STRIAXFORMKEYSEASE (SR9070): `pip:ease` cycles, `pip:ease:inout` sets (the x y arm)
        ["dur", h, m, s, f] => SMessage::Input { target: SURFACE.into(), text: format!("dur {h}:{m}:{s}:{f}") }, // STRIATRANSITIONMORE (SR956): `dur:00:00:00:07`
        ["mark", name] => SMessage::Input { target: SURFACE.into(), text: format!("mark {name}") }, // STRIAMARKERSMORE (SR966): `mark:<name>` names / renames the playhead's marker
        [w @ ("mute" | "solo"), ch] => SMessage::Input { target: SURFACE.into(), text: format!("{w} {ch}") }, // STRIATRACKGAINKEYSNEXT (SR983): `mute:A2` / `solo:V1` toggle the named track
        ["dur", t @ ..] if (2..=3).contains(&t.len()) => SMessage::Input { target: SURFACE.into(), text: format!("dur {}", t.join(":")) }, // STRIATRANSITIONNEXT (SR991): `dur:00:07`, `dur:00:00:07`
        ["track-gain", ch, db] => SMessage::Input { target: SURFACE.into(), text: format!("track-gain {ch} {db}") }, // STRIATRACKGAINTHREE (SR9024): `track-gain:A2:-6` the named track
        [w @ ("track-gain-" | "track-gain+"), ch] => SMessage::Input { target: SURFACE.into(), text: format!("{w} {ch}") }, // STRIATRACKGAINTHREE (SR9024): `track-gain-:A2` / `track-gain+:V1`
        ["env", db] => SMessage::Input { target: SURFACE.into(), text: format!("env {db}") }, // STRIAGAINENVELOPE (SR9047): `env:-6` a gain point at the playhead
        ["seq", reel, pat @ ..] => SMessage::Input { target: SURFACE.into(), text: format!("seq {reel} {}", token_text(pat)) }, // STRIASEQIMPORT (SR9122): `seq:SHOT:<dir>/f_%04d.png@12` (a `:` in the path survives)
        ["seq-relink", reel, pat @ ..] => SMessage::Input { target: SURFACE.into(), text: format!("seq-relink {reel} {}", token_text(pat)) }, // STRIASEQRELINK (SR9174): `seq-relink:SHOT:<dir>/f_%04d.png` (a `:` in the path survives)
        [w @ ("transition-all" | "transition-none"), args @ ..] => SMessage::Input { target: SURFACE.into(), text: std::iter::once(*w).chain(args.iter().copied()).collect::<Vec<&str>>().join(" ") }, // STRIATRANSITIONALL (SR9217): `transition-all:W001:6`, `transition-none`
        [w @ ("bin-sort" | "bin-filter"), rest @ ..] => SMessage::Input { target: SURFACE.into(), text: format!("{w} {}", token_text(rest)).trim_end().to_string() }, // STRIABINSORT (SR9214): `bin-sort:dur`, `bin-filter:shot` (bare: cycle / clear)
        [v @ ("gap-select" | "gap-close" | "gap-next" | "gap-prev")] => SMessage::Input { target: SURFACE.into(), text: v.to_string() }, // STRIAGAPWORDS (SR9289): the gap words, no button
        ["duration", n, "ripple"] => SMessage::Input { target: SURFACE.into(), text: format!("duration {n} ripple") }, // STRIADURATIONFACE (SR9302): `duration:15:ripple`
        ["play-around", pre, post] if !pre.is_empty() && !post.is_empty() => SMessage::Input { target: SURFACE.into(), text: format!("play-around {pre} {post}") }, // STRIAPLAYAROUNDTOKEN (SR9427): `play-around:1:3` = `play-around:1 3`, joined by a space onto the one word
        [w @ "track-cut-marks", a, b] if !a.is_empty() && !b.is_empty() => SMessage::Input { target: SURFACE.into(), text: format!("{w} {a} {b}") }, // STRIATRACKCUTSPLITDO (SR9456): `track-cut-marks:split:1` / `track-cut-marks:1:split` (the face parses the pair; an empty part stays a bad token)
        ["play-around", arg @ ..] if arg.len() > 1 => SMessage::Input { target: SURFACE.into(), text: format!("play-around {}", token_text(arg)) }, // STRIAPLAYAROUNDTC (SR9465): `play-around:00:00:00:12` (the token splits on `:`: the parts join back)
        ["clip-name", rest @ ..] if rest.len() > 1 => SMessage::Input { target: SURFACE.into(), text: format!("clip-name {}", token_text(rest)) }, // STRIACLIPNAMEQUOTEFOLD (SR9888): `clip-name:a:b` names the clip `a:b` (file tail)
        ["mark", rest @ ..] if rest.len() > 1 => SMessage::Input { target: SURFACE.into(), text: format!("mark {}", token_text(rest)) }, // STRIAMARKERSTOKENQUOTE (SR9894): `mark:a:b` names / renames the marker `a:b` (file tail)
        ["marker-every", h, m, sec, fr] => SMessage::Input { target: SURFACE.into(), text: format!("marker-every {h}:{m}:{sec}:{fr}") }, // STRIAMARKEREVERYTC (SR9489): `marker-every:00:00:02:12` (the `:` split gives four parts, joined back)
        ["split-every", h, m, sec, fr] => SMessage::Input { target: SURFACE.into(), text: format!("split-every {h}:{m}:{sec}:{fr}") }, // STRIASPLITEVERYTCWITNESS (SR9923): `split-every:00:00:00:04` (the `:` split gives four parts, joined back)
        ["find", q] => SMessage::ConsoleInput(q.to_string()), // NLE5DKEYSHELP (SR744) / NLE5DKEYSHELPBUTTON (SR765): the keys help word and button; STRIAHELPMORE (SR977): `find:<q>` the bar field's Enter
        _ => return None,
    };
    Some(vec![one])
}

/// The script through `Face::on`, token by token; the errors it met.
fn drive(face: &mut Face, script: &str) -> Vec<String> {
    drive_on(face, script, None, &mut Vec::new())
}

/// SURFACEID (SR332): [`drive`] on a two-surface tree: `surfaces` = (the editor's number, the aux Surface's); each
/// token's pointer messages are stamped with the editor's (`aux:<token>`: the aux one's), and each press is recorded in
/// `presses` as (its Surface, whether the face took it).
fn drive_on(face: &mut Face, script: &str, surfaces: Option<(u32, u32)>, presses: &mut Vec<(u32, bool)>) -> Vec<String> {
    let mut errors = Vec::new(); let mut clip_empty = false; // STRIAWITNESSCLIPTEXT (SR9444): clip:empty / clip:text (file tail)
    for tok in script.split(',').filter(|t| !t.is_empty()) {
        let (tok, aux) = match tok.strip_prefix("aux:") { Some(rest) => (rest, true), None => (tok, false) };
        match if tok == "meters" { face.feed_meters(face.state.playhead, 1); Some(Vec::new()) } else { striawitnesscliptext_token(face, tok, &mut clip_empty).or_else(|| tick_token(face, tok)).or_else(|| recent_token(tok)).or_else(|| bin_token(face, tok)).or_else(|| nudge_token(tok)).or_else(|| binmore_token(face, tok)).or_else(|| binthree_token(face, tok)).or_else(|| source_token(face, tok)).or_else(|| striasourceselectbin_token(face, tok)).or_else(|| wait_token(face, tok, &mut errors)).or_else(|| watch_token(face, tok, &mut errors)).or_else(|| token(face, tok)).or_else(|| word_token(tok)) } { // STRIAINFOREELHOVERDELAY (SR789): `tick:<n>` steps the face clock n times (file tail); STRIAPROJECTBIN (SR885): `bin:<row>` clicks the bin (file tail); STRIANUDGEMORE (SR944): the nudge words (file tail); STRIAFREEZEMORE (SR970): `freeze:<len>` / `title:<text>` ... (file tail); STRIABINMORE (SR976): `binsize:<w>:<h>` / `binwheel:<n>` (file tail); STRIABINTHREE (SR9025): `binpress` / `binmove` / `binrelease` (file tail); STRIASOURCEVIEWER (SR9045): `source:<reel>` / `binload:<row>` (file tail); STRIAWITNESSWAIT (SR9222): `wait[:<kind>]` drives the face clock until that work ends (file tail); STRIAWITNESSWATCH (SR9255): `watch` runs one idle reel-watch pass now (file tail); STRIAWITNESSCLIPTEXT (SR9444): clip:empty / clip:text (file tail); STRIASOURCESELECTBIN (SR9903): `binselect:<row>` (file tail)
            Some(ms) => {
                for mut m in ms {
                    if let (Some((editor, other)), Some(s)) = (surfaces, m.surface_mut()) {
                        *s = if aux { other } else { editor };
                    }
                    if let SMessage::BrowserButton { down: true, surface, .. } = m {
                        presses.push((surface, face.takes(&m)));
                    }
                    face.on(&m);
                }
            }
            None => errors.push(format!("bad token {tok}")),
        }
        if let Some(e) = face.notes.error.take() {
            errors.push(e);
        }
    }
    errors
}

/// The headless witness: the script through `Face::on`, then the last frame's facts as one JSON line.
fn witness(c: &Cli, mut face: Face) -> i32 {
    let map = SurfaceMap::of(&tree(c));
    let surfaces = if c.split {
        Some((map.number(TRACKS_SURFACE).unwrap_or(1), map.number(PREVIEW_SURFACE).unwrap_or(0)))
    } else {
        c.two.then(|| (map.number(SURFACE).unwrap_or(0), map.number(AUX_SURFACE).unwrap_or(0)))
    };
    let mut presses = Vec::new();
    if c.served { face.serve_threads(); } let mut errors = drive_on(&mut face, c.script.as_deref().unwrap_or(""), surfaces, &mut presses); // STRIAWITNESSWAITMORE (SR9237): `--served` threads the scans as `serve` does (file tail)
    let t0 = std::time::Instant::now(); let blits = face.frames(); let paint = paint_ms_json(paint_ms_on(), t0.elapsed()); // STRIAPERFPAINTBUDGET (SR890): the wall time of the one repaint `serve` pays (file tail)
    let fnvs = blits_json(c, &blits);
    let Some(SMessage::SurfaceBlit { width, height, pixels, .. }) = blits.into_iter().filter(|m| !matches!(m, SMessage::SurfaceBlit { url, .. } if url == nle_face::BIN_SURFACE)).last() else { return 1 }; // STRIAPROJECTBIN (SR885): w / h / fnv stay the tracks blit's with --bin
    if let Some(e) = face.notes.error.take() {
        errors.push(e);
    }
    if let Some(out) = &c.out {
        if let Err(e) = std::fs::write(out, &pixels) {
            eprintln!("stria-view: {out}: {e}");
            return 1;
        }
    }
    let st = &face.state;
    let clips: usize = st.timeline.tracks.iter().map(|t| t.clips.len()).sum();
    let sel = st.selection.map(|(t, i)| format!("\"{t}:{i}\"")).unwrap_or_else(|| "null".into());
    let clip = st.selected().map(|c| format!("\"{}:{}:{}{}\"", c.at, c.src_in, c.src_out, if c.rate_q16 == 0x1_0000 { String::new() } else { format!(":{}", c.rate_q16) })).unwrap_or_else(|| "null".into()); // STRIACLIPSPEED (SR829): `:<rate_q16>` only at a rate other than 1x
    let err = json_str(&errors.join("; ")); // STRIAWITNESSESCAPE (SR9283): JSON-escaped through the one escape fn (file tail)
    let meters = meters_json(c, &face) + &help_json(&face) + &snap_json(&face) + &tc_json(&face) + &help_search_json(&face) + &info_json(&face) + &clipped_json(&face) + &autosaved_json(&face) + &held_json(&face) + &slip_json(&face) + &note_json(&face) + &reverse_json(&face) + &loop_json(&face) + &snapshots_json(&face) + &rows_json(&face); // STRIAAUTOSAVECAP (SR913): `"autosaved":true` while this session's autosave stands (file tail); NLE5DKEYSHELP (SR744): `"help":true` while the keys help shows (file tail); STRIASNAPMORE (SR952): `"snap":false` while the drag snap default is off (file tail); STRIASLIPVIEWMORE (SR946): `"slip":"WxH"` while a slip / slide pair shows (file tail); STRIAPANNEXT (SR994): `"note":"<text>"` while a note stands (file tail); STRIASPEEDREVERSE (SR9067): `"reverse":true` only for a reversed selected clip (file tail); STRIASTATSMORE (SR9252): the `"stats"` object, always (file tail); STRIAPLAYLOOP (SR9253): `"loop":true` while the loop is on (file tail); STRIASNAPSHOTFACE (SR9258): `"snapshots":[...]` while the store is not empty (file tail); STRIATRACKHEIGHT (SR9290): `"rows":<px>` off the default row height (file tail); STRIALOOPMARKSPAINT (SR9349): `"loop":true` while loop-marks repeats (file tail); SR9837 COMPOSED: SR9253 STRIAPLAYLOOP and SR9349 STRIALOOPMARKSPAINT each appended loop_json, one call kept (the key was doubled); SR9268 STRIAWITNESSNOTE's second note_json dropped from the export line below, SR994's call kept
    let stats = stats_json(&face); let presses = presses_json(c, &presses); let export = export_json(&face) + &range_json(&face) + &reel_json(&face) + &bin_json(c, &face) + &recent_json(c) + &frame_json(&face) + &markers_json(&face) + &color_json(&face) + &paint + &proxy_json(&face) + &queued_json(&face) + &queue_json(&face) + &bin_top_json(c, &face) + &source_json(&face) + &watch_json(&face) + &scan_json(&face) + &presets_json(&face) + &label_json(&face) + &bin_header_json(c, &face) + &clips_json(c.clips, &face); // STRIACOLORLIFT (SR869): the selected clip's grade (file tail); STRIAPROXYBUTTONS (SR930): the reels with an attached proxy (file tail); NLEFACEEXPORT (SR694): the running export's reading (file tail); NLE5DEXPORTRANGE (SR717): the marks' range (file tail); STRIAINFOREEL (SR743): the selected reel (file tail); STRIAEXPORTFRAME (SR830): the saved frame (file tail); STRIAMARKERS (SR835): the markers (file tail); STRIAPROJECTBIN (SR885): the bin's rows with --bin (file tail); STRIAEXPORTQUEUEMORE (SR971): the waiting count (file tail); STRIASOURCEVIEWER (SR9045): the loaded source (file tail); STRIASTALEWITNESS (SR9209): the last ended scan's stale verdict (file tail); STRIAEXPORTPRESETDIR (SR9218): the document's export presets (file tail); STRIACLIPLABELMORE (SR9227): the primary clip's label (file tail); STRIAWITNESSNOTE (SR9268): the face note while one stands (file tail); STRIABINHEADERTOKEN (SR9269): `"header":true` while the bin's header shows (file tail); STRIAWITNESSTIMELINE (SR9292): the timeline object under `--clips` (file tail); STRIAEXPORTQUEUEREORDER (SR9922): the waiting entries in order (file tail); keeper fold SR10233: `stats` (STRIASTATSMORE SR9252, on every line) moves up beside `dirty`, so the always-present keys come first, as WITNESS_KEYS lists them
    witness_out(format!( // NLEFACEEXPORTJSONDOCOS (SR1118): the one writer
        "{{\"playhead\":{},\"tracks\":{},\"clips\":{},\"selection\":{sel},\"clip\":{clip},\"playing\":{},\"rate\":{},\"undo\":{},\"redo\":{},\"zoom\":{},\"w\":{width},\"h\":{height},\"fnv\":\"{:016x}\",\"errors\":\"{err}\",\"set\":{},\"transition\":{},\"dirty\":{}{stats}{meters}{presses}{fnvs}{export}{}}}",
        st.playhead,
        st.timeline.tracks.len(),
        clips,
        face.playing,
        face.rate,
        st.undo_depth(), st.redo_depth(), // STRIAUNDOCOUNT (SR9311): the redo depth beside the undo count
        st.zoom,
        nle_face::fnv1a(&pixels),
        st.set.len(),
        transition_json(&face),
        face.dirty(),
        if c.mute { ",\"audio\":\"none\"" } else { "" } // NLEPLAYAUDIO (SR676): the witness opens no device
    ));
    0
}

/// NLE4C: the witness's `"meters"` field, when the script fed them.
fn meters_json(c: &Cli, face: &Face) -> String {
    if !c.script.as_deref().unwrap_or("").split(',').any(|t| t == "meters") {
        return String::new();
    }
    let one = |m: &stria::nle::MeterLevel| {
        let track = m.track.map(|t| t.to_string()).unwrap_or_else(|| "\"master\"".into());
        format!("{{\"track\":{track},\"peak\":{:.2},\"rms\":{:.2}}}", m.peak_db, m.rms_db)
    };
    let all: Vec<String> = face.meters().levels().iter().map(one).collect();
    format!(",\"meters\":[{}]", all.join(","))
}

fn main() {
    keys_dump_main(); let c = cli(); // STRIAKEYSUNBIND (SR9185): `--keys-dump` prints the key table and exits (file tail)
    let (tl, sources) = load(&c);
    let windowed = cfg!(any(target_os = "macos", all(target_os = "linux", feature = "gtk")));
    if c.script.is_some() || c.out.is_some() || c.two || !windowed {
        let face = route(&c, Face::new(EditorState::new(tl), sources, c.size, PixelOrder::Rgba, c.labels).with_doc(c.edl.as_deref().map(std::path::Path::new)).with_keymap(c.keymap.as_deref().unwrap_or("")).with_reel_paths(c.srcs.iter().map(|(r, p)| (r.clone(), p.into())).collect()));
        std::process::exit(witness(&c, face));
    }

    remember_recent(&c); let title = c.edl.as_deref().and_then(|p| std::path::Path::new(p).file_name()).and_then(|s| s.to_str()).unwrap_or("synthetic").to_string();
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    let synapse = Synapse::new();
    let mut engine: Option<Box<dyn std::any::Any>> = None; // NLEPLAYAUDIO (SR676): the audio engine, held for the process life
    {
        let rx = synapse.subscribe();
        let face = play_audio(&c, &mut engine, route(&c, window_binsort(Face::new(EditorState::new(tl), sources, c.size, PixelOrder::Rgba, true).with_doc(c.edl.as_deref().map(std::path::Path::new)).with_keymap(&window_keys(&c)).with_reel_paths(c.srcs.iter().map(|(r, p)| (r.clone(), p.into())).collect()).with_recent(nle_face::recent_docs(quartzite::widgets::chrome_rows::stored_str(nle_face::RECENT_NS, nle_face::RECENT_KEY).as_deref()))))); // STRIARECENTOPEN (SR9816): the stored recent list, read after `remember_recent` so entry 1 is this window's document (file tail); STRIAKEYMAPSTORE (SR917): `--keys`, else Principia's `stria.keys` (file tail)
        rt.spawn(nle_face::serve(synapse.clone(), rx, face));
    }
    quartzite::Backend::new_tetra_vessel(
        "org.unaos.stria",
        &format!("Stria — {title}"),
        (c.size.0 as f64, c.size.1 as f64 + 40.0),
        tree(&c),
        synapse.clone(),
    )
    .run();
    drop(rt);
    drop(engine);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tree is one editor surface over a transport row, and every button's action is a verb the Face takes.
    #[test]
    fn nle2_tree_buttons_are_face_verbs() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        assert!(matches!(&top[0], TetraNode::Surface { id } if id == SURFACE));
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(row.len(), nle_face::VERBS.len() + 1); // STRIAHELPMORE (SR977): plus the help query field
        for b in row {
            let TetraNode::Button { action, .. } = b else { assert!(matches!(b, TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD), "not a button"); continue }; // STRIAHELPMORE (SR977): the one non-button is the help field
            let SMessage::Input { target, text } = action else { panic!("not an Input") };
            assert_eq!(target, SURFACE);
            assert!(face.verb(text), "{text}");
        }
    }

    /// NLE2B M3: the witness's gesture tokens are the messages a face sends; the script's result is the ops by hand.
    #[test]
    fn nle2b_witness_gestures() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        // Select B (a click at tick 12 on V1), drag its in handle (x 80..84) right 3 ticks, release.
        let errors = drive(&mut face, "at:12:0,press:81:100,move:105:100,release");
        assert!(errors.is_empty(), "{errors:?}");
        let want = tl0.trim_in(0, 1, 3).unwrap();
        assert_eq!(face.state.timeline, want);
        assert_eq!((face.state.playhead, face.state.undo_depth()), (12, 1));
        let c = face.state.selected().unwrap();
        assert_eq!((c.at, c.src_in, c.src_out), (13, 3, 10));
        // Drag A[23,33)@25 (tick 28: x 228) 4 ticks right, Esc a second drag, L L shuttles at 2x, undo by chord.
        let errors = drive(&mut face, "press:228:100,move:260:100,release,press:260:100,move:300:100,key:Escape,release,key:l,key:l");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline, want.move_clip(0, 2, 0, 29).unwrap());
        assert_eq!((face.playing, face.rate), (true, 2));
        drive(&mut face, "key:k,key:Ctrl+z,key:Home,move:160:100,wheel:1");
        assert_eq!(face.state.timeline, want);
        assert_eq!((face.playing, face.state.playhead, face.state.zoom), (false, 0, 16));
        assert_eq!(face.layout().tick_at(160.0), 20);
        assert_eq!(drive(&mut face, "press:x:1"), vec!["bad token press:x:1".to_string()]);
    }

    /// NLE2c M3: `shift:` sets MOD_SHIFT on its token's press (NLE2-MODS; the press then adds to the set), `marquee:`
    /// is a press, move and release from an empty spot, `key:Ctrl+a` is `BrowserSelectAll`; the results are the ops.
    #[test]
    fn nle2c_witness_set_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:5:0,shift:press:228:100,release,delete");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline, tl0.ripple_delete_many(&[(0, 0), (0, 2)]).unwrap());
        assert_eq!((face.state.undo_depth(), face.state.set.len()), (1, 0));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "marquee:316:85:1:155").is_empty());
        assert_eq!(face.state.set.len(), 6);
        assert!(drive(&mut face, "press:172:90,release").is_empty());
        assert_eq!(face.state.set.len(), 0, "a click on an empty spot deselects");
        assert!(drive(&mut face, "key:Ctrl+a").is_empty());
        assert_eq!(face.state.set.len(), 6);
        assert_eq!(drive(&mut face, "shift:nope"), vec!["bad token shift:nope".to_string()]);
    }

    /// NLE3d M3: `transition:T:I` clicks the widget (the transition selected), `]` / `key:[` change its length and
    /// `delete` removes it, each the timeline_core op by hand; the JSON value names it and its thumbnail.
    #[test]
    fn nle3d_witness_transition_token() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl0.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(transition_json(&face), "null");
        let errors = drive(&mut face, "transition:0:0,]");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline, tl0.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap());
        face.frame();
        assert_eq!(transition_json(&face), r#"{"track":0,"idx":0,"at":10,"dur":5,"kind":"D","ease":"linear","from_black":false,"still":"64x48"}"#);
        assert!(drive(&mut face, "key:[,key:[,delete").is_empty());
        assert_eq!(face.state.timeline, tl0.remove_transition(0, 10).unwrap());
        assert_eq!((transition_json(&face), face.state.undo_depth()), ("null".to_string(), 4));
        assert_eq!(drive(&mut face, "transition:0:0"), vec!["bad token transition:0:0".to_string()]);
    }

    /// SURFACEID M3: with two Surfaces the editor's is number 1; a gesture on the aux Surface is not taken and leaves the
    /// timeline, the same gesture on the editor's Surface is the NLE2B trim; the default tree is unchanged.
    #[test]
    fn surfaceid_witness_two_surfaces() {
        let one = SurfaceMap::of(&editor_tree());
        assert_eq!((one.number(SURFACE), one.number(AUX_SURFACE)), (Some(0), None));
        let two = SurfaceMap::of(&editor_tree_for(true));
        assert_eq!((two.number(AUX_SURFACE), two.number(SURFACE)), (Some(0), Some(1)));
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surface(1);
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "at:12:0,aux:press:81:100,aux:move:105:100,aux:release", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((&face.state.timeline, face.state.undo_depth()), (&tl0, 0));
        let errors = drive_on(&mut face, "press:81:100,move:105:100,release", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline, tl0.trim_in(0, 1, 3).unwrap());
        assert_eq!(presses, vec![(0, false), (1, true)]);
        let c = Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: true, split: false, mute: false, keys: None, served: false, clips: false, keymap: None, bin: false, peak_cache: false };
        assert_eq!(presses_json(&c, &presses), r#","presses":[[0,false],[1,true]]"#);
        assert_eq!(presses_json(&Cli { two: false, ..c }, &presses), "");
    }

    /// NLE4C M3: the `meters` token feeds the tick at the playhead; the face then holds track 1's meter and the master's.
    #[test]
    fn nle4c_witness_meters() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "meters").is_empty());
        let lv = face.meters().levels();
        assert_eq!(lv.iter().map(|m| m.track).collect::<Vec<_>>(), vec![Some(1), None]);
        assert!((lv[1].peak_db + 13.56).abs() < 0.01, "{}", lv[1].peak_db);
    }

    /// NLEHOSTSAVE M3: `save` is the verb's Input; with no document (the synth fixture) it refuses by name and the face
    /// stays dirty after an edit; a path that cannot be written is refused naming the path.
    #[test]
    fn nlehostsave_witness_save_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face0 = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face0, "save").as_deref(), Some([SMessage::Input { text, .. }]) if text == "save"));
        let mut face = face0;
        assert!(!face.dirty() && face.doc_path().is_none());
        assert_eq!(drive(&mut face, "save"), vec!["save: no document path".to_string()]);
        assert!(drive(&mut face, "at:12:0,split").is_empty());
        assert!(face.dirty());
        assert_eq!(drive(&mut face, "save"), vec!["save: no document path".to_string()]);
        assert!(face.dirty(), "a refused save leaves the face dirty");
        let (_, src) = nle_face::synth_fixture();
        let bad = std::path::Path::new("/nonexistent-nlehostsave/x.edl");
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(bad));
        assert!(drive(&mut face, "at:12:0,split").is_empty());
        let errors = drive(&mut face, "save");
        assert_eq!(errors.len(), 1);
        assert!(errors[0].starts_with("save: /nonexistent-nlehostsave/x.edl: "), "{errors:?}");
        assert!(face.dirty() && !bad.exists());
    }
}

/// NLE3d (SR302): the witness's `transition` value: the selected transition and its thumbnail's size, or `null`.
fn transition_json(face: &Face) -> String {
    let (Some((t, i)), Some(x)) = (face.state.transition, face.state.selected_transition()) else { return "null".into() };
    let kind = edl::kind_code(x.kind); // STRIATRANSKINDWORDSWAP (SR9883): the one kind code (file tail)
    let kind = json_str(&kind); // STRIAWITNESSJSONESCAPEVOCAB (SR9978): through the one escape fn (file tail)
    let still = face.transition_still().map(|s| format!("\"{}x{}\"", s.width, s.height)).unwrap_or_else(|| "null".into());
    format!(
        "{{\"track\":{t},\"idx\":{i},\"at\":{},\"dur\":{},\"kind\":\"{kind}\",\"ease\":\"{}\",\"from_black\":{},\"still\":{still}}}",
        x.at, x.dur, json_str(x.ease.name()), x.from_black // STRIAWITNESSJSONESCAPEVOCAB (SR9978): through the one escape fn (file tail)
    )
}

/// SURFACEID (SR332): the witness's `"presses"` field, with `--two-surfaces` only (the default line is unchanged).
fn presses_json(c: &Cli, presses: &[(u32, bool)]) -> String {
    if !(c.two || c.split) {
        return String::new();
    }
    let all: Vec<String> = presses.iter().map(|(s, t)| format!("[{s},{t}]")).collect();
    format!(",\"presses\":[{}]", all.join(","))
}

// NLE2-SPLIT (LEDGER SR339): the two-Surface editor tree, the face routed over it, the witness's two fnvs.

/// THE transport row (one button per verb, each firing `SMessage::Input { target: SURFACE, text: <verb> }`), shared by
/// every editor tree.
fn transport() -> TetraNode {
    let button = |verb: &str, label: &str| TetraNode::Button {
        id: verb.into(),
        label: label.into(),
        action: SMessage::Input { target: SURFACE.into(), text: verb.into() },
    };
    TetraNode::HStack(vec![
        button("play", "Play"),
        button("prev", "<"),
        button("next", ">"),
        button("split", "Split"),
        button("delete", "Ripple Delete"),
        button("undo", "Undo"),
        button("redo", "Redo"),
        button("zoom-", "-"),
        button("zoom+", "+"),
        button("[", "In -"),
        button("]", "In +"),
        button("{", "Out -"),
        button("}", "Out +"),
        button("lift", "Lift"),
        button("size", "Size"), // NLESIZEPOLICYUI (SR402): cycles the selected clip's reel's size policy
        button("save", "Save"), // NLEHOSTSAVE (SR677): writes the timeline to the document's path
        button("export", "Export"), // NLEFACEEXPORT (SR694): exports beside the document (`<stem>-export/`, H.264), off the face's thread
        button("frame", "Frame"), // STRIAEXPORTFRAME (SR830): the playhead frame as a PNG beside the document (`<stem>-<tc>.png`)
        button("in", "Range In"), button("out", "Range Out"), // NLE5DEXPORTRANGE (SR717): the export range's marks at the playhead
        button("kind", "Kind"), button("ease", "Ease"), // NLETRANSITIONFACE (SR691): the selected transition's kind / ease cycle
        button("slip-", "Slip -"), button("slip+", "Slip +"), button("slide-", "Slide -"), button("slide+", "Slide +"), button("loudness", "LUFS"), // NLE3ESLIPFACE (SR737): one-frame slip / slide of the selected clip
        button("speed", "Speed"), // STRIACLIPSPEED (SR829): the selected clip 1x -> 2x -> 4x -> 1x (THE `speed` verb)
        button("mark", "Mark"), button("unmark", "Unmark"), // STRIAMARKERS (SR835): a named marker at the playhead (`M<n>`) / the one there removed
        button("title", "Title"), button("seqrate", "Rate"), button("seq", "Seq"), button("seq-holes", "Holes"), button("seq-retry", "Retry"), button("seq-relink", "Relink"), // STRIASEQIMPORT (SR9122): the `seq` word (bare: its usage line; the import dialog is owed); STRIASEQFACE (SR9088): the selected sequence reel's next rate (THE `seqrate` word); STRIATITLECLIP (SR828): a 5 s title card at the playhead (THE `title` verb); STRIASEQHOLES (SR9137): the selected sequence reel's hole policy toggled (THE `seq-holes` word); STRIASEQSKIPFACE (SR9178): the selected sequence reel's skipped files tried again (THE `seq-retry` word); STRIASEQRELINK (SR9174): the `seq-relink` word (bare: its usage line)
        button("gain-", "Gain -"), button("gain+", "Gain +"), button("gain", "0 dB"), button("fade-in", "Fade In"), button("fade-out", "Fade Out"), button("fade-both", "No Fades"), // STRIAFADEBOTH (SR9233): bare `fade-both` clears both fades of the selection; STRIACLIPGAINFACE (SR838): the selected clip's gain (1 dB a press, bare `gain` unity) and fades to the playhead
        button("mute", "Mute"), button("solo", "Solo"), // STRIATRACKMUTESOLO (SR837): mute / solo the selected clip's track (help stays the last button)
        button("roll-", "Roll -"), button("roll+", "Roll +"), button("roll-tool", "Roll tool"), // STRIAROLLEDIT (SR851): one-frame roll of the cut at the selected clip's out edge; STRIAROLLMORE (SR954): the roll tool on / off
        button("insert", "Insert"), button("overwrite", "Overwrite"), // STRIAINSERTOVERWRITE (SR852): the selected clip's source range at the playhead, rippling / over its track
        button("zoom-fit", "Fit"), button("zoom-sel", "Fit Sel"), // STRIAZOOMTOFIT (SR859): fit the timeline / the selection in the window
        button("xfade", "Xfade"), button("tc", "TC"), // STRIATIMECODEDISPLAY (SR872): the playhead readout off / timecode / frames / seconds
        button("copy", "Copy"), button("cut", "Cut"), button("paste", "Paste"), // STRIACOPYPASTE (SR854): the selection onto the clipboard / lifted onto it / laid at the playhead on the selected track
        button("close-sync", "Close Sync"), // STRIAGAPSTHREE (SR9028): closes only the spans empty on every track (`close-gaps sync`, one undo step)
        button("close-all", "Close All"), // STRIAGAPSMORE (SR969): closes every gap on every track (`close-gaps all`, one undo step)
        button("gap", "Gap"), // STRIAGAPSBLACK (SR909): opens one second of gap at the playhead on the selected clip's track (one undo step)
        button("close-gaps", "Close Gaps"), // STRIAGAPCLOSE (SR857): closes every gap on the selected clip's track (one undo step)
        button("track+ video", "V+"), button("track+ audio", "A+"), button("track-", "Track -"), // STRIATRACKADDREMOVE (SR856): add a video / audio track, remove the selected clip's track
        button("track-gain-", "Track -"), button("track-gain+", "Track +"), button("track-gain", "Track 0 dB"), // STRIATRACKGAINSTEP (SR901): one dB a press on the selected clip's track; STRIATRACKGAIN (SR864): the selected clip's track back to unity (`track-gain:<dB>` on `--do` sets it)
        button("link", "Link"), button("unlink", "Unlink"), button("unlink-all", "Unlink all"), button("link-av", "Link A/V"), button("alone", "Alone"), button("select-linked", "Sel Linked"), // STRIACLIPLINK (SR863): link / unlink the selected clips' group; STRIALINKMORE (SR967): `alone` keeps the primary without its mates; STRIALINKSELECT (SR9355): `select-linked` brings them back
        button("info", "Info"), // STRIASOURCEINFO (SR875): the selected clip's reel line, standing five seconds on the message row
        button("track-up", "Track Up"), button("track-down", "Track Down"), // STRIATRACKREORDER (SR877): the selected clip's track swaps with its same-kind neighbour
        button("meters-reset", "Reset Meters"), button("opacity-", "Opacity -"), button("opacity+", "Opacity +"), button("opacity-key", "Key"), button("opacity-unkey", "Unkey"), button("clip-off", "Off"), button("swap-prev", "Swap <"), button("swap-next", "Swap >"), button("opacity-ease", "Key ease"), button("trim-marks", "Trim Marks"), button("reverse-order", "Reverse"), button("crop-marks", "Crop Marks"), button("used", "Used"), button("unused", "Unused"), button("purge-unused", "Purge Unused"), button("used-prev", "Used <"), button("used-next", "Used >"), // STRIAOPACITYFACE (SR898): the selected clips' opacity 10 % down / up (THE `opacity-` / `opacity+` verbs); STRIAOPACITYKEYSFACE (SR9085): the opacity point at the playhead set / cleared (THE `opacity-key` / `opacity-unkey` verbs); STRIACLIPDISABLE (SR9199): the selected clips switched off / on (THE `clip-off` verb); STRIACLIPSWAP (SR9204): the selected clip trades places with its neighbour; STRIAOPACITYEASEFACE (SR9212): the leave of the point at the playhead cycled (THE bare `opacity-ease` verb); STRIATRIMMARKS (SR9256): THE `trim-marks` verb; STRIAREVERSEORDER (SR9260): the selected run reverses its order (THE `reverse-order` verb); STRIACROPMARKS (SR9275): THE `crop-marks` verb; STRIASOURCEUSED (SR9316): the clips that play the selection's source range; STRIASOURCEUNUSED (SR9334): the reels no clip plays; STRIASOURCEPURGE (SR9350): the reels no clip plays removed; STRIASOURCEUSEDNEXT (SR9387): the previous / next clip of the selection's source
        button("paste-insert", "Paste Insert"), button("paste-over", "Paste Over"), button("dup", "Dup"), button("dup-ripple", "Dup Ripple"), button("copy-here", "Copy Here"), // STRIAPASTEHERE (SR9318): a copy of the selection at the playhead on its own tracks (THE `copy-here` verb); STRIACLIPDUP (SR9202): a copy of each selected clip after the set's last clip, refused on overlap / rippling (THE `dup` / `dup-ripple` verbs); STRIAPASTEINSERT (SR896): the clipboard laid at the playhead rippling the track / carving what is there
        button("snap", "Snap"), // STRIASNAPTOGGLE (SR892): the drag snap default on / off (THE `snap` word)
        button("bright-", "Bright -"), button("bright+", "Bright +"), button("contrast-", "Contrast -"), button("contrast+", "Contrast +"), button("sat-", "Sat -"), button("sat+", "Sat +"), // STRIAGRADEFACE (SR899): step the selected clip's grade (timeline_core's words)
        button("normalize", "Normalize"), // STRIANORMALIZE (SR878): the selected audio clip's gain to its exact peak at -1 dBFS
        button("recover", "Recover"), // STRIAAUTOSAVE (SR883): loads the document's newer autosave (`<stem>.autosave.edl`) as one undo step
        button("history", "History"), button("freeze", "Freeze"), // STRIAFREEZEFRAME (SR880): a 2 s hold of the playhead's frame (THE `freeze` verb)
        button("freeze-all", "Freeze all"), // STRIAFREEZELEN (SR916): a 2 s hold that ripples every track (THE `freeze-all` verb)
        button("pan-", "Pan L"), button("pan", "Pan C"), button("pan+", "Pan R"), // STRIAPANFACE (SR897): step / centre the selected clip's pan
        button("crop", "Uncrop"), // STRIACROPFACE (SR900): clears the selection's crop (THE `crop` word)
        button("proxy", "Proxy"), // STRIAPROXYMEDIA (SR882): a half-size H.264 of the selected clip's source, beside it; the preview reads it, an export never
        button("pip", "PiP"), // STRIAPOSITIONSCALE (SR879): the selected clip to the bottom-right quarter (THE `pip` verb)
        button("marker-", "Marker <"), button("marker+", "Marker >"), button("cut-", "Cut <"), button("cut+", "Cut >"), // STRIAMARKERJUMP (SR894): the playhead to the previous / next marker / clip edge (view words)
        button("insert-marked", "Insert Marks"), button("overwrite-marked", "Overwrite Marks"), // STRIAINSERTMARKS (SR905): the selected clip's source into the in / out marks, rippling / over its track
        button("export-skip", "Skip Export"), button("export-clear", "Clear Queue"), // STRIAEXPORTQUEUESKIP (SR914): cancel the running export (the next queued starts) / drop the waiting requests
        button("xfade-curve", "Curve"), button("proxy-off", "Proxy Off"), button("proxy-all", "Proxy All"), // STRIAPROXYBUTTONS (SR930): detach the selected clip's source's proxy / build or reuse one for every reel with a path
        button("export-list", "Export Queue"), button("export-up", "Queue Up"), button("export-down", "Queue Down"), button("export-drop", "Drop Export"), button("export-again", "Export Again"), button("export-presets", "Presets"), // STRIAEXPORTPRESET (SR9198): the document's export presets on the message row; STRIAEXPORTAGAIN (SR9183): replay the last ended export request; STRIAEXPORTREORDERKEY (SR9142): remove a waiting export entry; STRIAEXPORTNAMES (SR9124): move a waiting export entry up / down; STRIAEXPORTQUEUELIST (SR932): the waiting export requests on the message row
        button("scale-", "Scale -"), button("scale+", "Scale +"), button("pip left", "PiP <"), button("pip right", "PiP >"), button("pip up", "PiP ^"), button("pip down", "PiP v"), button("pip key", "Key"), button("pip unkey", "Unkey"), // STRIAXFORMTHREE (SR9033): the selected clip's placement nudged a step (SR975's words); STRIAXFORMPRESETS (SR938): the selected clip's placement scale stepped about its centre; STRIAXFORMKEYSNAV (SR9069): a placement point at the playhead set / removed
        button("preset", "Preset"), // STRIAEXPORTPRESETSMORE (SR948): steps the export preset a bare `export` takes (THE `preset` word)
        button("unmark all", "Unmark All"), // STRIAMARKERSMORE (SR966): THE `unmark all` word
        button("insert-all", "Insert All"), button("insert-marked-all", "Insert Marks All"), button("target", "Target"), // STRIAINSERTMARKSKEYSNEXT (SR985): the inserts that ripple every track; the insert target track cycle
        button("marker colour", "Marker Colour"), button("marker range", "Marker Range"), button("marker marks", "Marker Marks"), button("export marker", "Export Marker"), button("export markers", "Export Markers"), button("markers", "Markers ?"), button("mark-markers", "Mark Markers"), // STRIAEXPORTRANGE (SR9075): the marker ranges as export-queue entries; STRIAMARKERRANGES (SR9052): the export marks to the playhead's marker's range; STRIAMARKERJUMPKEYSNEXT (SR984): the playhead's marker's next colour / its range to the playhead; STRIAMARKERSNOTE (SR9342): the markers note; STRIAMARKBETWEENMARKERS (SR9376): the export marks to the span between markers
        button("ripple-all", "Ripple All"), // STRIARIPPLETHREE (SR9034): the ripple-all tool on / off (a Shift-drag on a clip edge ripples every track)
        button("rspeed", "Ripple Speed"), // STRIACLIPSPEEDTHREE (SR9031): the selected clip 1x -> 2x -> 4x -> 1x with the rest of its track following (THE `rspeed` verb)
        button("source", "Source"), button("src-prev", "Src <"), button("src-next", "Src >"), button("src-in", "Src In"), button("src-out", "Src Out"), button("unload", "Unload"), button("match", "Match"), button("match-back", "Match <"), // STRIASOURCEVIEWER (SR9045): the source monitor (load the selected clip's reel, step, mark, unload); STRIAMATCHFRAME (SR9201): match frame from the timeline playhead; STRIAMATCHREVERSE (SR9224): back to where the source frame is used
        button("pan-key", "Pan Key"), button("pan-unkey", "Pan Unkey"), // STRIAPANAUTOMATION (SR9050): set / clear the selected clip's pan point at the playhead
        button("env", "Env"), button("env-", "Env -"), button("env+", "Env +"), button("env-del", "Env Del"), button("env-curve", "Env Curve"), // STRIAGAINENVCURVE (SR9083): the selected clip's envelope curve linear / equal-power; STRIAGAINENVELOPE (SR9047): a gain point at the playhead on the selected clip, one dB a press, removed
        button("title-size-", "Title -"), button("title-size+", "Title +"), button("title-align", "Align"), button("title-ink", "Ink"), // STRIATITLESTYLEFACE (SR9077): the selected title's size step, alignment and ink cycle (the title step words)
        button("goto", "Go To"), // STRIADROPFRAMEFACE (SR9078): the bare press names `goto <timecode|frames>` (the witness: `goto=<tc>`)
        button("reverse", "Reverse"), // STRIASPEEDREVERSE (SR9067): the selected clip plays backwards / forwards (THE `reverse` verb)
        button("dur-", "Trans -"), button("dur+", "Trans +"), // STRIAKDUR (SR9089): the clip's transition one frame shorter / longer (THE `dur-` / `dur+` words, like _ / *)
        button("split-all", "Split All"), button("split-sel", "Split Sel"), button("split-marks", "Split Marks"), // STRIARAZORKEYS (SR9223): cut every track at the export marks, the clips between selected; STRIARAZORALL (SR9205): cut every track / the selected clips at the playhead (one undo step)
        button("track-lock", "Lock"), // STRIATRACKLOCK (SR9200): lock / unlock the selected clip's track (help stays the last button)
        button("select-fwd", "Select >"), button("select-back", "Select <"), button("select-track", "Select Track"), button("select-invert", "Invert"), button("select-under", "Under"), button("select-same", "Same Reel"), button("select-marks", "Marks"), // STRIASELECTMARKS (SR9262): the clips inside the in / out marks; STRIASELECTMORE (SR9231): the set inverted / the clips under the playhead / the primary's reel; STRIASELECTFWD (SR9216): the clips from the playhead on / up to it / on the track (THE `select-fwd` / `select-back` / `select-track` verbs)
        button("bin-sort", "Sort"), button("bin-filter", "All"), // STRIABINSORT (SR9214): the bin's next order; the filter cleared
        button("find-prev", "Find <"), button("find-next", "Find >"), // STRIAFINDNEXT (SR9225): step the last find-clip text back / forward (THE `find-prev` / `find-next` verbs)
        button("stats", "Stats"), // STRIATIMELINEINFO (SR9228): the document's facts on the note (THE `stats` verb)
        button("transition-all", "All Trans"), button("transition-none", "No Trans"), // STRIATRANSITIONALLMORE (SR9236): every selected cut's transition on / off, the count on the note
        button("snapshots", "Snapshots"), // STRIASNAPSHOTFACE (SR9258): the kept names on the note (THE `snapshots` verb)
        button("lift-marks", "Lift Range"), button("extract-marks", "Extract Range"), // STRIAEXTRACTMARKS (SR9263): the marked range lifted / extracted on every track (THE `lift-marks` / `extract-marks` verbs)
        button("replace", "Replace"), // STRIACLIPREPLACE (SR9257): the selected clip shows the loaded source from its in mark / playhead (THE `replace` verb)
        button("snapshot", "Snapshot"), button("snapshot-restore", "Restore"), // STRIASNAPSHOTPICK (SR9273): keep under the next snap-N / put back the newest (THE bare `snapshot` / `snapshot-restore` verbs)
        button("mark-selection", "Mark Sel"), button("mark-clip", "Mark Clip"), button("mark-track", "Mark Track"), // STRIAMARKTRACK (SR9353): the export marks to one track's span (THE `mark-track` verb); STRIAMARKSELECTION (SR9272): the export marks to the selection's / the shown clip's span (THE `mark-selection` / `mark-clip` verbs)
        button("play-around", "Around"), // STRIAPLAYAROUND (SR9278): two seconds either side of the playhead, then back (THE `play-around` verb)
        button("move-here", "Move Here"), // STRIAMOVETOPLAYHEAD (SR9287): the selection onto the playhead (THE `move-here` verb)
        button("rows-", "Rows -"), button("rows+", "Rows +"), button("rows0", "Rows"), // STRIATRACKHEIGHT (SR9290): the face's row height smaller / larger / default (THE `rows-` / `rows+` / `rows0` verbs, view only)
        button("transition-prev", "Trans <"), button("transition-next", "Trans >"), // STRIASELECTTRANSITIONS (SR9291): step the transition selection in (tick, track) order, the playhead at its cut
        button("match-attrs", "Match Attrs"), // STRIAMATCHATTRS (SR9295): the primary clip's gain / fades / opacity onto the other selected clips (THE `match-attrs` verb)
        button("duration-", "Dur -"), button("duration+", "Dur +"), // STRIADURATIONFACE (SR9302): every selected clip one frame shorter / longer (THE `duration-` / `duration+` verbs)
        button("duration-ripple", "Dur - Ripple"), button("duration+ripple", "Dur + Ripple"), // STRIACLIPDURSTEPRIPPLEBUTTONS (SR9897): the same steps with ripple, what follows on each clip's track moves with it (THE VERBS words `duration-ripple` / `duration+ripple`, read as `duration- ripple` / `duration+ ripple`)
        button("align-start", "Align Start"), button("align-end", "Align End"), // STRIAALIGNCLIPS (SR9306): the selection aligned to the primary clip's start / end
        button("play-marks", "Play Marks"), // STRIAPLAYMARKS (SR9313): the marked range once, stopping at the out mark (THE `play-marks` verb)
        button("gap-prev", "Gap <"), button("gap-next", "Gap >"), button("gap-select", "Gap Sel"), button("gap-close", "Close Gap"), button("gap-close-all", "Close Gaps"), button("gap-close-tracks", "Close All Gaps"), button("gap-close-sync", "Close Sync Gaps"), button("gaps", "Gaps ?"), // STRIAGAPSNOTE (SR9416): the gaps note, read-only (THE `gaps` verb); STRIAGAPCLOSETRACKS (SR9351): every gap on every track (THE `gap-close-tracks` verb); STRIAGAPCLOSEALL (SR9329): every gap of the track (THE `gap-close-all` verb); STRIAGAPWORDSKEYS (SR9307): the gap words (THE `gap-prev` / `gap-next` / `gap-select` / `gap-close` verbs)
        button("reset-attrs", "Reset Attrs"), // STRIAMATCHATTRSNOTE (SR9314): every selected clip back to unity gain, no fades, opaque, no points (THE `reset-attrs` verb)
        button("transitions", "Trans ?"), // STRIATRANSITIONSTEPMORE (SR9310): the note counts the transitions and their kinds (THE `transitions` verb)
        button("in-", "In -"), button("in+", "In +"), button("out-", "Out -"), button("out+", "Out +"), button("marks-here", "Marks Here"), // STRIAMARKSNUDGE (SR9312): an export mark one frame earlier / later, both marks moved to the playhead (THE `in-` ... `marks-here` verbs)
        button("clips-up", "Clips Up"), button("clips-down", "Clips Down"), // STRIAMOVETRACKS (SR9317): the selection one track of its kind up / down (THE `clips-up` / `clips-down` verbs)
        button("clip-center", "Clip Center"), button("clip-center-marks", "Center Marks"), // STRIACLIPCENTERMARKS (SR9390): the selection's middle to the marks' middle (THE `clip-center-marks` verb); STRIACLIPCENTER (SR9323): the selected clip's middle to the playhead (THE `clip-center` verb)
        button("undo-all", "Undo All"), button("redo-all", "Redo All"), // STRIAUNDOALL (SR9330): the whole undo / redo stack walked (THE `undo-all` / `redo-all` verbs)
        button("align-here", "Align Here"), // STRIAALIGNMORE (SR9325): every selected clip's start to the playhead
        button("loop-marks", "Loop Marks"), // STRIAPLAYMARKSLOOP (SR9328): the marked range again and again until play / stop / a seek (THE `loop-marks` verb)
        button("in--", "In --"), button("in++", "In ++"), button("out--", "Out --"), button("out++", "Out ++"), // STRIAMARKSNUDGETEN (SR9338): an export mark ten frames earlier / later (THE `in--` ... `out++` verbs)
        button("transition-first", "Trans |<"), button("transition-last", "Trans >|"), // STRIATRANSITIONEDGEKEYS (SR9335): select the first / last transition, the playhead at its cut (THE `transition-first` / `transition-last` verbs)
        button("track-dup", "Dup Track"), // STRIATRACKDUP (SR9320): the selected clip's track copied right after it (THE `track-dup` verb)
        button("align-end-here", "Align End Here"), // STRIAALIGNENDHERE (SR9348): every selected clip's end to the playhead
        button("marks-all", "Marks All"), // STRIAMARKSALL (SR9352): both export marks set to the whole programme (THE `marks-all` verb)
        button("undo-saved", "Undo Saved"), // STRIAUNDOSAVED (SR9347): the undo stack walked back to the saved timeline (THE `undo-saved` verb)
        button("marker-left", "Move Marker <"), button("marker-right", "Move Marker >"), // STRIAMARKERSTEP (SR9343): the playhead's marker one tick earlier / later, the playhead with it (ONE commit)
        button("marker-first", "Marker |<"), button("marker-last", "Marker >|"), // STRIAMARKEREDGE (SR9354): the playhead to the first / last marker (view words)
        button("fill-gap", "Fill Gap"), // STRIACLIPFILLGAP (SR9361): the selected clip's out edge on the next clip's start (THE `fill-gap` verb)
        button("rows-up", "Rows Up"), button("rows-down", "Rows Down"), // STRIATRACKHEIGHTSCROLL (SR9356): the tracks band's first shown row one up / down (THE `rows-up` / `rows-down` verbs, view only)
        button("attrs-copy", "Copy Attrs"), button("attrs-paste", "Paste Attrs"), // STRIAATTRSCLIP (SR9358): the primary clip's gain / fades / opacity into the editor's slot, and onto every selected clip (THE `attrs-copy` / `attrs-paste` verbs)
        button("fill-gap-before", "Fill Before"), // STRIACLIPFILLGAPMORE (SR9379): the selected clips' in edges on the previous clip's end (THE `fill-gap-before` verb)
        button("butt", "Butt"), // STRIACLIPSBUTT (SR9386): each track's selected clips butted against the one before
        button("goto-in", "Go In"), button("goto-out", "Go Out"), // STRIAMARKSGOTO (SR9388): the playhead to the in / out export mark (THE `goto-in` / `goto-out` verbs)
        button("redo-saved", "Redo Saved"), // STRIAUNDOSAVEDREDO (SR9392): the redo stack walked forward to the saved timeline (THE `redo-saved` verb)
        button("marker-clips", "Mark Clips"), // STRIAMARKERCLIPS (SR9396): a marker at every unmarked clip start on the target track (THE `marker-clips` verb)
        button("attrs", "Attrs ?"), // STRIAATTRSSHOW (SR9403): the primary clip's gain / fades / opacity and the slot's as a note (THE `attrs` verb)
        button("selection", "Selection ?"), // STRIASELECTIONNOTE (SR9421): the selection note on the message row (a view word)
        button("marker-selection", "Mark Selected"), // STRIAMARKERSELECTION (SR9418): a marker at every unmarked selected clip start (THE `marker-selection` verb)
        button("fill-gaps", "Fill Gaps"), // STRIAFILLGAPSALL (SR9420): every gap on the selection's track filled, one undo step (THE `fill-gaps` verb)
        button("clip-info", "Clip ?"), // STRIACLIPINFO (SR9422): notes the primary selected clip (reel, track, place, length, source range)
        button(nle_face::TRACK_INFO_BUTTON, "Track ?"), // STRIATRACKINFO (SR9423): the selection's track (or the highest video track) on the note; STRIATRACKINFOHOVERBTN (SR9950): the press reads no pointer (`track-info button`)
        button("marks-info", "Marks ?"), // STRIAMARKSINFO (SR9425): the export marks described on the note (THE `marks-info` verb)
        button("undo-info", "Undo ?"), // STRIAUNDOINFO (SR9434): the history note, both depths and where the save sits (THE `undo-info` verb)
        button("transition-info", "Transition ?"), // STRIATRANSITIONINFO (SR9439): the selected transition's note (THE `transition-info` word)
        button("marker-info", "Marker ?"), // STRIAMARKERINFO (SR9440): a note naming the playhead's or the nearest marker (a view word)
        button("playhead-info", "Playhead ?"), // STRIAPLAYHEADINFO (SR9438): what lies under the playhead on the face note (a view word)
        button("sources-info", "Sources ?"), // STRIASOURCESINFO (SR9441): the source bin's count, unused count and length on the note (THE `sources-info` verb)
        button("fill-gaps-before", "Fill Gaps <"), // STRIAFILLGAPSBEFORE (SR9446): every in-edge gap on the selection's track filled, one undo step (THE `fill-gaps-before` verb)
        button("key-for", "Key ?"), // STRIAKEYFOR (SR9450): the bare `key-for` word (a refusal that says how to name a word); `--do key-for:<word>` notes its keys
        button("view-info", "View ?"), // STRIAVIEWINFO (SR9449): the shown time span and rows on the note (THE `view-info` verb, view only)
        button("doc-info", "Doc ?"), // STRIADOCINFO (SR9455): the document note, its name and where it stands against the save (THE `doc-info` verb)
        button("marker-at-marks", "Mark In/Out"), // STRIAMARKERMARKS (SR9458): a marker at the in mark and at the out mark where there is none (THE `marker-at-marks` verb)
        button("marker-clear-marks", "Clear Markers In Marks"), // STRIAMARKERCLEARMARKS (SR9457): every marker inside the export marks removed (THE `marker-clear-marks` verb)
        button("select-at-markers", "Select At Markers"), // STRIASELECTMARKERCLIPS (SR9463): every clip starting on a marker selected (a view word)
        button("select-here", "Sel Here"), // STRIASELECTHERE (SR9461): every clip under the playhead selected (a view word)
        button("marker-list", "Markers ?"), // STRIAMARKERLIST (SR9468): a note listing up to five markers around the playhead (a view word)
        button("words", "Words ?"), // STRIAWORDS (SR9471): the bare `words` notes the count; `--do words:<text>` lists the words containing it
        button("marker-every 10", "Mark /10s"), // STRIAMARKEREVERY (SR9459): a marker every 10 s over the range or timeline (THE `marker-every` verb; `--do marker-every:<n>` for other counts)
        button("select-view", "Select View"), // STRIASELECTVIEW (SR9473): the clips wholly in view selected (THE `select-view` verb, view only)
        button("marker-keep-marks", "Keep Markers In Marks"), // STRIAMARKERKEEPMARKS (SR9479): every marker outside the export marks removed (THE `marker-keep-marks` verb)
        button("transition-list", "Transitions ?"), // STRIATRANSITIONLIST (SR9478): a track's transitions on the note (THE `transition-list` word)
        button("gap-longest", "Longest Gap"), // STRIAGAPLONGEST (SR9476): the playhead to the longest gap's start (THE `gap-longest` verb)
        button("marker-snap", "Snap Markers"), // STRIAMARKERSNAP (SR9477): every marker within one second of a clip edge onto the nearest free one (THE `marker-snap` verb)
        button("select-same-attrs", "Select Same Attrs"), // STRIASELECTSAMEATTRS (SR9480): the primary clip and every clip with its gain / fades / opacity selected (THE `select-same-attrs` verb)
        button("track-list", "Tracks ?"), // STRIATRACKLIST (SR9487): every track's clip count on the note
        button("selection-list", "Selection List"), // STRIASELECTIONLIST (SR9488): the selected clips listed on the message row (a view word)
        button("source-list", "Source List"), // STRIASOURCELIST (SR9486): each source's clip count in bin order on the note (THE `source-list` verb)
        button("view-selection", "View Selection"), // STRIAVIEWSELECTION (SR9490): the selection brought into view, playhead kept (THE `view-selection` verb, view only)
        button("clip-list", "Clips ?"), // STRIACLIPLIST (SR9485): notes up to five clips around the playhead on the selection's track
        button("marker-renumber", "Renumber Markers"), // STRIAMARKERRENUMBER (SR9494): the auto-named markers renamed M1, M2, .. in time order (THE `marker-renumber` verb)
        button("gap-shortest", "Shortest Gap"), // STRIAGAPSHORTEST (SR9499): the playhead to the shortest gap's start (THE `gap-shortest` verb)
        TetraNode::Button { id: "transition-pick".into(), label: "Pick Transition".into(), action: SMessage::Input { target: SURFACE.into(), text: "transition-pick 1".into() } }, // STRIATRANSITIONPICK (SR9497): select the listed track's first transition (THE `transition-pick <n>` word)
        button("key-of", "Key Of ?"), // STRIAKEYOF (SR9502): the bare `key-of` word (a refusal that says how to name a key); `--do key-of:<key name>` notes the action it fires
        button("playhead-snap", "Snap Playhead"), // STRIAPLAYHEADSNAP (SR9500): the playhead to the nearest clip edge or marker (THE `playhead-snap` verb)
        button("clipboard-info", "Clipboard ?"), // STRIACLIPBOARDNOTE (SR9501): a note naming what copy / cut put on the clipboard (THE face word `clipboard-info`)
        button("deselect-track", "Deselect Track"), // STRIADESELECTTRACK (SR9506): drop the primary's track from the selection
        TetraNode::Button { id: "clip-pick".into(), label: "Pick Clip".into(), action: SMessage::Input { target: SURFACE.into(), text: "clip-pick 1".into() } }, // STRIACLIPPICK (SR9509): selects the first clip of clip-list's track (id `clip-pick`, text `clip-pick 1`)
        button("source-select", "Select Source"), // STRIASOURCESELECT (SR9510): every clip of the named source selected; the bare word is the usage line (THE `source-select <name>` verb)
        button("marker-trim-marks", "Trim Markers To Marks"), // STRIAMARKERTRIMMARKS (SR9512): every straddling range marker shortened to the export marks (THE `marker-trim-marks` verb)
        TetraNode::Button { id: "marker-pick".into(), label: "Pick Marker".into(), action: SMessage::Input { target: SURFACE.into(), text: "marker-pick 1".into() } }, // STRIAMARKERPICK (SR9511): the playhead to the first marker, the marker-info note (a view word; a literal: the helper would make the id `marker-pick 1`)
        button("select-video", "Select Video"), // STRIASELECTKIND (SR9505): every clip on the video tracks
        button("select-audio", "Select Audio"), // STRIASELECTKIND (SR9505): every clip on the audio tracks
        button("swap-prev-sync", "Swap < Sync"), // STRIACLIPSWAPSYNCBUTTON (SR9968): the selection and its mirrored tracks swapped with the clip before it (THE VERBS word `swap-prev-sync`, read as `swap-prev sync`)
        button("swap-next-sync", "Swap > Sync"), // STRIACLIPSWAPSYNCBUTTON (SR9968): the selection and its mirrored tracks swapped with the clip after it (THE VERBS word `swap-next-sync`, read as `swap-next sync`)
        button("title-ink-edit", "Ink Field"), // STRIATITLEINKFIELD (SR9976): the entry line opens holding `title-style ink=<the selected title's RRGGBB>`; Return restyles it in one undo step
        button("title-size-edit", "Size Field"), // STRIATITLESIZEFIELD (SR9940): the entry line opens holding `title-style size=<n> align=<a>` (the selected title's); Return restyles it in one undo step
        button("seq-edit", "Seq File"), // STRIASEQFACEDIALOG (SR9961): the entry line opens holding `seq <first free SEQn> <the document's folder>/`; Return fires the unchanged `seq`
        button("grade-slider", "Grade Slider"), // STRIAGRADESLIDER (SR9986): arms the grade slider, bright -> contrast -> sat -> off (THE `grade-slider` verb)
        button("pitch", "Pitch"), // STRIASPEEDPITCHPRESERVE (SR9921): the selected clip keeps its pitch at its speed / back to tape pitch (THE `pitch` verb)
        button("close-gaps keep", "Close Keep"), // STRIAGAPSKEEPBUTTON (SR9857): closes the selected clip's track's gaps but a faded gap stays open (THE `close-gaps keep` word, one undo step)
        TetraNode::Button { id: "open-recent".into(), label: "Open Previous".into(), action: SMessage::Input { target: SURFACE.into(), text: "open-recent 2".into() } }, // STRIARECENTOPEN (SR9816): the previous document of the recent list in this window (entry 1 is this one; a literal: the helper would make the id `open-recent 2`)
        button("retitle-edit", "Retitle"), // STRIATITLEEDITBUTTON (SR9881): the entry line opens holding `retitle <the selected title's text>`; Return retypes it in one undo step
        button("relink-edit", "Relink Reel"), // STRIAWATCHRELINKBUTTON (SR9941): the entry line opens holding `relink <the first lost reel, else the selected clip's reel> <its file>`; Return relinks it
        button("headers", "Hdr"), button("label", "Label"), button("loop", "Loop"), button("heal", "Heal"), button("through", "Through"), button("goto-sel", "Go Sel"), button("through-marks", "Thru Marks"), button("goto-edit", "Go Edit"), button("goto-redo", "Go Redo"), button("track-clear", "Clear Track"), button("goto-saved", "Go Saved"), button("changed", "Changed ?"), button("track-clear-after", "Clear After"), button("track-clear-before", "Clear Before"), button("track-clear-marks", "Clear Marks Span"), button("track-cut-marks", "Cut Marks Span"), TetraNode::TextField { id: nle_face::HELP_FIELD.into(), placeholder: "find a key".into(), action: quartzite::tetra::TextAction::ConsoleInput, secret: false }, button("help", "?"), // STRIAUNDOHISTORY (SR876): the undo history on the message line; NLE5DKEYSHELPBUTTON (SR765): the keys help overlay on / off (THE `help` verb, like `?`); STRIAAUDIOCROSSFADE (SR860): Xfade puts / takes the selected audio clip's head crossfade; STRIAXFADECURVEBUTTON (SR925): Curve swaps its curve linear / equal; STRIAHELPMORE (SR977): the help query field before it; STRIATRACKSTHREE (SR9038): the track header column on / off; STRIACLIPLABEL (SR9203): the selection's colour label stepped (THE `label` verb); STRIAPLAYLOOP (SR9253): the play loop on / off (THE `loop` verb); STRIACLIPHEAL (SR9261): the selected through edits healed (THE `heal` verb); STRIACLIPHEALMORE (SR9281): every clip on a through edit selected (THE `through` verb); STRIAGOTOSELECTION (SR9288): the playhead to the selection (THE `goto-sel` verb); STRIATHROUGHMARK (SR9299): the through edits' dashed ticks shown / hidden (THE `through-marks` verb); STRIAGOTOEDIT (SR9305): the playhead to where the last edit changed the timeline (THE `goto-edit` verb); STRIAGOTOREDO (SR9326): the playhead to where the next redo changes the timeline (THE `goto-redo` verb); STRIATRACKCLEAR (SR9321): the selected clip's track emptied (THE `track-clear` verb); STRIAGOTOSAVED (SR9344): the playhead to where the timeline differs from the saved one (THE `goto-saved` verb); STRIACHANGEDNOTE (SR9360): a note of how the timeline differs from the saved one (THE `changed` verb); STRIATRACKCLEARSIDE (SR9359): the selected clip's track cleared after / before the playhead (THE `track-clear-after` / `track-clear-before` verbs); STRIATRACKCLEARMARKS (SR9380): the selected clip's track cleared between the export marks (THE `track-clear-marks` verb); STRIATRACKCUTMARKS (SR9407): the selected clip's track cut between the export marks, the span closed (THE `track-cut-marks` verb)
    ])
}

/// NLE2-SPLIT (SR339): the preview Surface (number 0) over the transport row, the tracks Surface (number 1) under it.
fn split_tree() -> TetraNode {
    TetraNode::VStack(vec![TetraNode::Surface { id: PREVIEW_SURFACE.into() }, transport(), TetraNode::Surface { id: TRACKS_SURFACE.into() }])
}

/// The tree this run declares: `--split`'s, else the editor tree (with `--two-surfaces` its aux Surface).
fn tree(c: &Cli) -> TetraNode {
    if c.split { bin_tree(c, split_tree()) } else if c.two { editor_tree_for(true) } else { editor_tree() }
}

/// The face routed by the tree's `SurfaceMap`: split over the preview and tracks Surfaces, else on the editor's.
fn route(c: &Cli, face: Face) -> Face {
    let map = SurfaceMap::of(&tree(c)); let face = keys_file(c, face); // STRIAKEYSCONFIG (SR9161): `--keys <file>` (file tail)
    if c.split {
        bin_route(c, &map, face.on_surfaces(map.number(PREVIEW_SURFACE).unwrap_or(0), map.number(TRACKS_SURFACE).unwrap_or(1))) // STRIAPROJECTBIN (SR885): and the bin's Surface with --bin (file tail)
    } else {
        face.on_surface(map.number(SURFACE).unwrap_or(0))
    }
}

/// The witness's `"surfaces"` / `"fnvs"` fields, with `--split` only (the default line is unchanged).
fn blits_json(c: &Cli, blits: &[SMessage]) -> String {
    if !c.split {
        return String::new();
    }
    let fnvs: Vec<String> = blits
        .iter()
        .filter_map(|m| match m {
            SMessage::SurfaceBlit { pixels, .. } => Some(format!("\"{:016x}\"", nle_face::fnv1a(pixels))),
            _ => None,
        })
        .collect();
    format!(",\"surfaces\":{},\"fnvs\":[{}]", fnvs.len(), fnvs.join(","))
}

#[cfg(test)]
mod split_tests {
    use super::*;

    /// NLE2-SPLIT M3: the split tree numbers the preview 0 and the tracks 1 and carries the one transport row; a gesture
    /// on the preview Surface is not taken, the same on the tracks Surface is the NLE2B trim; the witness's fields.
    #[test]
    fn split_witness_two_surfaces() {
        let m = SurfaceMap::of(&split_tree());
        assert_eq!((m.number(PREVIEW_SURFACE), m.number(TRACKS_SURFACE), m.number(SURFACE)), (Some(0), Some(1), None));
        let TetraNode::VStack(top) = split_tree() else { panic!("not a VStack") };
        let TetraNode::VStack(one) = editor_tree() else { panic!("not a VStack") };
        assert_eq!(format!("{:?}", top[1]), format!("{:?}", one[1]), "the one transport row");
        let c = Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: false, peak_cache: false };
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        assert_eq!(face.canvas, (320, 96));
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "at:12:0,aux:press:81:36,aux:move:105:36,aux:release", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((&face.state.timeline, face.state.undo_depth()), (&tl0, 0));
        let errors = drive_on(&mut face, "press:81:36,move:105:36,release", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline, tl0.trim_in(0, 1, 3).unwrap());
        assert_eq!(presses_json(&c, &presses), r#","presses":[[0,false],[1,true]]"#);
        let j = blits_json(&c, &face.frames());
        assert!(j.starts_with(r#","surfaces":2,"fnvs":[""#) && j.len() == r#","surfaces":2,"fnvs":["","#.len() + 2 * 16 + 3, "{j}");
        assert_eq!(blits_json(&Cli { split: false, ..c }, &face.frames()), "");
    }
}

// ---- NLEPLAYAUDIO (LEDGER SR676): the window's audio device (named tail block) ----

/// The editor's audio rate: the device's and the render's (`Face::with_audio` sets the Sources' rate to it).
const AUDIO_HZ: u32 = 48_000;

/// The window's face with sound: `stria::media::resonance_out` at [`AUDIO_HZ`] installed by `Face::with_audio`, its engine
/// held in `engine` (no resonance dependency here); `--mute` or no device leaves the face silent and says why.
fn play_audio(c: &Cli, engine: &mut Option<Box<dyn std::any::Any>>, face: Face) -> Face {
    if c.mute {
        eprintln!("[STRIA] :: nle audio=none why=mute");
        return face;
    }
    match stria::media::resonance_out(AUDIO_HZ) {
        Some((e, feed)) => {
            *engine = Some(Box::new(e));
            eprintln!("[STRIA] :: nle audio={AUDIO_HZ}");
            face.with_audio(Box::new(feed), AUDIO_HZ)
        }
        None => {
            eprintln!("[STRIA] :: nle audio=none why=no-device");
            face
        }
    }
}

// ---- NLEFACEEXPORT (LEDGER SR694): the witness's export reading (named tail block) ----
/// The witness's `"export"` field, only while an export runs (`Face::export_progress`); the default line is unchanged.
fn export_json(face: &Face) -> String {
    face.export_progress().map(|(d, t)| format!(",\"export\":{{\"done\":{d},\"total\":{t},\"audio\":\"{}\"{}{}}}", json_str(&face.export_audio().unwrap_or_default()), face.export_pass().map(|(k, n)| format!(",\"pass\":{k},\"passes\":{n}")).unwrap_or_default(), face.export_eta().map(|e| format!(",\"eta_secs\":{}", nle_face::eta_secs(e))).unwrap_or_default() + &face.export_stall().map(|s| format!(",\"stalled_secs\":{}", nle_face::eta_secs(s))).unwrap_or_default())).unwrap_or_default() // STRIAWITNESSJSONESCAPEVOCAB (SR9978): through the one escape fn (file tail); NLE5DEXPORTMESSAGEAUDIO (SR756): the running job's audio word; NLE5DEXPORTMESSAGEETA (SR796): eta_secs while known; NLE5DEXPORTMESSAGEETASTALLWITNESS (SR825): stalled_secs while stalled; NLEFACEEXPORTPASSJSON (SR1097): pass / passes after audio under two-pass
}

// ---- NLE5DEXPORTRANGE (LEDGER SR717): the witness's marked range (named tail block) ----
/// The witness's `"range"` field, only when both marks are set (`Face::marks`); the default line is unchanged.
fn range_json(face: &Face) -> String {
    match face.marks() {
        (Some(a), Some(b)) => format!(",\"range\":[{a},{b}]"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod exportrange_tests {
    use super::*;

    /// NLE5DEXPORTRANGE (SR717): `in` / `out` ride the verb road; the ruler-seek script sets the marks and the witness line
    /// carries them; a face with no marks (or one) adds nothing.
    #[test]
    fn nle5dexportrange_witness_range_field() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, "in").as_deref(), Some([SMessage::Input { text, .. }]) if text == "in"));
        assert!(matches!(token(&mut face, "out").as_deref(), Some([SMessage::Input { text, .. }]) if text == "out"));
        assert_eq!(range_json(&face), "");
        assert!(drive(&mut face, "ruler:5,in").is_empty());
        assert_eq!((face.marks(), range_json(&face)), ((Some(5), None), String::new()));
        assert!(drive(&mut face, "ruler:15,out").is_empty());
        assert_eq!(range_json(&face), r#","range":[5,15]"#);
    }
}

// ---- STRIAINFOREEL (LEDGER SR743): the witness's selected reel (named tail block) ----
/// The witness's `"reel"` field, only while a clip is selected: the face's message idle text (`Face::reel_line`,
/// `<reel>: <codec> <W>x<H> <profile> <bit rate>`); the default line is unchanged.
fn reel_json(face: &Face) -> String {
    face.reel_line().map(|s| format!(",\"reel\":\"{}\"", json_str(&s))).unwrap_or_default() // STRIAWITNESSESCAPE (SR9283): JSON-escaped through the one escape fn (file tail)
}

#[cfg(test)]
mod striainforeel_tests {
    use super::*;

    /// STRIAINFOREEL M3: `at:12:0` selects reel B's clip on V1 and the witness's field names it; with nothing selected it is
    /// absent (the default line unchanged).
    #[test]
    fn reel_field_only_while_a_clip_is_selected() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(reel_json(&face), "");
        let errors = drive(&mut face, "at:12:0");
        assert!(errors.is_empty(), "{errors:?}");
        let j = reel_json(&face);
        assert!(j.starts_with(",\"reel\":\"B: utp1 64x48 ~") && j.ends_with(" kb/s\""), "{j}");
        println!("striainforeel witness: {j}");
    }
}

// ---- NLETRANSITIONFACE (LEDGER SR691): the Kind / Ease buttons, the `kind:` / `ease:` tokens and the JSON `ease` (named tail block) ----

#[cfg(test)]
mod transitionface_tests {
    use super::*;

    /// M3: `transition:T:I` selects the dissolve, `kind:W007` / `ease:inout` are timeline_core's verbs with their argument,
    /// bare `kind` / `ease` (the buttons' words) cycle; the JSON value names the kind and the ease.
    #[test]
    fn nletransitionface_witness_kind_and_ease() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl0), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "transition:0:0,kind:W007,ease:inout");
        assert!(errors.is_empty(), "{errors:?}");
        let json = transition_json(&face);
        assert!(json.contains(r#""kind":"W007","ease":"inout""#), "{json}");
        assert!(drive(&mut face, "kind,ease").is_empty());
        let json = transition_json(&face);
        assert!(json.contains(r#""kind":"W021","ease":"linear""#), "{json}");
        assert_eq!(face.state.undo_depth(), 4);
        assert_eq!(drive(&mut face, "kind:W008"), vec![format!("kind W008: {}; usage: {}", timeline_core::EditError::Transition, timeline_core::editor::KIND_USAGE)]); // STRIAENTRYUSAGE (SR9210): the refused code names its usage
    }
}

// ---- NLE5DKEYSHELP (LEDGER SR744): the witness's keys help reading (named tail block) ----
/// The witness's `"help"` field, only while the keys help shows (`Face::help_shown`); the default line is unchanged.
fn help_json(face: &Face) -> String {
    if face.help_shown() { ",\"help\":true".into() } else { String::new() }
}

#[cfg(test)]
mod nle5dkeyshelp_tests {
    use super::*;

    fn face() -> Face {
        let (tl, src) = nle_face::synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// NLE5DKEYSHELP M3: `--do help` shows the help and the line carries `"help":true`; a second `help` hides it (the field
    /// absent); `key:?` shows it; a following `key:End` only dismisses it (no seek: not playing, rate 1).
    #[test]
    fn help_field_while_the_help_shows() {
        let mut f = face();
        assert_eq!(help_json(&f), "");
        let errors = drive(&mut f, "help");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(help_json(&f), ",\"help\":true");
        drive(&mut f, "help");
        assert_eq!(help_json(&f), "");
        let errors = drive(&mut f, "key:?");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(f.help_shown());
        let errors = drive(&mut f, "key:End");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((f.help_shown(), f.playing, f.rate), (false, false, 1));
        println!("nle5dkeyshelp witness: help -> ,\"help\":true; key:? shows; key:j dismisses unapplied");
    }
}

// ---- NLE5DKEYSHELPBUTTON (LEDGER SR765): the `?` transport button — the keys help word on the bar (named tail block) ----

#[cfg(test)]
mod nle5dkeyshelpbutton_tests {
    use super::*;

    /// NLE5DKEYSHELPBUTTON M3: the transport row's LAST button is `help` labelled `?`, firing the face's `help` word; driving
    /// that word (the `--do` road the click takes) carries `"help":true` on the line, a second press clears it.
    #[test]
    fn help_button_is_the_last_and_toggles_the_help() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::Button { id, label, action }) = row.last() else { panic!("no last button") };
        assert_eq!((id.as_str(), label.as_str()), ("help", "?"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "help"));
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(help_json(&f), "");
        let errors = drive(&mut f, text);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(help_json(&f), ",\"help\":true");
        let errors = drive(&mut f, text);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(help_json(&f), "");
        println!("nle5dkeyshelpbutton witness: last button {id} {label:?} -> ,\"help\":true, again -> cleared");
    }
}

// ---- NLE5DEXPORTMESSAGEAUDIO (LEDGER SR756): the witness's export object names its audio (named tail block) ----
#[cfg(test)]
mod exportaudio_tests {
    use super::*;

    /// NLE5DEXPORTMESSAGEAUDIO (SR756): while an export runs the `"export"` object carries `"audio"` (the paused seam,
    /// `Face::export_paused_at`, exports `png` with the default `wav`); once it is cancelled and joined the field is gone.
    #[test]
    fn nle5dexportmessageaudio_witness_export_audio_field() {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("nle5dexportmessageaudio-witness");
        let _ = std::fs::remove_dir_all(&dir);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.export_paused_at(&dir, "png", 3).unwrap();
        let t0 = std::time::Instant::now();
        while face.export_progress() != Some((3, 35)) {
            assert!(t0.elapsed() < std::time::Duration::from_secs(60), "reading {:?}", face.export_progress());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let j = export_json(&face); let (head, eta) = j.split_once(",\"eta_secs\":").expect("eta while it runs"); assert_eq!(head, r#","export":{"done":3,"total":35,"audio":"wav""#); assert!(eta.strip_suffix('}').and_then(|t| t.split(',').next()).is_some_and(|n| n.parse::<u64>().is_ok()), "{j}"); // NLE5DEXPORTMESSAGEETA (SR796): the eta tail is timing-dependent; the head stays byte-exact; NLE5DEXPORTMESSAGEETASTALLWITNESS (SR825): eta_secs read by name (an optional stalled_secs after it)
        assert!(face.cancel_export());
        assert!(face.wait_export());
        assert_eq!(export_json(&face), "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- STRIAINFOREELHOVERDELAY (LEDGER SR789): the witness's tick:N token (named tail block) ----
/// `tick:<n>`: [`Face::tick`] n times (the face clock `serve` runs: playback steps and the hover dwell), no messages; any
/// other token is `None` (so `tick:x` stays a bad token).
fn tick_token(face: &mut Face, tok: &str) -> Option<Vec<SMessage>> {
    let n = tok.strip_prefix("tick:")?.parse::<u32>().ok()?;
    for _ in 0..n {
        face.tick(); face.autosave_tick(); // STRIAAUTOSAVECAP (SR913): serve's clock arm also ticks the autosave (file tail)
    }
    Some(Vec::new())
}

#[cfg(test)]
mod striainforeelhoverdelay_tests {
    use super::*;

    /// STRIAINFOREELHOVERDELAY M3: with B selected, `move:` over A then `tick:<HOVER_DWELL - 1>` still carries B's reel; one
    /// more `tick:1` carries A's; `tick:x` is a bad token.
    #[test]
    fn tick_token_carries_the_dwelt_hover() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0").is_empty());
        let (x, y) = face.layout().point(0, 5);
        let errors = drive(&mut face, &format!("move:{x}:{y},tick:{}", nle_face::HOVER_DWELL - 1));
        assert!(errors.is_empty(), "{errors:?}");
        assert!(reel_json(&face).starts_with(",\"reel\":\"B: "), "{}", reel_json(&face));
        assert!(drive(&mut face, "tick:1").is_empty());
        assert!(reel_json(&face).starts_with(",\"reel\":\"A: "), "{}", reel_json(&face));
        assert_eq!(drive(&mut face, "tick:x"), vec!["bad token tick:x".to_string()]);
        println!("striainforeelhoverdelay witness: move over A + tick:{} -> A's reel", nle_face::HOVER_DWELL);
    }
}

// ---- NLE5DEXPORTMESSAGEETA (LEDGER SR796): the witness's export object carries the remaining time while known (named tail block) ----
#[cfg(test)]
mod exporteta_tests {
    use super::*;

    /// NLE5DEXPORTMESSAGEETA (SR796): a job paused at frame 3 of 35 (`Face::export_paused_at`) carries `"eta_secs":<n>` after
    /// `"audio"`, the head byte-exact and `n` the face's own reading through `nle_face::eta_secs`; once it is cancelled and
    /// joined the field is gone with the object.
    #[test]
    fn nle5dexportmessageeta_witness_eta_secs_field() {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("nle5dexportmessageeta-witness");
        let _ = std::fs::remove_dir_all(&dir);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.export_paused_at(&dir, "png", 3).unwrap();
        let t0 = std::time::Instant::now();
        while face.export_progress() != Some((3, 35)) {
            assert!(t0.elapsed() < std::time::Duration::from_secs(60), "reading {:?}", face.export_progress());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
        let j = export_json(&face);
        let (head, eta) = j.split_once(",\"eta_secs\":").unwrap_or_else(|| panic!("no eta_secs in {j}"));
        assert_eq!(head, r#","export":{"done":3,"total":35,"audio":"wav""#);
        let n: u64 = eta.strip_suffix('}').and_then(|t| t.split(',').next()).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{j}")); // NLE5DEXPORTMESSAGEETASTALLWITNESS (SR825): eta_secs read by name (an optional stalled_secs after it)
        assert!(face.export_eta().is_some_and(|e| nle_face::eta_secs(e) >= n), "{j}: the paused eta only grows");
        assert!(face.cancel_export());
        assert!(face.wait_export());
        assert_eq!(export_json(&face), "");
        println!("nle5dexportmessageeta witness: {j}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- STRIAPAN (LEDGER SR861): the `pan:<x>` token (named tail block) ----
    /// `--do at:12:1,pan:-0.5` selects the audio clip and pans it through the face's `pan <x>` word (timeline_core's verb).
    #[test]
    fn striapan_do_token_pans_the_selected_clip() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:1,pan:-0.5");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selection, Some((1, 1)));
        assert_eq!(face.state.timeline.tracks[1].clips[1].pan_cq8, -64);
        println!("striapan witness: pan:-0.5 -> pan_cq8 {}", face.state.timeline.tracks[1].clips[1].pan_cq8);
    }
}

// ---- NLE5DEXPORTMESSAGEETASTALLWITNESS (LEDGER SR825): the witness's export object carries the stall seconds while stalled (named tail block) ----
#[cfg(test)]
mod exportstall_tests {
    use super::*;

    /// NLE5DEXPORTMESSAGEETASTALLWITNESS (SR825): a job paused at frame 3 of 35 carries no `"stalled_secs"` while fresh; past
    /// SR817's flat 5 s (the mean road: no tick, so the time counts from the start) it carries `"stalled_secs":<n>`, n >= 5,
    /// after `"eta_secs"` (`Face::export_stall` through `nle_face::eta_secs`); once cancelled and joined the object is gone.
    #[test]
    fn nle5dexportmessageetastallwitness_witness_stalled_secs_field() {
        use std::time::{Duration, Instant};
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("nle5dexportmessageetastallwitness-witness");
        let _ = std::fs::remove_dir_all(&dir);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let start = Instant::now();
        face.export_paused_at(&dir, "png", 3).unwrap();
        while face.export_progress() != Some((3, 35)) {
            assert!(start.elapsed() < Duration::from_secs(60), "reading {:?}", face.export_progress());
            std::thread::sleep(Duration::from_millis(1));
        }
        let fresh = export_json(&face);
        if start.elapsed() < Duration::from_secs(4) {
            assert!(!fresh.contains("stalled_secs"), "{fresh}: no stall before the flat 5 s");
        }
        let j = loop {
            let j = export_json(&face);
            if j.contains(",\"stalled_secs\":") {
                break j;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "the paused job never carried stalled_secs: {j}");
            std::thread::sleep(Duration::from_millis(10));
        };
        let (head, stall) = j.split_once(",\"stalled_secs\":").expect("the stall key");
        assert!(head.starts_with(r#","export":{"done":3,"total":35,"audio":"wav""#) && head.contains(",\"eta_secs\":"), "{j}: the key after eta_secs");
        let n: u64 = stall.strip_suffix('}').and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{j}"));
        assert!(n >= 5, "{j}: the stall in whole seconds, 5 or more");
        assert!(face.cancel_export());
        assert!(face.wait_export());
        assert_eq!(export_json(&face), "");
        println!("nle5dexportmessageetastallwitness witness: {j}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- STRIAEXPORTFRAME (LEDGER SR830): the witness's saved frame (named tail block) ----
/// The witness's `"frame"` field: the file the last `frame` verb wrote (`Face::frame_saved`); absent on a fresh face or after
/// a refused `frame` (the default line unchanged).
fn frame_json(face: &Face) -> String {
    face.frame_saved().map(|p| format!(",\"frame\":\"{}\"", json_str(&p.display().to_string()))).unwrap_or_default() // STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
}

#[cfg(test)]
mod striaexportframe_tests {
    use super::*;

    /// STRIAEXPORTFRAME M3: the Frame button sits after Export and fires the face's `frame` word; on a face opened from
    /// `<dir>/reel.edl` it writes `reel-00-00-00-00.png` beside it and the witness carries the path; a fresh face carries
    /// nothing; the `--do frame` road reads `frame: <name>` on the message; no document is refused by name.
    #[test]
    fn striaexportframe_button_writes_and_the_witness_names_it() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let at = row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "frame")).expect("a frame button");
        assert!(matches!(&row[at - 1], TetraNode::Button { id, .. } if id == "export"), "beside Export");
        let TetraNode::Button { label, action, .. } = &row[at] else { panic!("not a button") };
        assert_eq!(label, "Frame");
        assert!(matches!(action, SMessage::Input { target, text } if target == SURFACE && text == "frame"));
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("striaexportframe-witness");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("reel.edl");
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(&doc));
        assert_eq!(frame_json(&face), "");
        assert!(face.on(action));
        let png = dir.join("reel-00-00-00-00.png");
        assert!(png.exists(), "{}", png.display());
        assert_eq!(face.frame_message(), Some("frame: reel-00-00-00-00.png"));
        assert_eq!(frame_json(&face), format!(",\"frame\":\"{}\"", png.display()));
        std::fs::remove_file(&png).unwrap();
        assert_eq!((drive(&mut face, "frame"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("frame: reel-00-00-00-00.png"))); // STRIAFACENOTEUSERS (SR9938): the success line is the note
        assert!(png.exists());
        assert_eq!(frame_json(&face), format!(",\"frame\":\"{}\"", png.display()), "the key outlives the taken message");
        let (tl, src) = nle_face::synth_fixture();
        let mut bare = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut bare, "frame"), vec!["frame: no file (no document path)".to_string()]);
        assert_eq!(frame_json(&bare), "");
        println!("striaexportframe witness: {}", frame_json(&face));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- STRIAMARKERS (LEDGER SR835): the witness's markers (named tail block) ----
/// The witness's `"markers"` field: every marker as `{"t":<tick>,"name":"<name>"}` in tick order, only when the timeline
/// holds one (a `"` in a name shown `'`, `reel_json`'s rule); the default line is unchanged.
fn markers_json(face: &Face) -> String {
    let m = &face.state.timeline.markers;
    if m.is_empty() {
        return String::new();
    }
    let items: Vec<String> = m.iter().map(|k| format!("{{\"t\":{},\"name\":\"{}\"{}}}", k.at, json_str(&k.name), marker_style_json(k))).collect(); // STRIAEXPORTPRESETWITNESS (SR9234): the name JSON-escaped (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `"colour"` / `"len"` when not the default (file tail)
    format!(",\"markers\":[{}]", items.join(","))
}

#[cfg(test)]
mod striamarkers_tests {
    use super::*;

    /// STRIAMARKERS M3: the Mark / Unmark buttons sit before Title (help stays last) and fire the face's words; the
    /// witness carries no `"markers"` on a fresh face, `[{"t":0,"name":"M1"}]` after `mark`, nothing again after `unmark`.
    #[test]
    fn striamarkers_witness_markers_field() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let at = row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "mark")).expect("a mark button");
        assert!(matches!(&row[at + 1], TetraNode::Button { id, .. } if id == "unmark"));
        assert!(matches!(&row[at + 2], TetraNode::Button { id, .. } if id == "title"));
        assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(markers_json(&face), "");
        assert_eq!((drive(&mut face, "mark"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("marked M1 at 00:00:00:00"))); // STRIAFACENOTEUSERS (SR9938): the success line is the note
        assert_eq!(markers_json(&face), r#","markers":[{"t":0,"name":"M1"}]"#);
        assert_eq!((drive(&mut face, "ruler:12,mark"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("marked M2 at 00:00:00:12")));
        assert_eq!(markers_json(&face), r#","markers":[{"t":0,"name":"M1"},{"t":12,"name":"M2"}]"#);
        println!("striamarkers witness: {}", markers_json(&face));
        assert_eq!((drive(&mut face, "unmark,ruler:0,unmark"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("unmarked M1 at 00:00:00:00"))); // STRIAFACENOTEUSERS (SR9938): the ruler click clears the first unmark's note (`laid_clear`), the last one stands
        assert_eq!(markers_json(&face), "");
    }
}

// ---- STRIAINSERTOVERWRITE (LEDGER SR852): the insert / overwrite buttons and the `--do` argument token (named tail block) ----

#[cfg(test)]
mod striainsertoverwrite_tests {
    use super::*;
    use timeline_core::{Clip, SourceId};

    fn face() -> Face {
        let (tl, src) = nle_face::synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// STRIAINSERTOVERWRITE M3: the two buttons sit just before `help`; `--do at:12:0,ruler:15,insert` lays the selected
    /// B 0..10 at 15 on V1 (the witness's `"clip"` reads `15:0:10`), A1 untouched; `insert:A:13:23` is the face's word.
    #[test]
    fn striainsertoverwrite_buttons_and_token() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        { let w: Vec<String> = ["insert", "overwrite", "insert-marked", "overwrite-marked", "insert-all", "insert-marked-all", "target", "source", "src-prev", "src-next", "src-in", "src-out", "unload", "match", "match-back", "bin-sort", "bin-filter", "replace"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIAINSERTMARKS (SR905); STRIAINSERTMARKSKEYSNEXT (SR985); STRIASOURCEVIEWER (SR9045): the source monitor's six buttons before help; STRIAMATCHFRAME (SR9201): match before help; STRIAMATCHREVERSE (SR9224): match-back before help; STRIABINSORT (SR9214): the bin's view buttons before help; STRIACLIPREPLACE (SR9257): `replace` before help
        let mut f = face();
        let a1 = f.state.timeline.tracks[1].clone();
        let errors = drive(&mut f, "at:12:0,ruler:15,insert");
        assert!(errors.is_empty(), "{errors:?}");
        let c = f.state.selected().expect("the laid clip selected");
        assert_eq!(format!("{}:{}:{}", c.at, c.src_in, c.src_out), "15:0:10");
        assert_eq!((c.src, f.state.playhead, f.state.timeline.tracks[0].clips.iter().map(|c| c.end()).max()), (SourceId(1), 25, Some(45)));
        assert_eq!(f.state.timeline.tracks[1], a1, "insert ripples only the target track");
        assert!(matches!(token(&mut f, "insert:A:13:23").as_deref(), Some([SMessage::Input { text, .. }]) if text == "insert A 13 23"));
        let mut g = face();
        let errors = drive(&mut g, "ruler:5,overwrite:A:40:45");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(g.state.timeline.tracks[0].clips[1], Clip::new(SourceId(0), 40, 45, 5));
        println!("striainsertoverwrite witness: at:12:0,ruler:15,insert -> clip 15:0:10, V1 end 45; overwrite:A:40:45 at 5");
    }
}

// ---- STRIATRANSITIONLENGTH (LEDGER SR870): the `dur:<n>` token (named tail block) ----

#[cfg(test)]
mod striatransitionlength_tests {
    use super::*;

    /// M3: `transition:0:0,dur:7` gives the selected dissolve 7 ticks (the JSON `"dur":7`, one undo step); `dur:99` runs
    /// past the incoming clip's handle and is refused by name, the state left.
    #[test]
    fn striatransitionlength_witness_dur_token() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl0), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "transition:0:0,dur:7");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(transition_json(&face).contains(r#""at":10,"dur":7,"#), "{}", transition_json(&face));
        assert_eq!(face.state.undo_depth(), 1);
        let before = face.state.clone();
        assert_eq!(drive(&mut face, "dur:99"), vec![format!("dur 99: {}", timeline_core::EditError::Handle)]);
        assert_eq!(face.state, before);
    }
}

// ---- STRIATIMECODEDISPLAY (LEDGER SR872): the TC button and the witness's `"tc"` reading (named tail block) ----
/// The witness's `"tc"` field: the playhead readout's unit while it is on (`Face::tc_unit`); the default line is unchanged.
fn tc_json(face: &Face) -> String {
    face.tc_unit().map(|u| format!(",\"tc\":\"{}\"", json_str(u.word()))).unwrap_or_default() // STRIAWITNESSJSONESCAPEVOCAB (SR9978): through the one escape fn (file tail)
}

#[cfg(test)]
mod striatimecodedisplay_tests {
    use super::*;

    /// The second-to-last button is `tc` labelled `TC` firing the face's word; `--do tc` carries `"tc":"timecode"`, the next
    /// presses `frames` / `seconds`, the fourth clears the field (the default line has none).
    #[test]
    fn striatimecodedisplay_button_and_json() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "tc")) else { panic!("no button") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold;  STRIADROPFRAMEFACE (SR9078): `goto` sits between `tc` and `help`
        assert_eq!((id.as_str(), label.as_str()), ("tc", "TC"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "tc"));
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(tc_json(&f), "");
        let mut seen = Vec::new();
        for _ in 0..4 {
            let errors = drive(&mut f, text);
            assert!(errors.is_empty(), "{errors:?}");
            seen.push(tc_json(&f));
        }
        assert_eq!(seen, [",\"tc\":\"timecode\"", ",\"tc\":\"frames\"", ",\"tc\":\"seconds\"", ""]);
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striatimecodedisplay witness: tc x4 -> {seen:?}");
    }
}

// ---- STRIACOPYPASTE (LEDGER SR854): the copy / cut / paste buttons and `--do` words (named tail block) ----

#[cfg(test)]
mod striacopypaste_tests {
    use super::*;

    /// `--do at:12:0,copy,ruler:35,paste`: B copied off V1, laid at the ruler's tick on V1 (the selected track), one undo
    /// step; the three buttons sit before the help button.
    #[test]
    fn striacopypaste_witness_copy_paste_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,copy,ruler:35,paste");
        assert!(errors.is_empty(), "{errors:?}");
        let v1 = &face.state.timeline.tracks[0].clips;
        assert_eq!(v1.last().map(|c| (c.src_in, c.src_out, c.at)), Some((0, 10, 35)));
        assert_eq!(face.state.timeline.tracks[1], tl0.tracks[1]);
        assert_eq!((face.state.undo_depth(), face.notes.error.clone()), (1, None));
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let words: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { action: SMessage::Input { text, .. }, .. } => Some(text.clone()), _ => None }).collect();
        assert!(["copy", "cut", "paste"].iter().all(|w| words.iter().any(|x| x == w)) && words.last().map(String::as_str) == Some("help"));
        println!("striacopypaste witness: V1 {:?}", v1.last());
    }
}

// ---- STRIAGAPCLOSE (LEDGER SR857): the witness's close-gaps button word and `gap:<n>` token (named tail block) ----
#[cfg(test)]
mod striagapclose_tests {
    use super::*;

    /// `close-gaps` (the Close Gaps button's word) closes V1's 20..25 gap; `gap:5` opens 5 ticks at the playhead (inside B:
    /// a split), each the timeline_core op by hand; the button is in the transport row before help.
    #[test]
    fn striagapclose_witness_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0,close-gaps").is_empty());
        let closed = tl0.close_gaps(0).unwrap();
        assert_eq!(face.state.timeline, closed);
        assert_eq!(face.state.timeline.tracks[0].clips[2].at, 20);
        assert!(drive(&mut face, "gap:5").is_empty());
        assert_eq!(face.state.timeline, closed.insert_gap(0, 12, 5).unwrap());
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| if let TetraNode::Button { id, .. } = b { Some(id.clone()) } else { None }).collect();
        { let w: Vec<String> = ["close-gaps"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        println!("striagapclose witness: close-gaps -> {:?}", face.state.timeline.tracks[0].clips);
    }
}

// ---- STRIAEXPORTPRESETS (LEDGER SR871): the witness lists the export presets (named tail block) ----
/// `stria-view --presets`: one line per [`stria::nle_export::PRESETS`] row, its own words ([`stria::nle_export::ExportPreset::words`]),
/// the names the face's `export [<dir>] --preset <name>` takes.
fn presets_text() -> String {
    stria::nle_export::PRESETS.iter().map(|p| p.words() + "\n").collect()
}

#[cfg(test)]
mod striaexportpresets_tests {
    use super::*;

    /// The listing is the table: one line per preset, in table order, each naming its video and audio words.
    #[test]
    fn striaexportpresets_lists_the_table() {
        let t = presets_text();
        assert_eq!(t, "web: h264 + aac crf=23 aq=10 scenecut=40\narchive: png + wav\nproxy: h264 + aac:64 crf=32 scale=1/2\n"); // STRIAEXPORTPRESETSNEXT (SR989): proxy names its scale
        assert_eq!(t.lines().count(), stria::nle_export::PRESETS.len());
        assert!(usage().contains("[--presets]"), "{}", usage());
    }
}

// ---- STRIATRACKADDREMOVE (LEDGER SR856): the V+ / A+ / Track - buttons and the `track+:` / `track-:` tokens (named tail block) ----

#[cfg(test)]
mod striatrackaddremove_tests {
    use super::*;

    /// M3: `track+:audio` adds A2 (the JSON `"tracks"` reads 3), `track-:A2` removes it (2) and names it on the message
    /// line (the witness's `errors`), two undo steps; the three buttons' words are VERBS words and sit before `help`, still the last button.
    #[test]
    fn striatrackaddremove_witness_tokens_and_buttons() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "track+:audio").is_empty());
        assert_eq!(face.state.timeline.tracks.len(), 3);
        assert!(face.dirty());
        assert_eq!((drive(&mut face, "track-:A2"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-: removed A2 (0 clips)")), "the note road");
        assert_eq!((face.state.timeline.tracks.len(), face.state.undo_depth()), (2, 2));
        assert_eq!(face.state.timeline, tl);
        assert_eq!(drive(&mut face, "track-:V9"), vec![format!("track- V9: {}", timeline_core::EditError::NoTrack)]);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<&str> = row.iter().map(|b| if let TetraNode::Button { id, .. } = b { id.as_str() } else { "" }).collect();
        { let w: Vec<String> = ["track+ video", "track+ audio", "track-"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        assert!(["track+ video", "track+ audio", "track-"].iter().all(|w| nle_face::VERBS.contains(w)));
    }
}

// ---- STRIATRACKGAIN (LEDGER SR864): the `track-gain:<dB>` token and the Track 0 dB button (named tail block) ----

#[cfg(test)]
mod striatrackgain_tests {
    use super::*;

    /// M3: `at:12:1,track-gain:-6` selects the A1 clip and sets A1's gain (one undo step, the clip's own gain untouched);
    /// the button's bare word puts it back to unity; with nothing selected the word is refused by name on the message road.
    #[test]
    fn striatrackgain_witness_token_and_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        assert!(row.iter().any(|b| matches!(b, TetraNode::Button { id, .. } if id == "track-gain")));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:1,track-gain:-6");
        assert_eq!((errors, face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 -6.0 dB")), "STRIATRACKGAINMSG (SR9880): the success line is the note");
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.timeline.tracks[0].gain_cdb, face.state.undo_depth()), (-600, 0, 1));
        assert!(face.state.timeline.tracks[1].clips.iter().all(|c| c.gain_cdb == 0));
        assert_eq!((drive(&mut face, "track-gain"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 0.0 dB"))); // STRIATRACKGAINSTEP (SR901): the success line
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (0, 2));
        let (tl, src) = nle_face::synth_fixture();
        let mut none = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut none, "track-gain:-6"), Vec::<String>::new(), "nothing selected: track-gain -6 takes the track of the clip under the playhead"); // STRIANOSEL (SR1338, R136)
        println!("striatrackgain witness: track-gain:-6 -> A1 -600 cdB; Track 0 dB -> 0; no selection -> {}", timeline_core::EditError::NoTrack);
    }
}


// ---- STRIACROP (LEDGER SR867): the witness's crop token (named tail block) ----
#[cfg(test)]
mod striacrop_tests {
    use super::*;

    /// STRIACROP (SR867): `crop:L:T:R:B` is timeline_core's `crop L T R B` on the selected clip (one undo step, the clip
    /// carries it); a short token is a bad token; a crop keeping no picture is refused by name on the message row.
    #[test]
    fn striacrop_witness_crop_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,crop:250:0:250:0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.undo_depth(), 1);
        assert_eq!(face.state.selected().map(|c| c.crop), Some(timeline_core::Crop { l: 250, t: 0, r: 250, b: 0 }));
        assert_eq!(drive(&mut face, "crop:1:2"), vec!["bad token crop:1:2".to_string()]);
        assert_eq!(drive(&mut face, "crop:900:0:200:0"), vec![format!("crop 900 0 200 0: {}", timeline_core::EditError::Crop)]);
        assert_eq!(face.state.undo_depth(), 1);
    }
}

// ---- STRIACLIPLINK (LEDGER SR863): the `link` / `unlink` buttons through `--do` (named tail block) ----
#[cfg(test)]
mod striacliplink_tests {
    use super::*;

    /// `--do link` with nothing selected names its refusal; after two clips are selected `link` joins them and a click on
    /// one member selects both; `unlink` parts them; both words are buttons before `help`.
    #[test]
    fn striacliplink_do_link_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "link");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("no such clip"), "{errors:?}");
        f.state.select(0, 0).unwrap();
        f.state.select_add(1, 0).unwrap();
        let errors = drive(&mut f, "link");
        assert!(errors.is_empty(), "{errors:?}");
        f.state.select(0, 0).unwrap();
        assert_eq!(f.state.set, vec![(0, 0), (1, 0)]);
        let errors = drive(&mut f, "unlink");
        assert!(errors.is_empty(), "{errors:?}");
        f.state.select(0, 0).unwrap();
        assert_eq!(f.state.set, vec![(0, 0)]);
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let ids: Vec<&str> = row.iter().map(|b| match b { TetraNode::Button { id, .. } => id.as_str(), _ => "" }).collect();
        { let w = ["unlink", "alone", "select-linked"]; let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| i == x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } { let w: Vec<String> = ["unlink", "unlink-all", "link-av", "select-linked"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIALINKAUTO (SR911): `unlink-all` before help; STRIALINKAUTOFUZZ (SR928): `link-av` after it (SR9837: SR967's alone and SR911 / SR928's unlink-all, link-av each ordered against unlink and select-linked; the fold lays alone after link-av)
        assert!(["unlink", "alone", "select-linked"].iter().all(|w| ids.contains(w)) && ids.last() == Some(&"help"), "{ids:?}"); // STRIAPLAYHEADINFO (SR9438): the words present and help last, whatever words fold before help
        assert!(ids.contains(&"link") && ids.contains(&"unlink") && ids.last() == Some(&"help"), "link, unlink, help last"); // STRIATRACKINFOHOVER (SR9467): relaxed (SR9423's `Track ?` sits before `?`)
        assert!(["unlink", "alone", "select-linked", "selection", "selection-list"].iter().map(|w| ids.iter().position(|i| i == w).expect(w)).collect::<Vec<_>>().windows(2).all(|p| p[0] < p[1]) && ids.last() == Some(&"help"), "{ids:?}");
        let at = |w: &str| ids.iter().position(|i| *i == w); assert!(at("unlink") < at("alone") && at("alone") < at("select-linked") && at("unlink").is_some() && ids.last() == Some(&"help"), "{ids:?}"); // STRIATRANSITIONPICK (SR9497): a position check, not the tail
    }
}

// ---- STRIALINKAUTO (LEDGER SR911): the `unlink-all` button through `--do` (named tail block) ----
#[cfg(test)]
mod strialinkauto_tests {
    use super::*;

    /// `--do unlink-all` parts every link of the face's timeline in one step; the button sits just before `help`.
    #[test]
    fn strialinkauto_do_unlink_all_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl.link_av()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "unlink-all");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((f.state.timeline.clone(), f.state.undo_depth()), (tl, 1));
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        assert_eq!(row.len(), nle_face::VERBS.len() + 1); // SR9837 (b): SR977 STRIAHELPMORE's own form, plus the help query field
    }
}

// ---- STRIALOUDNESSREADOUT (LEDGER SR866): the LUFS transport button — the `loudness` word on the bar (named tail block) ----
#[cfg(test)]
mod strialoudnessreadout_tests {
    use super::*;

    /// STRIALOUDNESSREADOUT M3: the `loudness` button (`LUFS`) sits immediately before `help`; driving its word (the
    /// `--do` road the click takes) starts the measure with no error, and its end puts the face's own line on the message line.
    #[test]
    fn strialoudnessreadout_button_before_help_measures() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "loudness")) else { panic!("no button before help") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold
        assert_eq!((id.as_str(), label.as_str()), ("loudness", "LUFS"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "loudness"));
        let (tl, src) = nle_face::synth_fixture();
        let (tl2, src2) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, text);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(f.loudness_pending());
        assert!(f.wait_loudness());
        let want = nle_face::loudness_reading_line(&stria::nle::loudness_reading(&tl2, 0..tl2.end(), &src2, None), &None); // STRIALOUDNESSNEXT (SR995): the line carries the range and true peak
        assert_eq!(f.notes.note.take(), Some(want.clone())); // STRIAFACENOTEJOBS (SR10033): the job line is the note
        println!("strialoudnessreadout witness: button {id} {label:?} -> {want}");
    }
}

// ---- STRIACOLORLIFT (LEDGER SR869): the `color:<b>:<c>:<s>` token and the JSON `color` (named tail block) ----
/// `,"color":[b,c,s]` while the selected clip carries a grade; empty otherwise (the default line unchanged).
fn color_json(face: &Face) -> String {
    match face.state.selected().map(|c| c.grade) {
        Some(g) if g != timeline_core::Grade::IDENTITY => format!(",\"color\":[{},{},{}]", g.brightness, g.contrast, g.saturation),
        _ => String::new(),
    }
}

#[cfg(test)]
mod striacolorlift_tests {
    use super::*;

    /// M3: `at:12:0` selects B, `color:0:0:-1000` is timeline_core's `color` word (one undo step) and the witness field names
    /// the grade; `color:5000:0:0` is refused by EditError::Grade's name; bare `color` clears it and the field goes.
    #[test]
    fn striacolorlift_witness_color_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(color_json(&face), "");
        let errors = drive(&mut face, "at:12:0,color:0:0:-1000");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(color_json(&face), r#","color":[0,0,-1000]"#);
        assert_eq!(face.state.undo_depth(), 1);
        assert_eq!(drive(&mut face, "color:5000:0:0"), vec![format!("color 5000 0 0: {}", timeline_core::EditError::Grade)]);
        assert_eq!(face.state.undo_depth(), 1);
        assert!(drive(&mut face, "undo").is_empty());
        assert_eq!(color_json(&face), "");
        println!("striacolorlift witness: color:0:0:-1000 -> \"color\":[0,0,-1000]");
    }
}

// ---- STRIAHELPSEARCH (LEDGER SR874): the witness's `help <word>` reading (named tail block) ----
/// `"help_query"` and the shown row count, only while the keys help shows filtered (`help:<word>`, `Face::help_query`);
/// the bare help's line is unchanged.
fn help_search_json(face: &Face) -> String {
    match face.help_query() {
        Some(q) if face.help_shown() => format!(",\"help_query\":\"{}\",\"help_rows\":{}", json_str(q), face.help_rows_shown().len()), // STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
        _ => String::new(),
    }
}

#[cfg(test)]
mod striahelpsearch_tests {
    use super::*;

    /// STRIAHELPSEARCH M3: `--do help:slip` shows the filtered help, the line carries the query and the shown count; a
    /// bare `help` hides it and both fields are gone; `help:zzz` is refused by name.
    #[test]
    fn striahelpsearch_witness_query_field() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(help_search_json(&f), "");
        let errors = drive(&mut f, "help:slip");
        assert!(errors.is_empty(), "{errors:?}");
        let n = nle_face::help_matching("slip").len();
        assert!(n > 0);
        assert_eq!(help_json(&f), ",\"help\":true");
        assert_eq!(help_search_json(&f), format!(",\"help_query\":\"slip\",\"help_rows\":{n}"));
        drive(&mut f, "help");
        assert_eq!((help_json(&f), help_search_json(&f)), (String::new(), String::new()));
        let errors = drive(&mut f, "help:zzz");
        assert_eq!(errors, vec!["help: no key matches \"zzz\"".to_string()]);
        assert!(!f.help_shown());
        println!("striahelpsearch witness: help:slip -> ,\"help_query\":\"slip\",\"help_rows\":{n}");
    }
}

// ---- STRIASOURCEINFO (LEDGER SR875): the witness's standing info line (named tail block) ----
/// The witness's `"info"` field, only while an `info` line stands (`Face::info_text`); the default line is unchanged.
fn info_json(face: &Face) -> String {
    face.info_text().map(|s| format!(",\"info\":\"{}\"", json_str(&s))).unwrap_or_default() // STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
}

#[cfg(test)]
mod striasourceinfo_tests {
    use super::*;

    /// STRIASOURCEINFO M3: the button before `help` fires the face's `info` word; `at:12:0,info` carries reel B's line on
    /// `"info"`; `tick:<INFO_SECS x 25 - 1>` keeps it, one more tick ends it (the field absent); `info` alone is refused by name.
    #[test]
    fn striasourceinfo_button_and_field() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "info")) else { panic!("no button before help") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold
        assert_eq!((id.as_str(), label.as_str()), ("info", "Info"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "info"));
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut f, "info"), vec![format!("info: {}", timeline_core::EditError::NoClip)]);
        assert_eq!(info_json(&f), "");
        let errors = drive(&mut f, "at:12:0,info");
        assert!(errors.is_empty(), "{errors:?}");
        let j = info_json(&f);
        assert!(j.starts_with(",\"info\":\"info: B: utp1 64x48 ~") && j.ends_with(" kb/s\""), "{j}");
        let n = nle_face::INFO_SECS * 25;
        assert!(drive(&mut f, &format!("tick:{}", n - 1)).is_empty());
        assert_eq!(info_json(&f), j, "still standing one tick before the end");
        assert!(drive(&mut f, "tick:1").is_empty());
        assert_eq!(info_json(&f), "");
        println!("striasourceinfo witness: at:12:0,info -> {j}; tick:{n} -> absent");
    }
}

// ---- STRIAMETERCLIPVERB (LEDGER SR902): the meters-reset button and the witness's "clipped" (named tail block) ----
/// The witness's `"clipped"` field: the latched meters (track index, `"master"`), in latch order, only while any latch
/// stands (`Face::meter_clipped`); the default line is unchanged.
fn clipped_json(face: &Face) -> String {
    let keys = face.meter_clipped();
    if keys.is_empty() {
        return String::new();
    }
    let all: Vec<String> = keys.iter().copied().map(|k| k.map(|t| t.to_string()).unwrap_or_else(|| "\"master\"".into())).collect();
    format!(",\"clipped\":[{}]", all.join(","))
}

#[cfg(test)]
mod striameterclipverb_tests {
    use super::*;

    /// STRIAMETERCLIPVERB M3: no latch, no field; +24 dB on track 1 played two ticks latches track 1 and the master;
    /// `meters-reset` (the button's word, through `--do`) clears the field.
    #[test]
    fn clipped_field_only_while_latched() {
        let (tl, src) = nle_face::synth_fixture();
        let face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(clipped_json(&face), "");
        let (mut tl, src) = nle_face::synth_fixture();
        tl.tracks[1].clips.iter_mut().for_each(|c| *c = c.gained(2400));
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "play,tick:2");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(clipped_json(&face), r#","clipped":[1,"master"]"#);
        let errors = drive(&mut face, "meters-reset");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(clipped_json(&face), "");
    }

    /// STRIAMETERCLIPVERB M3: the Reset Meters button sits immediately before `?`, firing the face's `meters-reset`.
    #[test]
    fn reset_button_sits_before_help() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "meters-reset")) else { panic!("no button before help") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold
        assert_eq!((id.as_str(), label.as_str()), ("meters-reset", "Reset Meters"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "meters-reset"));
    }
}

// ---- STRIAPERFPAINTBUDGET (LEDGER SR890): the witness's paint time and the 60-clip budget (named tail block) ----
// `--paint-ms` adds `,"paint_ms":<ms>` at the line's end: the wall time of the witness's ONE `Face::frames` (one
// `paint_role` unsplit, the preview's and the tracks' with `--split`), which is exactly what `serve` pays per repaint. Off by
// default: a wall time differs run to run and the default line stays byte-identical. The flag is read from the arguments
// (no `Cli` field: the tests' two `Cli` literals stay as they are). Owed (handlers.md NLE5b row): NLE-PERF-PREVIEW-CACHE,
// NLE-PERF-PREVIEW-SCALE, NLE-PERF-CANVAS-FILL, NLE-PERF-LABEL-SHAPE, NLE-PERF-ROLE-CULL, NLE-PERF-MESSAGE, NLE-PERF-HELP,
// NLE-PERF-DRAG-SHOWN, NLE-PERF-DAMAGE; NLE-PERF-PIN-REALMEDIA, NLE-PERF-PIN-NUMBER.

/// `--paint-ms` was given (`cli` accepts it and keeps no field for it).
fn paint_ms_on() -> bool {
    std::env::args().skip(1).any(|a| a == "--paint-ms")
}

/// The witness's `"paint_ms"` field: `d` in milliseconds to three decimals when `on`, else nothing (the default line).
fn paint_ms_json(on: bool, d: std::time::Duration) -> String {
    if on { format!(",\"paint_ms\":{:.3}", d.as_secs_f64() * 1000.0) } else { String::new() }
}

#[cfg(test)]
mod striaperfpaintbudget_tests {
    use super::*;
    use std::time::{Duration, Instant};
    use timeline_core::{Clip, Kind};

    /// The ceiling the test asserts (ms, median): generous, a debug build on a shared loaded bench. The 8 ms pin of the
    /// backlog entry is a release-build number the seat sets once it has run this (NLE-PERF-PIN-NUMBER).
    const PAINT_CEILING_MS: f64 = 250.0;

    /// 60 clips on one page at the default zoom: V1 + A1, 30 clips each of 8 ticks back to back (240 ticks = 1920 px at
    /// 8 px per tick), reels A / B alternating, `src_in` (i % 5) * 8 inside 50-frame synth sources (NLE1's, `synth_fixture`'s shape).
    fn sixty_clips() -> (Timeline, Sources) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = (0..30i64).map(|i| Clip::new(if i % 2 == 0 { a } else { b }, (i % 5) * 8, (i % 5) * 8 + 8, i * 8)).collect();
        }
        let mut src = Sources::new(&tl);
        for (id, base) in [(a, 0u32), (b, 1000)] {
            src.add(id, stria::nle::synth_source(base, 50, 25)).expect("synthetic source opens");
        }
        (tl, src)
    }

    /// One warm `frames()`, then 20 timed: (min, median, max) in ms; every blit is the whole 1920x1200 canvas.
    fn time_frames(face: &mut Face) -> (f64, f64, f64) {
        assert_eq!(face.frames().len(), 1);
        let mut ms: Vec<f64> = (0..20)
            .map(|_| {
                let t0 = Instant::now();
                let blits = face.frames();
                let d = t0.elapsed().as_secs_f64() * 1000.0;
                assert!(matches!(blits.as_slice(), [SMessage::SurfaceBlit { width: 1920, height: 1200, .. }]));
                d
            })
            .collect();
        ms.sort_by(|x, y| x.total_cmp(y));
        (ms[0], ms[ms.len() / 2], ms[ms.len() - 1])
    }

    /// STRIAPERFPAINTBUDGET M3: the field is absent unless asked for, and reads milliseconds to three decimals.
    #[test]
    fn striaperfpaintbudget_field_off_by_default() {
        assert_eq!(paint_ms_json(false, Duration::from_micros(1234)), "");
        assert_eq!(paint_ms_json(true, Duration::from_micros(1234)), r#","paint_ms":1.234"#);
    }

    /// STRIAPERFPAINTBUDGET M3: a 60-clip timeline at 1920x1200 with a clip selected (handles, the reel message line) and the
    /// playhead mid-page (a preview decodes): the paint PRINTED with labels, without, and with the keys help; only the
    /// generous ceiling is asserted (the 64x48 synth reels under-measure the preview: NLE-PERF-PIN-REALMEDIA).
    #[test]
    fn striaperfpaintbudget_sixty_clips_paint() {
        let mut runs = Vec::new();
        for (name, labels, script) in [("labels", true, "at:120:0"), ("nolabels", false, "at:120:0"), ("help", true, "at:120:0,help")] {
            let (tl, src) = sixty_clips();
            let mut face = Face::new(EditorState::new(tl), src, (1920, 1200), PixelOrder::Rgba, labels);
            let errors = drive(&mut face, script);
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(face.state.timeline.tracks.iter().map(|t| t.clips.len()).sum::<usize>(), 60);
            assert!(face.state.selected().is_some(), "at:120:0 selects a clip");
            let (min, med, max) = time_frames(&mut face);
            assert!(med < PAINT_CEILING_MS, "{name}: median paint {med:.3} ms over the {} ms ceiling", PAINT_CEILING_MS);
            runs.push(format!("{name} {min:.3}/{med:.3}/{max:.3}"));
        }
        println!("striaperfpaintbudget witness: 60 clips 1920x1200 paint_ms min/median/max {}", runs.join(" "));
    }
}

// ---- STRIAOPACITYFACE (LEDGER SR898): `--do opacity:<n>` and the two opacity buttons (named tail block) ----
#[cfg(test)]
mod striaopacityface_tests {
    use super::*;

    /// `--do at:12:0,opacity:50` sets the clicked clip to 50 % through the typed word with no error; the transport's two
    /// opacity buttons sit right before the help button and fire their VERBS words; `opacity+` then names `opacity: 60 %`.
    #[test]
    fn striaopacityface_do_opacity_and_buttons() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,opacity:50");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| c.opacity), Some(50));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        let p = ids.iter().position(|i| i == "opacity-").expect("opacity-"); assert_eq!(&ids[p..p + 3], &["opacity-".to_string(), "opacity+".to_string(), "opacity-key".to_string()]); // fold: the position-free form (sibling pins went stale)
        assert!(ids.windows(3).any(|w| w == ["opacity-", "opacity+", "opacity-key"])); // STRIAGAPCLOSESYNC (SR9375): the Close Sync Gaps button sits before help; STRIAGAPCLOSETRACKS (SR9351): the Close All Gaps button sits before help; STRIAGAPCLOSEALL (SR9329): the Close Gaps button sits before help; STRIAGAPWORDSKEYS (SR9307): the four gap buttons sit before help; STRIAOPACITYKEYSFACE (SR9085): the two key buttons now sit between these and help; STRIAGAPLONGEST (SR9476): position-based, survives later words before help
        let errors = drive(&mut face, "opacity+");
        assert!(errors.is_empty(), "{errors:?}"); assert_eq!(face.message_text().as_deref(), Some("opacity: 60 %")); // STRIAOPACITYNEXT (SR993): the step's percent is a note, not an error
        assert_eq!(face.state.selected().map(|c| c.opacity), Some(60));
        println!("striaopacityface: buttons {:?}; opacity+ -> {errors:?}", &ids[n - 3..]);
    }
}

// ---- STRIAPASTEINSERT (LEDGER SR896): the paste-insert / paste-over buttons and `--do` words (named tail block) ----

#[cfg(test)]
mod striapasteinsert_tests {
    use super::*;

    /// `--do at:12:0,copy,ruler:12,paste-insert`: B copied off V1, laid at tick 12 on V1 rippling the rest; the two
    /// buttons sit before the help button.
    #[test]
    fn striapasteinsert_witness_paste_insert_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,copy,ruler:12,paste-insert");
        assert!(errors.is_empty(), "{errors:?}");
        let v1: Vec<(i64, i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.src_in, c.src_out, c.at)).collect();
        assert!(v1.contains(&(0, 10, 12)) && v1.contains(&(2, 10, 22)), "{v1:?}");
        assert_eq!(face.state.timeline.tracks[1], tl0.tracks[1]);
        assert_eq!((face.state.undo_depth(), face.notes.error.clone()), (1, None));
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let words: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { action: SMessage::Input { text, .. }, .. } => Some(text.clone()), _ => None }).collect();
        let p = words.iter().position(|w| w == "paste-insert").expect("paste-insert"); assert!(words[p..p + 2] == ["paste-insert", "paste-over"] && words.last().map(String::as_str) == Some("help")); // STRIACLIPDUP (SR9202): the dup buttons now sit between these and help
        println!("striapasteinsert witness: V1 {v1:?}");
    }
}

// ---- STRIASNAPTOGGLE (LEDGER SR892): the `snap` transport button — the drag snap default on / off (named tail block) ----
#[cfg(test)]
mod striasnaptoggle_tests {
    use super::*;

    /// STRIASNAPTOGGLE M3: the transport row's second-to-last button is `snap` (before `help`), firing the face's `snap`
    /// word; driving it (the `--do` road the click takes) turns the snap default off and names it on the message line
    /// (the witness's errors list), a second press turns it back on.
    #[test]
    fn striasnaptoggle_button_before_help_drives_the_word() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "snap")) else { panic!("not a button") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold
        assert_eq!((id.as_str(), label.as_str()), ("snap", "Snap"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "snap"));
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.snap_on());
        assert_eq!((drive(&mut f, text), f.notes.note.as_deref()), (Vec::<String>::new(), Some("snap: off"))); // STRIASNAPNEXT (SR990): the snap line is a note, not an error
        assert!(!f.snap_on());
        assert_eq!((drive(&mut f, text), f.notes.note.as_deref()), (Vec::<String>::new(), Some("snap: on"))); // STRIASNAPNEXT (SR990): the snap line is a note, not an error
        assert!(f.snap_on());
        println!("striasnaptoggle witness: button {id} {label:?} -> snap: off, again -> snap: on");
    }
}

// ---- STRIARECENTFILES (LEDGER SR884): the recent documents through Principia's store (named tail block) ----

/// STRIARECENTFILES (SR884): a window's `<edl>` goes first in Principia's `stria.recent` (canonicalized, else as given),
/// folded by `nle_face::remember_doc` and written through quartzite's host prefs get / set (`chrome_rows::stored_str` /
/// `store_str`: the SAVERECENT SR391 road, one store). `--synth` records nothing.
fn remember_recent(c: &Cli) {
    use quartzite::widgets::chrome_rows::{store_str, stored_str};
    let Some(edl) = c.edl.as_deref() else { return };
    let path = std::fs::canonicalize(edl).unwrap_or_else(|_| std::path::PathBuf::from(edl));
    if let Some(row) = nle_face::remember_doc(&path, stored_str(nle_face::RECENT_NS, nle_face::RECENT_KEY).as_deref()) {
        store_str(nle_face::RECENT_NS, nle_face::RECENT_KEY, row);
    }
}

/// STRIARECENTFILES (SR884): the `recent` token asks the witness line for the recent list; it sends the face nothing.
fn recent_token(tok: &str) -> Option<Vec<SMessage>> {
    (tok == "recent").then(Vec::new)
}

/// STRIARECENTFILES (SR884): the witness's `"recent"` field, only when the script names `recent` (the default line is
/// unchanged and reads no store).
fn recent_json(c: &Cli) -> String {
    if !recent_asked(c.script.as_deref()) {
        return String::new();
    }
    recent_json_of(quartzite::widgets::chrome_rows::stored_str(nle_face::RECENT_NS, nle_face::RECENT_KEY).as_deref())
}

/// STRIARECENTFILES (SR884): the script names the `recent` token.
fn recent_asked(script: Option<&str>) -> bool {
    script.unwrap_or("").split(',').any(|t| t == "recent")
}

/// STRIARECENTFILES (SR884): `,"recent":["<path>",...]` of a stored row, newest first (JSON-escaped through `json_str`, as `errors`).
fn recent_json_of(stored: Option<&str>) -> String {
    let all: Vec<String> = nle_face::recent_docs(stored).iter().map(|p| format!("\"{}\"", json_str(p))).collect(); // STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
    format!(",\"recent\":[{}]", all.join(","))
}

#[cfg(test)]
mod striarecentfiles_tests {
    use super::*;

    /// STRIARECENTFILES M3: `recent` is a witness token that sends the face nothing and raises no error.
    #[test]
    fn striarecentfiles_token_is_quiet() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "recent");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.playhead, face.state.undo_depth(), face.dirty()), (0, 0, false));
        assert_eq!(recent_token("recent").map(|m| m.len()), Some(0));
        assert!(recent_token("recently").is_none());
    }

    /// STRIARECENTFILES M3: the field's shapes: an unset row is an empty list, newest first, a quote JSON-escaped.
    #[test]
    fn striarecentfiles_json_shapes() {
        assert_eq!(recent_json_of(None), ",\"recent\":[]");
        assert_eq!(recent_json_of(Some("/p/b.edl\n/p/a.edl")), ",\"recent\":[\"/p/b.edl\",\"/p/a.edl\"]");
        assert_eq!(recent_json_of(Some("/p/say \"hi\".edl")), ",\"recent\":[\"/p/say \\\"hi\\\".edl\"]");
    }

    /// STRIARECENTFILES M3: a script without `recent` adds no field (and reads no store).
    #[test]
    fn striarecentfiles_default_line_unchanged() {
        assert!(!recent_asked(None));
        assert!(!recent_asked(Some("play,play,meters")));
        assert!(!recent_asked(Some("recently")));
        assert!(recent_asked(Some("play,recent")));
    }
}

// ---- STRIAGRADEFACE (LEDGER SR899): the grade step buttons (named tail block) ----
#[cfg(test)]
mod striagradeface_tests {
    use super::*;

    /// M3: `at:12:0` selects B; `bright+` and `sat-` are the transport buttons' words (one undo step each) and the
    /// witness's `color` field reads the stepped grade.
    #[test]
    fn striagradeface_witness_buttons() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,bright+,sat-");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(color_json(&face), r#","color":[50,0,-50]"#);
        assert_eq!(face.state.undo_depth(), 2);
        println!("striagradeface witness: bright+,sat- -> \"color\":[50,0,-50]");
    }
}

// ---- STRIAUNDOHISTORY (LEDGER SR876): the History button and the witness's history line (named tail block) ----
#[cfg(test)]
mod striaundohistory_tests {
    use super::*;

    /// The transport row carries `history` right before `help`; `--do ...,history` puts the undo history line on the
    /// message (the witness's `note`, SR10051: the face note alone) and commits nothing.
    #[test]
    fn striaundohistory_button_and_line() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<&str> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.as_str()), _ => None }).collect();
        { let w: Vec<String> = ["history"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = (drive(&mut f, "at:12:0,split,history"), f.notes.note.as_deref().map(str::to_string)); // STRIAFACENOTEHISTORY (SR10051): the line is the note
        assert_eq!(errors, (Vec::<String>::new(), Some("history: 1 split".to_string())));
        assert_eq!(f.state.undo_depth(), 1);
    }
}

// ---- STRIAKEYBOARDMAP (LEDGER SR886): the witness's --keys overlay (named tail block) ----
#[cfg(test)]
mod striakeyboardmap_tests {
    use super::*;

    /// STRIAKEYBOARDMAP M3: the face `--keys "p play"` builds takes `key:p` as play (the overlay first); a refused map
    /// leaves the static table and its reason on the message row.
    #[test]
    fn keys_overlay_through_the_script() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_keymap("p play");
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        assert!(!face.playing);
        assert!(drive(&mut face, "key:p").is_empty());
        assert!(face.playing, "p plays through the overlay");
        let (tl, src) = nle_face::synth_fixture();
        let face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_keymap("p spilt");
        assert_eq!(face.notes.error.as_deref(), Some("keys: line 1: unknown action \"spilt\""));
        assert!(face.keymap().is_empty());
        println!("striakeyboardmap witness: --keys \"p play\" + key:p -> playing");
    }
}

// ---- STRIAPANFACE (LEDGER SR897): the three pan buttons before `?` (named tail block) ----
#[cfg(test)]
mod striapanface_tests {
    use super::*;

    /// The transport row's three buttons just before `?` are `pan-` / `pan` / `pan+`; `--do at:12:1,pan+,pan+` pans the
    /// selected audio clip two eighths right and each press reads the pan on the message row.
    #[test]
    fn striapanface_buttons_pan_the_clip() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<&str> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.as_str()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        { let w = ["pan-", "pan", "pan+"]; let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); assert_eq!(ids[ids.len() - 1], "help"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let lines = drive(&mut face, "at:12:1,pan+,pan+");
        assert!(lines.is_empty(), "{lines:?}"); assert_eq!(face.notes.note.as_deref(), Some("pan: R 25")); // STRIAPANNEXT (SR994): the reading is the face note, not an error line
        assert_eq!(face.state.timeline.tracks[1].clips[1].pan_cq8, 32);
        println!("striapanface witness: pan+ x2 -> {lines:?}");
    }
}

// ---- STRIACROPFACE (LEDGER SR900): the witness's crop words and the Uncrop button (named tail block) ----
#[cfg(test)]
mod striacropface_tests {
    use super::*;

    /// STRIACROPFACE (SR900): `crop-l+` / `crop-r+` step the selected clip's crop (one undo step each); `crop` clears it (a
    /// third); the transport's button before `?` is `Uncrop`, firing the `crop` word.
    #[test]
    fn striacropface_witness_crop_words() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,crop-l+,crop-r+");
        assert!(errors.is_empty(), "{errors:?}");
        let s = timeline_core::editor::CROP_STEP;
        assert_eq!(face.state.selected().map(|c| c.crop), Some(timeline_core::Crop { l: s, t: 0, r: s, b: 0 }));
        assert_eq!(face.state.undo_depth(), 2);
        assert!(drive(&mut face, "crop").is_empty());
        assert_eq!((face.state.selected().map(|c| c.crop), face.state.undo_depth()), (Some(timeline_core::Crop::NONE), 3));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "crop")) else { panic!("no button before help") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold
        assert_eq!((id.as_str(), label.as_str()), ("crop", "Uncrop"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "crop"));
    }
}

// ---- STRIAPOSITIONSCALE (LEDGER SR879): the witness's pip / scale tokens and button (named tail block) ----
#[cfg(test)]
mod striapositionscale_tests {
    use super::*;

    /// STRIAPOSITIONSCALE (SR879): `pip` (the VERBS word and its button), `pip:X:Y`, `scale:S` and `pip:off` are
    /// timeline_core's words on the selected clip, one undo step each; a rect off the frame is refused by name on the
    /// message row; a malformed token is a bad token.
    #[test]
    fn striapositionscale_witness_pip_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,pip,scale:100,pip:0:0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.undo_depth(), 3);
        assert_eq!(face.state.selected().map(|c| c.xform), Some(timeline_core::Xform { x: 0, y: 0, s: 100 }));
        assert_eq!(drive(&mut face, "pip:1:2:3"), vec!["bad token pip:1:2:3".to_string()]);
        assert_eq!(drive(&mut face, "pip:950:0"), vec![format!("pip 950 0: {}", timeline_core::EditError::Xform)]);
        assert!(drive(&mut face, "pip:off").is_empty());
        assert_eq!((face.state.undo_depth(), face.state.selected().map(|c| c.xform)), (4, Some(timeline_core::Xform::NONE)));
    }
}

// ---- STRIAPROJECTBIN (LEDGER SR885): the bin Surface in the split tree, the `bin:<row>` token, the witness's bin rows (named tail block) ----

/// `--bin`: the split tree with the source bin Surface ([`nle_face::BIN_SURFACE`]) last, so it is number 2 and the
/// preview / tracks numbers stay 0 / 1. Without `--bin` the tree is returned unchanged.
fn bin_tree(c: &Cli, t: TetraNode) -> TetraNode {
    match t {
        TetraNode::VStack(mut v) if c.bin => {
            v.push(TetraNode::Surface { id: nle_face::BIN_SURFACE.into() });
            TetraNode::VStack(v)
        }
        t => t,
    }
}

/// `--bin`: the split face with its bin on the tree's bin Surface (`Face::with_bin`).
fn bin_route(c: &Cli, map: &SurfaceMap, face: Face) -> Face {
    if c.bin { face.with_bin(map.number(nle_face::BIN_SURFACE).unwrap_or(2)) } else { face }
}

/// `bin:<row>`: a click on that bin row, stamped with the bin's Surface number and sent through `Face::on` here (so
/// `drive_on`'s stamping does not move it to the tracks Surface). `None` with no bin (a bad token).
fn bin_token(face: &mut Face, tok: &str) -> Option<Vec<SMessage>> {
    if tok == "bin:header" { return bin_header_token(face); } let row = tok.strip_prefix("bin:")?.parse::<usize>().ok()?; // STRIABINHEADERTOKEN (SR9269): the header slot's click (file tail)
    let b = face.bin()?;
    let (x, y) = timeline_core::view::bin_point(row + face.bin_top()); // STRIABINSORT (SR9214): the SHOWN row, under the header when it shows (file tail)
    face.on(&SMessage::BrowserClick(x, y, b.n));
    Some(Vec::new())
}

/// The witness's `"bin"` field with `--bin` only: each source's reel, duration as timecode and kind (the default line is
/// unchanged).
fn bin_json(c: &Cli, face: &Face) -> String {
    if !c.bin {
        return String::new();
    }
    let tl = &face.state.timeline;
    let fps = tl.fps().unwrap_or(25);
    let rows: Vec<String> = bin_shown_rows(face) // STRIABINSORT (SR9214): THE shown order (file tail)
        .iter()
        .map(|r| format!("{{\"reel\":\"{}\",\"dur\":\"{}\",\"kind\":\"{}\"{}}}", json_str(&r.reel), edl::timecode(r.duration, fps), r.kind.name(), bin_facts_json(face, r.src))) // STRIASEQBIN (SR9187): `"facts"` when the reel has some (file tail); STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
        .collect();
    format!(",\"bin\":[{}]", rows.join(",")) + &bin_view_json(face) // STRIABINSORT (SR9214): the view, when not the default (file tail)
}

#[cfg(test)]
mod striaprojectbin_tests {
    use super::*;
    use timeline_core::{Clip, Mode, SourceId};

    fn bin_cli() -> Cli {
        Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false }
    }

    /// `--split --bin` numbers the bin Surface 2 (preview 0, tracks 1); `--split` alone is today's tree; the routed face
    /// carries the bin and its three blits.
    #[test]
    fn striaprojectbin_tree_numbers_the_bin_two() {
        let c = bin_cli();
        let m = SurfaceMap::of(&tree(&c));
        assert_eq!((m.number(PREVIEW_SURFACE), m.number(TRACKS_SURFACE), m.number(nle_face::BIN_SURFACE)), (Some(0), Some(1), Some(2)));
        assert_eq!(format!("{:?}", tree(&Cli { bin: false, ..bin_cli() })), format!("{:?}", split_tree()));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        assert_eq!(face.bin().map(|b| b.n), Some(2));
        let frames = face.frames();
        assert_eq!(frames.len(), 3);
        assert!(blits_json(&c, &frames).starts_with(r#","surfaces":3,"fnvs":[""#));
    }

    /// `ruler:15,bin:1` lays reel B's whole range at 15 on V1 (SR852's `insert B 0 50`, one undo step); the witness's bin
    /// field lists both reels; without a bin `bin:1` is a bad token.
    #[test]
    fn striaprojectbin_token_inserts_and_json_lists_the_sources() {
        let c = bin_cli();
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        assert_eq!(bin_json(&c, &face), r#","bin":[{"reel":"A","dur":"00:00:02:00","kind":"AV"},{"reel":"B","dur":"00:00:02:00","kind":"AV"}]"#);
        assert_eq!(bin_json(&Cli { bin: false, ..bin_cli() }, &face), "");
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "ruler:15,bin:1", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 50, 15), Mode::Insert).unwrap());
        assert_eq!((face.state.undo_depth(), face.state.playhead), (1, 65));
        let (tl, src) = nle_face::synth_fixture();
        let mut plain = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut plain, "bin:1"), vec!["bad token bin:1".to_string()]);
        println!("striaprojectbin witness: --split --bin --do ruler:15,bin:1 -> B 0..50 at 15 on V1, undo 1, playhead 65");
    }
}

// ---- STRIATCSET (LEDGER SR908): the witness's `tc:<unit>` token and the `t` key (named tail block) ----
#[cfg(test)]
mod striatcset_tests {
    use super::*;

    /// `tc:frames` / `tc:off` set the readout (no error; `"tc"` reads frames, then absent); `tc:bogus` is the face's one
    /// error naming `tc`; `key:t` cycles from off to timecode. No undo step, not dirty.
    #[test]
    fn striatcset_do_tc_unit_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut f, "tc:frames").is_empty());
        assert_eq!(tc_json(&f), ",\"tc\":\"frames\"");
        assert!(drive(&mut f, "tc:off").is_empty());
        assert_eq!(tc_json(&f), "");
        let errors = drive(&mut f, "tc:bogus");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("tc:"), "{errors:?}");
        assert_eq!(tc_json(&f), "");
        assert!(drive(&mut f, "key:t").is_empty());
        assert_eq!(tc_json(&f), ",\"tc\":\"timecode\"");
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striatcset witness: tc:frames, tc:off, tc:bogus refused, key:t -> timecode");
    }
}

// ---- STRIAINSERTMARKS (LEDGER SR905): the insert-marked / overwrite-marked buttons through `--do` (named tail block) ----

#[cfg(test)]
mod striainsertmarks_tests {
    use super::*;
    use timeline_core::SourceId;

    /// STRIAINSERTMARKS M3: the two buttons sit just before `help`; `--do at:12:0,ruler:5,in,ruler:9,out,insert-marked`
    /// lays the selected B 0..4 at 5 on V1 (the witness's `"clip"` reads `5:0:4`), the playhead at the out mark.
    #[test]
    fn striainsertmarks_buttons_and_drive() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        { let w: Vec<String> = ["insert-marked", "overwrite-marked", "insert-all", "insert-marked-all", "target"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIAINSERTMARKSKEYSNEXT (SR985)
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let a1 = f.state.timeline.tracks[1].clone();
        let errors = drive(&mut f, "at:12:0,ruler:5,in,ruler:9,out,insert-marked");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        let c = f.state.selected().expect("the laid clip selected");
        assert_eq!(format!("{}:{}:{}", c.at, c.src_in, c.src_out), "5:0:4");
        assert_eq!((c.src, f.state.playhead, f.state.timeline.marks), (SourceId(1), 9, (Some(5), Some(9))));
        assert_eq!(f.state.timeline.tracks[1], a1, "insert ripples only the target track");
        println!("striainsertmarks witness: at:12:0,ruler:5,in,ruler:9,out,insert-marked -> clip 5:0:4, playhead 9");
    }
}

// ---- STRIATRACKGAINSTEP (LEDGER SR901): the Track - / Track + buttons and the success line (named tail block) ----

#[cfg(test)]
mod striatrackgainstep_tests {
    use super::*;

    /// M3: both step buttons are on the row (help still last); `at:12:1,track-gain-` steps A1 one dB down in one undo step
    /// and the message road carries the success line; `track-gain+` brings it back to unity.
    #[test]
    fn striatrackgainstep_witness_buttons_and_line() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        for w in ["track-gain-", "track-gain+"] {
            assert!(row.iter().any(|b| matches!(b, TetraNode::Button { id, .. } if id == w)), "{w}");
        }
        assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!((drive(&mut face, "at:12:1,track-gain-"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 -1.0 dB")));
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (-100, 1));
        assert_eq!((drive(&mut face, "track-gain+"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 0.0 dB")));
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (0, 2));
        println!("striatrackgainstep witness: track-gain- -> A1 -1.0 dB; track-gain+ -> 0.0 dB");
    }
}

// ---- STRIAGAPSBLACK (LEDGER SR909): the witness's bare `gap` button word (named tail block) ----
#[cfg(test)]
mod striagapsblack_tests {
    use super::*;

    /// The Gap button sits before Close Gaps (help stays last); its word `gap` (the `--do gap` token) opens one second at the
    /// playhead: 25 ticks at the synth fixture's 25 fps, the timeline_core op by hand.
    #[test]
    fn striagapsblack_gap_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| if let TetraNode::Button { id, .. } = b { Some(id.clone()) } else { None }).collect();
        { let w: Vec<String> = ["gap", "close-gaps"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0,gap").is_empty());
        assert_eq!(face.state.timeline, tl0.insert_gap(0, 12, 25).unwrap());
        println!("striagapsblack witness: gap -> {:?}", face.state.timeline.tracks[0].clips);
    }
}

// ---- STRIAKEYMAPSTORE (LEDGER SR917): the window's key map from Principia's store (named tail block) ----

/// STRIAKEYMAPSTORE (SR917): a window's key map: `--keys` wins, else Principia's `stria.keys` row through quartzite's host
/// prefs get (`chrome_rows::stored_str`, read once here at the open), else "" (the built-in KEYS). The witness never calls it.
fn window_keys(c: &Cli) -> String {
    nle_face::keys_text(c.keymap.as_deref(), || quartzite::widgets::chrome_rows::stored_str(nle_face::KEYS_NS, nle_face::KEYS_KEY))
}

// ---- STRIAPASTEKEYS (LEDGER SR921): the clipboard chords as the surfaces send them (named tail block) ----

/// `key:Ctrl+c` / `key:Meta+c` is the `BrowserCopy` and `key:Ctrl+v` / `key:Meta+v` the `BrowserPaste` (an empty text:
/// the face ignores it) both surfaces send for the chord; `None` for any other token (`key:Ctrl+x` and
/// `rawkey:` names go on as `BrowserKey`; the rest of GTK's rule: `striawitnessgtkkeys_chord`, file tail).
fn striapastekeys_token(tok: &str) -> Option<Vec<SMessage>> {
    match tok {
        "key:Ctrl+c" | "key:Meta+c" => Some(vec![SMessage::BrowserCopy]),
        "key:Ctrl+v" | "key:Meta+v" => Some(vec![SMessage::BrowserPaste(String::new())]),
        _ => tok.strip_prefix("key:").and_then(striawitnessgtkkeys_chord).map(|m| vec![m]), // STRIAWITNESSGTKKEYS (SR9405): any other Ctrl / Meta chord on c, v or a as GTK sends it (file tail)
    }
}

#[cfg(test)]
mod striapastekeys_tests {
    use super::*;

    /// `--do at:12:0,key:Ctrl+c,ruler:35,key:Ctrl+v`: B copied off V1 through the copy chord, laid at tick 35 through the
    /// paste chord (one undo step); then `ruler:12,rawkey:Ctrl+Shift+V` (the KEYS row itself) pastes rippling V1.
    #[test]
    fn striapastekeys_witness_chord_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        assert!(matches!(striapastekeys_token("key:Meta+c").as_deref(), Some([SMessage::BrowserCopy])));
        assert!(striapastekeys_token("key:Ctrl+x").is_none());
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,key:Ctrl+c,ruler:35,key:Ctrl+v");
        assert!(errors.is_empty(), "{errors:?}");
        let v1 = &face.state.timeline.tracks[0].clips;
        assert_eq!(v1.last().map(|c| (c.src_in, c.src_out, c.at)), Some((0, 10, 35)));
        assert_eq!(face.state.timeline.tracks[1], tl0.tracks[1]);
        assert_eq!((face.state.undo_depth(), face.notes.error.clone()), (1, None));
        let mut face = Face::new(EditorState::new(tl0.clone()), nle_face::synth_fixture().1, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,key:Ctrl+c,ruler:12,rawkey:Ctrl+Shift+V");
        assert!(errors.is_empty(), "{errors:?}");
        let v1: Vec<(i64, i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.src_in, c.src_out, c.at)).collect();
        assert!(v1.contains(&(0, 10, 12)) && v1.contains(&(2, 10, 22)), "{v1:?}");
        println!("striapastekeys witness: V1 {v1:?}");
    }
}

// ---- STRIAUNDOHISTORYDRAG (LEDGER SR912): the witness's `history:<n>` token (named tail block) ----
#[cfg(test)]
mod striaundohistorydrag_tests {
    use super::*;

    /// `--do ...,history:<n>` is the face's `history <n>`: the top n undo entries on the message line (the witness's
    /// `note`, SR10051; a refused count stays in `errors`), nothing committed.
    #[test]
    fn striaundohistorydrag_count_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = (drive(&mut f, "at:12:0,split,history:1"), f.notes.note.as_deref().map(str::to_string)); // STRIAFACENOTEHISTORY (SR10051): the line is the note
        assert_eq!(errors, (Vec::<String>::new(), Some("history: 1 split".to_string())));
        assert_eq!(f.state.undo_depth(), 1);
        let errors = drive(&mut f, "history:0");
        assert_eq!(errors, vec!["history: \"0\" is not a count 1..=256".to_string()]);
        assert_eq!(f.state.undo_depth(), 1);
    }
}

// ---- STRIAAUTOSAVECAP (LEDGER SR913): the witness's autosave reading (named tail block) ----
/// The witness's `"autosaved"` field, only while an autosave this session wrote (or recovered) stands
/// (`Face::autosaved`); the default line is unchanged.
fn autosaved_json(face: &Face) -> String {
    if face.autosaved().is_some() { ",\"autosaved\":true".into() } else { String::new() }
}

#[cfg(test)]
mod striaautosavecap_tests {
    use super::*;

    /// STRIAAUTOSAVECAP M3: a face opened from a document carries no field; one split then `tick:<60 s at 25 fps>` (the
    /// clock arm's autosave tick) writes `<stem>.autosave.edl` and the field reads true; `save` removes it and the field.
    #[test]
    fn striaautosavecap_witness_autosaved_field() {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("striaautosavecap-witness");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("cut.edl");
        let (tl, src) = nle_face::synth_fixture();
        std::fs::write(&doc, edl::write(&tl, "cut").unwrap()).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(doc.as_path()));
        assert_eq!(autosaved_json(&face), "");
        assert!(drive(&mut face, "at:12:0,split").is_empty());
        assert!(face.dirty());
        assert_eq!(autosaved_json(&face), "", "nothing written before the clock");
        let ticks = format!("tick:{}", nle_face::AUTOSAVE_SECS * 25);
        let errors = drive(&mut face, &ticks);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(nle_face::autosave_path(&doc).is_file());
        assert_eq!(autosaved_json(&face), r#","autosaved":true"#);
        assert!(drive(&mut face, "save").is_empty());
        assert!(!nle_face::autosave_path(&doc).exists());
        assert_eq!(autosaved_json(&face), "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- STRIATRACKGAINKEYS (LEDGER SR926): the witness's key tokens reach the audio words (named tail block) ----
#[cfg(test)]
mod striatrackgainkeys_tests {
    use super::*;

    /// M3: `at:12:1,key:v` steps the clicked A1 clip's gain one step down (the gain line); `key::` steps A1's track one
    /// dB down (the `key:` prefix is stripped before the `:` split); `key:Q` mutes A1 with no line; three undo steps.
    #[test]
    fn striatrackgainkeys_witness_key_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!((drive(&mut face, "at:12:1,key:v"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("gain -1.0 dB"))); // STRIACLIPGAINMSG (SR9893): the success line is the note
        assert_eq!((drive(&mut face, "key::"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 -1.0 dB")));
        assert!(drive(&mut face, "key:Q").is_empty());
        assert_eq!((face.state.timeline.tracks[1].muted, face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (true, -100, 3));
        println!("striatrackgainkeys witness: key:v -> gain -1.0 dB; key:: -> A1 -1.0 dB; key:Q mutes A1");
    }
}

// ---- STRIALINKAUTOFUZZ (LEDGER SR928): the `link-av` button through `--do` (named tail block) ----
#[cfg(test)]
mod strialinkautofuzz_tests {
    use super::*;

    /// `--do link-av` links the face's V1 / A1 pairs in one step; the button sits just before `help`.
    #[test]
    fn strialinkautofuzz_do_link_av_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "link-av");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((f.state.timeline.clone(), f.state.undo_depth()), (tl.link_av(), 1));
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        assert_eq!(row.len(), nle_face::VERBS.len() + 1); // SR9837 (b): SR977 STRIAHELPMORE's own form, plus the help query field
    }
}

// ---- STRIAGAPSALLTRACKS (LEDGER SR929): the witness's `close-gaps:all` token (named tail block) ----
#[cfg(test)]
mod striagapsalltracks_tests {
    use super::*;

    /// `close-gaps:all` (the argument word `close-gaps all`) closes V1's and A1's 20..25 gaps with nothing selected: the
    /// timeline_core op by hand, no message (no fade removed).
    #[test]
    fn striagapsalltracks_witness_token() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "close-gaps:all").is_empty());
        assert_eq!(face.state.timeline, tl0.close_gaps_all().unwrap());
        assert_eq!((face.state.timeline.tracks[0].clips[2].at, face.state.timeline.tracks[1].clips[2].at), (20, 20));
        println!("striagapsalltracks witness: close-gaps:all -> {:?}", face.state.timeline.tracks[1].clips);
    }
}

// ---- STRIAPROXYBUTTONS (LEDGER SR930): the Proxy Off / Proxy All buttons and the witness's attached reels (named tail block) ----
/// The witness's `"proxy"` field, only while some reel has an attached proxy (`Face::proxy_reels`); the default line is
/// unchanged.
fn proxy_json(face: &Face) -> String {
    let reels = face.proxy_reels();
    if reels.is_empty() {
        return String::new();
    }
    let list: Vec<String> = reels.iter().map(|r| format!("\"{}\"", json_str(r))).collect(); // STRIAWITNESSESCAPE (SR9283): JSON-escaped through the one escape fn (file tail)
    format!(",\"proxy\":[{}]", list.join(","))
}

#[cfg(test)]
mod striaproxybuttons_tests {
    use super::*;

    /// STRIAPROXYBUTTONS M3: the two buttons sit right before `?`, each firing its own VERBS word; with nothing selected
    /// the face refuses by name.
    #[test]
    fn striaproxybuttons_buttons_precede_help() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let n = row.len();
        for (b, (want, lab)) in ["proxy-off", "proxy-all"].iter().map(|w| row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == w)).expect("a proxy button")).zip([("proxy-off", "Proxy Off"), ("proxy-all", "Proxy All")]) { // SR9837 (b): found by id (seat ruling 9, d7c7fe82e, verbatim)
            let TetraNode::Button { id, label, action } = b else { panic!("not a button") };
            assert_eq!((id.as_str(), label.as_str()), (want, lab));
            let SMessage::Input { target, text } = action else { panic!("not an Input") };
            assert_eq!((target.as_str(), text.as_str()), (SURFACE, want));
        }
        { let ids: Vec<&str> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.as_str()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect(); let w = ["proxy-off", "proxy-all"]; let i = ids.iter().position(|x| *x == w[0]).expect(w[0]); assert_eq!(&ids[i..i + 2], &w[..]); let v = &nle_face::VERBS; let j = v.iter().position(|x| *x == w[0]).expect(w[0]); assert_eq!(&v[j..j + 2], &w[..]); assert_eq!(v[v.len() - 1], "help"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut f, "proxy-off"), vec!["proxy: no clip selected".to_string()]);
        assert_eq!(drive(&mut f, "proxy-all"), vec!["proxy: all: no reel has a source path".to_string()]);
        println!("striaproxybuttons witness: Proxy Off / Proxy All before ?");
    }

    /// STRIAPROXYBUTTONS M3: no proxy attached -> no `"proxy"` field; `proxy:purge` is a token the face takes.
    #[test]
    fn striaproxybuttons_proxy_field_absent_without_proxy() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(proxy_json(&f), "");
        assert_eq!(drive(&mut f, "proxy:purge"), vec!["proxy: no clip selected".to_string()]);
        assert_eq!(proxy_json(&f), "");
        println!("striaproxybuttons witness: no proxy -> no field; proxy:purge -> no clip selected");
    }
}

// ---- STRIAAUTOSAVEKEEPREAD (LEDGER SR933): the witness's `recover:1` token (named tail block) ----
#[cfg(test)]
mod striaautosavekeepread_tests {
    use super::*;

    /// STRIAAUTOSAVEKEEPREAD M3: `recover:1` is the word `recover 1` at the face: with no kept file beside the document it
    /// is refused by name (`recover: no autosave (<stem>.autosave.1.edl)`); `recover:2` is refused as one generation.
    #[test]
    fn striaautosavekeepread_witness_recover_1() {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("striaautosavekeepread-witness");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("cut.edl");
        let (tl, src) = nle_face::synth_fixture();
        std::fs::write(&doc, edl::write(&tl, "cut").unwrap()).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(doc.as_path()));
        let keep = nle_face::autosave_keep_path(&doc);
        assert_eq!(drive(&mut face, "recover:1"), vec![format!("recover: no autosave ({})", keep.display())]);
        assert_eq!(drive(&mut face, "recover:2"), vec!["recover: one older autosave is kept: recover 1".to_string()]);
        assert_eq!(face.state.undo_depth(), 0, "a refused recover pushes nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- STRIAUNDOJUMP (LEDGER SR934): the witness's `undo:<n>` / `redo:<n>` tokens (named tail block) ----
#[cfg(test)]
mod striaundojump_tests {
    use super::*;

    /// `--do ...,undo:<n>` / `redo:<n>` are the face's `undo <n>` / `redo <n>`: n steps, the landing named on the message
    /// line (the witness's `note`, SR10044).
    #[test]
    fn striaundojump_count_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!((drive(&mut f, "at:12:0,split,undo:1"), f.notes.note.as_deref()), (Vec::<String>::new(), Some("undo 1: back to before \"split\" (0 back, 1 forward)"))); // STRIAFACENOTEUNDO (SR10044): the landing line is the note; STRIAUNDOSTATUSJUMP (SR9934): both depths on the landing
        assert_eq!((f.state.undo_depth(), f.state.redo_depth()), (0, 1));
        assert_eq!((drive(&mut f, "redo:1"), f.notes.note.as_deref()), (Vec::<String>::new(), Some("redo 1: forward to after \"split\" (1 back, 0 forward)"))); // STRIAFACENOTEUNDO (SR10044): the landing line is the note; STRIAUNDOSTATUSJUMP (SR9934): both depths on the landing
        assert_eq!((f.state.undo_depth(), f.state.redo_depth()), (1, 0));
    }
}

// ---- STRIAXFORMPRESETS (LEDGER SR938): the witness's corner tokens and scale step buttons (named tail block) ----
#[cfg(test)]
mod striaxformpresets_tests {
    use super::*;

    /// STRIAXFORMPRESETS (SR938): `pip:bl` (a corner preset) and `scale-` / `scale+` (VERBS words, their buttons) are
    /// timeline_core's words on the selected clip, one undo step each, no error; a step off the frame is refused by name;
    /// an unknown corner is a bad token.
    #[test]
    fn striaxformpresets_witness_corner_and_step_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,pip:bl,scale+,scale-,scale-");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.undo_depth(), 4);
        assert_eq!(face.state.selected().map(|c| c.xform), Some(timeline_core::Xform { x: 50, y: 750, s: 200 }));
        assert_eq!(drive(&mut face, "pip:xx"), vec!["bad token pip:xx".to_string()]);
        assert!(drive(&mut face, "pip:off").is_empty());
        assert_eq!(drive(&mut face, "scale+"), vec![format!("scale+: {}", timeline_core::EditError::Xform)]);
        assert_eq!(face.state.undo_depth(), 5);
    }
}

// ---- STRIAHELPSEARCHLIVE (LEDGER SR941): the witness's live help filter (named tail block) ----
#[cfg(test)]
mod striahelpsearchlive_tests {
    use super::*;

    /// STRIAHELPSEARCHLIVE M3: with the help shown, `key:s` `key:l` narrow the help (the line carries `"help_query":"sl"`
    /// and the shown count), `key:BackSpace` widens it to `"s"`; nothing is applied (not playing).
    #[test]
    fn striahelpsearchlive_witness_typed_query() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "help,key:s,key:l");
        assert!(errors.is_empty(), "{errors:?}");
        let n = nle_face::help_matching("sl").len();
        assert_eq!(help_search_json(&f), format!(",\"help_query\":\"sl\",\"help_rows\":{n}"));
        assert!(!f.playing);
        let errors = drive(&mut f, "key:BackSpace");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.help_query(), Some("s"));
        assert!(f.help_shown());
        println!("striahelpsearchlive witness: help,key:s,key:l -> ,\"help_query\":\"sl\",\"help_rows\":{n}");
    }
}

// ---- STRIASOURCEINFOKEY (LEDGER SR942): the witness reads the Ctrl+i chord (named tail block) ----
#[cfg(test)]
mod striasourceinfokey_tests {
    use super::*;

    /// STRIASOURCEINFOKEY M3: `at:12:0,key:Ctrl+i` stands reel B's line on `"info"` (the `key:` token, no new code).
    #[test]
    fn striasourceinfokey_key_field() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "at:12:0,key:Ctrl+i");
        assert!(errors.is_empty(), "{errors:?}");
        let j = info_json(&f);
        assert!(j.starts_with(",\"info\":\"info: B: utp1 64x48 ~") && j.ends_with(" kb/s\""), "{j}");
        println!("striasourceinfokey witness: at:12:0,key:Ctrl+i -> {j}");
    }
}

// ---- STRIANUDGEMORE (LEDGER SR944): the witness's nudge words (named tail block) ----
/// `nudge:<d>` -> the face word `nudge <d>` (timeline_core's `editor::nudge_words` takes the count: signed, nonzero); a bare
/// `nudge…` word that is a KEYS action (`nudge-`, `nudge+`, `nudge-10`, `nudge+10`) -> itself; each as the surface's
/// `Input`; `nudge:<tc>` (a text with `:` / `;`, STRIATCENTRYNUDGE SR9902) -> `nudge <tc>`. Any other token is `None` (so `nudge:0`, `nudge:x`, `nudge+7` stay bad tokens).
fn nudge_token(tok: &str) -> Option<Vec<SMessage>> {
    let text = match tok.strip_prefix("nudge:") {
        Some(d) => timeline_core::editor::nudge_words(&format!("nudge {d}")).map(|d| format!("nudge {d}")).or_else(|| d.contains([':', ';']).then(|| format!("nudge {d}")))?, // STRIATCENTRYNUDGE (SR9902): `nudge:<tc>` -> the face word `nudge <tc>` (file tail)
        None if tok.starts_with("nudge") && nle_face::KEYS.iter().any(|&(_, a)| a == tok) => tok.to_string(),
        None => return None,
    };
    Some(vec![SMessage::Input { target: SURFACE.into(), text }])
}

#[cfg(test)]
mod strianudgemore_tests {
    use super::*;

    /// STRIANUDGEMORE M3: `--do` takes the nudge words: `nudge+` one frame, `nudge+10` ten, `nudge:-3` a free count, each
    /// one commit with the message line's new `at`; `nudge:0`, `nudge:x` and `nudge+7` are bad tokens.
    #[test]
    fn do_takes_the_nudge_words() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:30:0").is_empty());
        assert_eq!(face.state.selection, Some((0, 2)));
        assert_eq!(drive(&mut face, "nudge+"), vec!["nudge: at 26 (00:00:01:01)".to_string()]);
        assert_eq!(drive(&mut face, "nudge+10"), vec!["nudge: at 36 (00:00:01:11)".to_string()]);
        assert_eq!(drive(&mut face, "nudge:-3"), vec!["nudge: at 33 (00:00:01:08)".to_string()]);
        assert_eq!(face.state.undo_depth(), 3);
        for t in ["nudge:0", "nudge:x", "nudge+7"] {
            assert_eq!(drive(&mut face, t), vec![format!("bad token {t}")]);
        }
        assert_eq!(face.state.selected().map(|c| c.at), Some(33));
        println!("stria-view strianudgemore witness: nudge+ / nudge+10 / nudge:-3 -> at 33, three commits");
    }
}

// ---- STRIAEXPORTPRESETSMORE (LEDGER SR948): the `Preset` transport button picks the face's export preset (named tail block) ----

#[cfg(test)]
mod striaexportpresetsmore_tests {
    use super::*;

    /// The button just before `?` is `preset` labelled `Preset`, firing the face's `preset` word; driving it (the `--do`
    /// road the click takes) steps THE table in order and back to none, each step a note on the message line, no error.
    #[test]
    fn striaexportpresetsmore_button_picks_the_preset() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "preset")) else { panic!("no button before help") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold
        assert_eq!((id.as_str(), label.as_str()), ("preset", "Preset"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "preset"));
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(f.export_preset(), None);
        for want in ["web", "archive", "proxy"] {
            let errors = drive(&mut f, text);
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(f.export_preset().map(|p| p.name), Some(want));
            assert!(f.message_text().is_some_and(|m| m.starts_with(&format!("preset {want}: "))), "{:?}", f.message_text());
        }
        let errors = drive(&mut f, text);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((f.export_preset(), f.message_text().as_deref()), (None, Some("preset none: export's own words")));
        println!("striaexportpresetsmore witness: button {id} {label:?} steps web, archive, proxy, none");
    }
}

// ---- STRIASNAPMORE (LEDGER SR952): the witness's drag snap default reading (named tail block) ----
/// The witness's `"snap"` field, only while the drag snap default is off (`Face::snap_on`); the default line is unchanged.
fn snap_json(face: &Face) -> String {
    if face.snap_on() { String::new() } else { ",\"snap\":false".into() }
}

#[cfg(test)]
mod striasnapmore_tests {
    use super::*;

    /// STRIASNAPMORE M3: the field is absent at the default; `key:n` turns the snap default off (the message line names
    /// it) and the line carries `"snap":false`; the `snap` word turns it back on and the field is absent again.
    #[test]
    fn striasnapmore_snap_field_only_while_off() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(snap_json(&f), "");
        assert_eq!((drive(&mut f, "key:n"), f.notes.note.as_deref()), (Vec::<String>::new(), Some("snap: off"))); // STRIASNAPNEXT (SR990): the snap line is a note, not an error
        assert_eq!(snap_json(&f), ",\"snap\":false");
        assert_eq!((drive(&mut f, "snap"), f.notes.note.as_deref()), (Vec::<String>::new(), Some("snap: on"))); // STRIASNAPNEXT (SR990): the snap line is a note, not an error
        assert_eq!(snap_json(&f), "");
        println!("striasnapmore witness: key:n -> \"snap\":false, snap -> absent");
    }
}

// ---- STRIATRANSITIONMORE (LEDGER SR956): the `dur:HH:MM:SS:FF` token (named tail block) ----

#[cfg(test)]
mod striatransitionmore_tests {
    use super::*;

    /// M3: `transition:0:0,dur:00:00:00:07` gives the selected dissolve 7 ticks at 25 fps (the JSON `"dur":7`, one undo
    /// step); a frame field past the fps (`dur:00:00:00:25`) is refused by name, the state left.
    #[test]
    fn striatransitionmore_witness_dur_timecode_token() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl0), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "transition:0:0,dur:00:00:00:07");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(transition_json(&face).contains(r#""at":10,"dur":7,"#), "{}", transition_json(&face));
        assert_eq!(face.state.undo_depth(), 1);
        let before = face.state.clone();
        assert_eq!(drive(&mut face, "dur:00:00:00:25"), vec![format!("dur 00:00:00:25: {}", timeline_core::EditError::Transition)]);
        assert_eq!(face.state, before);
    }
}

// ---- STRIAMETERSMORE (LEDGER SR962): the witness's "held" — the meters' standing peak holds (named tail block) ----
/// The witness's `"held"` field: each standing peak hold (`Face::meter_held`) as `{"track":<index or "master">,
/// "peak":<held dBFS>}`, in hold order, only while any hold stands; the default line is unchanged.
fn held_json(face: &Face) -> String {
    let held = face.meter_held();
    if held.is_empty() {
        return String::new();
    }
    let all: Vec<String> = held
        .iter()
        .map(|&(k, db)| format!("{{\"track\":{},\"peak\":{db:.2}}}", k.map(|t| t.to_string()).unwrap_or_else(|| "\"master\"".into())))
        .collect();
    format!(",\"held\":[{}]", all.join(","))
}

#[cfg(test)]
mod striametersmore_tests {
    use super::*;

    /// STRIAMETERSMORE M3: no hold, no field; +24 dB on track 1 played two ticks holds track 1 and the master;
    /// `meters-reset` (through `--do`) clears the field.
    #[test]
    fn held_field_only_while_held() {
        let (tl, src) = nle_face::synth_fixture();
        let face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(held_json(&face), "");
        let (mut tl, src) = nle_face::synth_fixture();
        tl.tracks[1].clips.iter_mut().for_each(|c| *c = c.gained(2400));
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "play,tick:2");
        assert!(errors.is_empty(), "{errors:?}");
        let j = held_json(&face);
        assert!(j.starts_with(",\"held\":[") && j.contains("{\"track\":1,\"peak\":") && j.contains("{\"track\":\"master\",\"peak\":"), "{j}");
        let errors = drive(&mut face, "meters-reset");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(held_json(&face), "");
    }
}

// ---- STRIASLIPVIEWMORE (LEDGER SR946): the witness reads the slip / slide pair's size (named tail block) ----
/// The witness's `"slip"` field, only while the face shows a slip / slide pair (`Face::slip_view`, after the line's own
/// paint); the default line is unchanged.
fn slip_json(face: &Face) -> String {
    face.slip_view().map(|s| format!(",\"slip\":\"{}x{}\"", s.width, s.height)).unwrap_or_default()
}

#[cfg(test)]
mod striaslipviewmore_tests {
    use super::*;

    /// STRIASLIPVIEWMORE (SR946): `at:12:0,slip+` (select B, slip it one frame) holds the pair, and after the witness's
    /// paint (`Face::frames`) the field reads two synth frames side by side; no script: no field.
    #[test]
    fn striaslipviewmore_witness_slip_field() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.frames();
        assert_eq!(slip_json(&face), "");
        assert_eq!(drive(&mut face, "at:12:0,slip+"), Vec::<String>::new());
        face.frames();
        assert_eq!(slip_json(&face), ",\"slip\":\"128x48\"");
        assert!(drive(&mut face, "undo").is_empty());
        face.frames();
        assert_eq!(slip_json(&face), "");
        println!("striaslipviewmore witness: at:12:0,slip+ -> ,\"slip\":\"128x48\"; undo -> cleared");
    }
}
// ---- STRIAMARKERSMORE (LEDGER SR966): the Unmark All button and the `mark:<name>` token (named tail block) ----
// The button fires THE `unmark all` word; `mark:<name>` is the witness's spelling of `mark <name>` (`mark:a:b` names `a:b`, SR9894; a name holding
// `,` cannot ride a token). Both land on SR835 / SR895's words through `Face::verb`.

#[cfg(test)]
mod striamarkersmore_tests {
    use super::*;

    /// STRIAMARKERSMORE M3: the Unmark All button sits after Title and before help; `mark:<name>` names a marker and, on a
    /// taken tick, renames it; `unmark all` as a token clears them all; bare `mark` stays the VERBS word.
    #[test]
    fn striamarkersmore_button_and_mark_token() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let at = row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "unmark all")).expect("an unmark all button");
        assert!(row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "title")).is_some_and(|t| t < at)); // SR9837 (b): relative order, later arcs' buttons sit between on the fold
        assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): relative order, later arcs' buttons sit between on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, "mark").as_deref(), Some([SMessage::Input { text, .. }]) if text == "mark"));
        assert_eq!((drive(&mut face, "mark:Intro"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("marked Intro at 00:00:00:00"))); // STRIAFACENOTEUSERS (SR9938): the success line is the note
        assert_eq!((drive(&mut face, "ruler:12,mark:Outro"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("marked Outro at 00:00:00:12")));
        assert_eq!((drive(&mut face, "mark:Opening"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("renamed Outro to Opening at 00:00:00:12")));
        assert_eq!(markers_json(&face), r#","markers":[{"t":0,"name":"Intro"},{"t":12,"name":"Opening"}]"#);
        println!("striamarkersmore witness: {}", markers_json(&face));
        assert_eq!((drive(&mut face, "unmark all"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("unmarked 2 markers")));
        assert_eq!(markers_json(&face), "");
    }
}
// ---- STRIAEXPORTQUEUEMORE (LEDGER SR971): the witness's waiting export count (named tail block) ----
/// The witness's `"queued"` field, only while export requests wait (`Face::export_queued`); the default line is unchanged.
fn queued_json(face: &Face) -> String {
    match face.export_queued() {
        0 => String::new(),
        n => format!(",\"queued\":{n}"),
    }
}

#[cfg(test)]
mod striaexportqueuemore_tests {
    use super::*;

    /// STRIAEXPORTQUEUEMORE (SR971): a paused job with one request queued behind it carries `"queued":1`; `export-clear`
    /// drops it and the field is gone; cancelled and joined, nothing is left.
    #[test]
    fn striaexportqueuemore_witness_queued_field() {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("striaexportqueuemore-witness-a");
        let other = exe.parent().expect("its directory").join("striaexportqueuemore-witness-b");
        let _ = std::fs::remove_dir_all(&dir);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(queued_json(&face), "");
        face.export_paused_at(&dir, "png", 3).unwrap();
        assert!(face.verb(&format!("export {} png", other.display())));
        assert_eq!(queued_json(&face), r#","queued":1"#);
        assert!(face.verb("export-clear"));
        assert_eq!(queued_json(&face), "");
        assert!(face.cancel_export());
        assert!(face.wait_export());
        assert!(!other.exists(), "the dropped request made nothing");
        let _ = std::fs::remove_dir_all(&dir);
        println!("striaexportqueuemore witness: ,\"queued\":1 then cleared");
    }
}
// ---- STRIAFREEZEMORE (LEDGER SR970): the witness's word:arg tokens (named tail block) ----
/// STRIAFREEZEMORE: `freeze:<len>`, `freeze-all:<len>`, `title:<text>`, `retitle:<text>` as the Input word `"<w> <rest>"`, `rest`
/// everything after the FIRST `:` (so `freeze:00:00:01:00` keeps the timecode's colons); `None` for any other token.
fn word_token(tok: &str) -> Option<Vec<SMessage>> {
    let (w, rest) = tok.split_once(':')?;
    matches!(w, "freeze" | "freeze-all" | "title" | "retitle" | "title-style").then(|| vec![SMessage::Input { target: SURFACE.into(), text: format!("{w} {rest}") }])
}

#[cfg(test)]
mod striafreezemore_tests {
    use super::*;

    /// `freeze:00:00:01:00` lays the same 25-tick hold as `freeze:1` (synth_fixture, 25 fps, playhead 5); `freeze:x` is the
    /// freeze word's own refusal by name, not a bad token.
    #[test]
    fn striafreezemore_freeze_timecode_and_seconds_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "ruler:5").is_empty());
        let ph = face.state.playhead;
        let e0 = face.state.timeline.end();
        let errors = drive(&mut face, "freeze:00:00:01:00");
        assert!(errors.is_empty(), "{errors:?}");
        let tc = face.state.timeline.clone();
        assert_eq!(tc.end(), e0 + 25, "a one-second hold");
        assert!(drive(&mut face, "undo").is_empty());
        face.state.seek(ph);
        assert!(drive(&mut face, "freeze:1").is_empty());
        assert_eq!(face.state.timeline, tc, "the timecode and the seconds lay the same hold");
        let errors = drive(&mut face, "freeze:x");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("freeze x: "), "{errors:?}");
        println!("striafreezemore witness: freeze:00:00:01:00 == freeze:1 (+25 ticks); freeze:x -> {}", errors[0]);
    }

    /// `title:Hello world` lays T1 "Hello world"; `retitle:Bye: now` retypes it (the colon after the first kept).
    #[test]
    fn striafreezemore_title_and_retitle_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let text = |f: &Face| f.state.timeline.source_by_reel("T1").and_then(|s| s.title.clone());
        let errors = drive(&mut face, "ruler:12,title:Hello world");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(text(&face).as_deref(), Some("Hello world"));
        let errors = drive(&mut face, "retitle:Bye: now");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(text(&face).as_deref(), Some("Bye: now"));
        assert_eq!(drive(&mut face, "nope:x"), vec!["bad token nope:x".to_string()]);
        println!("striafreezemore witness: title:Hello world -> T1, retitle:Bye: now -> {:?}", text(&face));
    }
}
// ---- STRIACROPMORE (LEDGER SR960): the witness's crop drag on the preview picture (named tail block) ----
#[cfg(test)]
mod striacropmore_tests {
    use super::*;

    /// STRIACROPMORE (SR960): `press` on the preview picture's left edge, `move` a tenth of the picture right, `release`:
    /// the selected clip's left side is cropped 100 (one undo step), through the witness's existing pointer tokens.
    #[test]
    fn striacropmore_witness_crop_drag() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0").is_empty());
        let _ = face.paint();
        let s = face.still().expect("a preview still").clone();
        let l = face.layout();
        let q = timeline_core::SizePolicy::Letterbox.place(s.width as usize, s.height as usize, l.w as usize, l.preview_h as usize).dst;
        let (x, y, dx) = (q.x as f64, (q.y + q.h / 2) as f64, q.w as f64 / 10.0);
        let errors = drive(&mut face, &format!("press:{x}:{y},move:{}:{y},release", x + dx));
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| c.crop), Some(timeline_core::Crop { l: 100, t: 0, r: 0, b: 0 }));
        assert_eq!(face.state.undo_depth(), 1);
        assert!(face.crop_dragging().is_none());
    }
}
// ---- STRIALINKMORE (LEDGER SR967): the `alone` button through `--do` (named tail block) ----
#[cfg(test)]
mod strialinkmore_tests {
    use super::*;
    /// `--do alone` with nothing selected names its refusal; on a linked pair it keeps the primary alone in the set with
    /// no undo step; the button sits before `help`.
    #[test]
    fn strialinkmore_alone_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "alone");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("no such clip"), "{errors:?}");
        f.state.select(0, 0).unwrap();
        f.state.select_add(1, 0).unwrap();
        assert!(drive(&mut f, "link").is_empty());
        f.state.select(0, 0).unwrap();
        assert_eq!(f.state.set, vec![(0, 0), (1, 0)]);
        let errors = drive(&mut f, "alone");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((f.state.selection, f.state.set.clone()), (Some((0, 0)), vec![(0, 0)]));
        assert_eq!(f.state.undo_depth(), 1, "link only: alone is no edit");
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let ids: Vec<&str> = row.iter().map(|b| match b { TetraNode::Button { id, .. } => id.as_str(), _ => "" }).collect();
        assert!(["alone", "select-linked"].iter().all(|w| ids.contains(w)) && ids.last() == Some(&"help"), "{ids:?}"); // STRIAPLAYHEADINFO (SR9438): the words present and help last, whatever words fold before help
        assert!(ids.contains(&"alone") && ids.last() == Some(&"help"), "alone, help last"); // STRIATRACKINFOHOVER (SR9467): relaxed (SR9423's `Track ?` sits before `?`)
        assert!(["alone", "select-linked", "selection", "selection-list"].iter().map(|w| ids.iter().position(|i| i == w).expect(w)).collect::<Vec<_>>().windows(2).all(|p| p[0] < p[1]) && ids.last() == Some(&"help"), "{ids:?}");
        let at = |w: &str| ids.iter().position(|i| *i == w); assert!(at("alone").is_some() && at("alone") < at("select-linked") && ids.last() == Some(&"help"), "{ids:?}"); // STRIATRANSITIONPICK (SR9497): a position check, not the tail
    }
}

// ---- STRIALINKSELECT (LEDGER SR9355): the `select-linked` button through `--do` (named tail block) ----
#[cfg(test)]
mod strialinkselect_tests {
    use super::*;

    /// `--do select-linked` with nothing selected names its refusal; after `alone` on a linked pair it brings the mate
    /// back with no undo step; the `Sel Linked` button sits before `help`.
    #[test]
    fn strialinkselect_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "select-linked");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("no such clip"), "{errors:?}");
        f.state.select(0, 0).unwrap();
        f.state.select_add(1, 0).unwrap();
        assert!(drive(&mut f, "link").is_empty());
        f.state.select(0, 0).unwrap();
        assert!(drive(&mut f, "alone").is_empty());
        assert_eq!(f.state.set, vec![(0, 0)]);
        let errors = drive(&mut f, "select-linked");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((f.state.selection, f.state.set.clone()), (Some((0, 0)), vec![(0, 0), (1, 0)]));
        assert_eq!(f.state.undo_depth(), 1, "link only: select-linked is no edit");
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pairs: Vec<(&str, &str)> = row.iter().map(|b| match b { TetraNode::Button { id, label, .. } => (id.as_str(), label.as_str()), _ => ("", "") }).collect();
        assert!(pairs.contains(&("select-linked", "Sel Linked")) && pairs.last() == Some(&("help", "?")), "{pairs:?}");
    }
}

// ---- STRIACLIPINFO (LEDGER SR9422): the `clip-info` button through `--do` (named tail block) ----
#[cfg(test)]
mod striaclipinfo_tests {
    use super::*;

    /// `--do clip-info` with nothing selected names its refusal; with a clip selected it is taken with no error and no
    /// undo step; the `Clip ?` button sits before `help`.
    #[test]
    fn striaclipinfo_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "clip-info");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("no clip selected"), "{errors:?}");
        f.state.select(0, 1).unwrap();
        let errors = drive(&mut f, "clip-info");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("clip-info: B on V1 at 00:00:00:10, 00:00:00:10, source 00:00:00:00 .. 00:00:00:10"));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false), "a view word");
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pairs: Vec<(&str, &str)> = row.iter().map(|b| match b { TetraNode::Button { id, label, .. } => (id.as_str(), label.as_str()), _ => ("", "") }).collect();
        assert!(pairs.iter().position(|p| *p == ("clip-info", "Clip ?")).is_some_and(|i| Some(i) < pairs.iter().position(|p| *p == ("help", "?"))) && pairs.last() == Some(&("help", "?")));
    }
}
// ---- STRIAGAPSMORE (LEDGER SR969): the witness's Close All button and `close-gaps:sync` token (named tail block) ----
#[cfg(test)]
mod striagapsmore_tests {
    use super::*;

    /// The Close All button sits right before Gap (Gap, Close Gaps, help stay last); its word `close-all` is the argument
    /// word `close-gaps all`; `close-gaps:sync` closes the spans empty on every track, the timeline_core op by hand.
    #[test]
    fn striagapsmore_witness_button_and_token() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| if let TetraNode::Button { id, .. } = b { Some(id.clone()) } else { None }).collect();
        let i = ids.iter().position(|x| x == "close-all").expect("close-all button");
        assert_eq!(ids[i + 1], "gap");
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "close-all").is_empty());
        assert_eq!(face.state.timeline, tl0.close_gaps_all().unwrap());
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "close-gaps:sync").is_empty());
        assert_eq!(face.state.timeline, tl0.close_gaps_sync().unwrap());
        assert_eq!(tl0.sync_gaps(), vec![(20, 25)]);
        println!("striagapsmore witness: close-gaps:sync -> {:?}", face.state.timeline.tracks[0].clips);
    }
}
// ---- STRIAXFORMMORE (LEDGER SR975): the witness's nudge tokens (named tail block) ----
#[cfg(test)]
mod striaxformmore_tests {
    use super::*;

    /// STRIAXFORMMORE (SR975): `pip:down` / `pip:right` / `pip:left` / `pip:up` are timeline_core's nudge words on the
    /// selected clip, one undo step each, no error; a nudge past the edge is refused by name and commits nothing.
    #[test]
    fn striaxformmore_witness_nudge_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,pip:tl,pip:down,pip:right");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.undo_depth(), 3);
        assert_eq!(face.state.selected().map(|c| c.xform), Some(timeline_core::Xform { x: 50, y: 50, s: 250 }));
        assert!(drive(&mut face, "pip:up,pip:up").is_empty());
        assert_eq!(drive(&mut face, "pip:up"), vec![format!("pip up: {}", timeline_core::EditError::Xform)]);
        assert_eq!(face.state.undo_depth(), 5);
    }
}
// ---- STRIAHELPMORE (LEDGER SR977): the witness's help query field on the bar (named tail block) ----
#[cfg(test)]
mod striahelpmore_tests {
    use super::*;

    /// STRIAHELPMORE M3: the transport row's field `HELP_FIELD` sits just before the `?` button and fires ConsoleInput;
    /// `--do find:slip` (its Enter) prints the `help:slip` line; `find:zzz` is refused by name; a blank `find:` toggles.
    #[test]
    fn striahelpmore_witness_help_field() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::TextField { id, action, secret, .. }) = row.get(row.len() - 2) else { panic!("no field before ?") };
        assert_eq!((id.as_str(), *secret), (nle_face::HELP_FIELD, false));
        assert!(matches!(action, quartzite::tetra::TextAction::ConsoleInput));
        let (tl, src) = nle_face::synth_fixture();
        let mut word = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut word, "find:slip").as_deref(), Some([SMessage::ConsoleInput(q)]) if q == "slip"));
        assert!(drive(&mut word, "help:slip").is_empty());
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "find:slip");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((help_json(&f), help_search_json(&f)), (help_json(&word), help_search_json(&word)));
        assert_eq!(f.help_query(), Some("slip"));
        let errors = drive(&mut f, "find:zzz");
        assert_eq!(errors, vec!["help: no key matches \"zzz\"".to_string()]);
        assert_eq!((f.help_shown(), f.help_query()), (true, Some("slip")));
        let errors = drive(&mut f, "find:");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((f.help_shown(), f.help_query()), (false, None));
        println!("striahelpmore witness: find:slip -> {}", help_search_json(&word));
    }
}
// ---- STRIABINMORE (LEDGER SR976): the bin's size and wheel tokens, the witness's first shown row (named tail block) ----

/// `binsize:<w>:<h>` resizes the bin Surface and `binwheel:<n>` turns its wheel `n` notches (n > 0 = later rows), each a
/// plain `BrowserResize` / `BrowserScroll` stamped with the bin's Surface number into `Face::on` (the face's own bin
/// input), as `bin_token` does. `None` with no bin (a bad token). `bin:<row>` after a scroll clicks that CANVAS row.
fn binmore_token(face: &mut Face, tok: &str) -> Option<Vec<SMessage>> {
    let parts: Vec<&str> = tok.split(':').collect();
    let msg = match parts.as_slice() {
        ["binsize", w, h] => SMessage::BrowserResize(w.parse().ok()?, h.parse().ok()?, face.bin()?.n),
        ["binwheel", n] => SMessage::BrowserScroll(0.0, nle_face::WHEEL_STEP * n.parse::<f64>().ok()?, face.bin()?.n),
        _ => return None,
    };
    face.on(&msg);
    Some(Vec::new())
}

/// The witness's `"bintop"` with `--bin` only: the bin's first shown row.
fn bin_top_json(c: &Cli, face: &Face) -> String {
    match face.bin() {
        Some(b) if c.bin => format!(",\"bintop\":{}", b.top),
        _ => String::new(),
    }
}

#[cfg(test)]
mod striabinmore_tests {
    use super::*;
    use timeline_core::{Clip, Mode, SourceId};

    fn bin_cli() -> Cli {
        Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false }
    }

    /// `binsize:320:18,binwheel:1` shows row 1 (B) on a one-row bin, so `bin:0` lays B at 15 on V1; `"bintop":1`; a
    /// notch back is row 0; without a bin the tokens are bad.
    #[test]
    fn striabinmore_binsize_binwheel_and_bintop() {
        let c = bin_cli();
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        assert_eq!(bin_top_json(&c, &face), r#","bintop":0"#);
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "binsize:320:18,binwheel:1,ruler:15,bin:0", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.bin().map(|b| (b.canvas, b.top)), Some(((320, 18), 1)));
        assert_eq!(bin_top_json(&c, &face), r#","bintop":1"#);
        assert_eq!(face.state.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 50, 15), Mode::Insert).unwrap());
        assert!(drive_on(&mut face, "binwheel:-1", Some((1, 0)), &mut presses).is_empty());
        assert_eq!(face.bin().map(|b| b.top), Some(0));
        assert_eq!(bin_top_json(&Cli { bin: false, ..bin_cli() }, &face), "");
        let (tl, src) = nle_face::synth_fixture();
        let mut plain = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut plain, "binwheel:1,binsize:9:9"), vec!["bad token binwheel:1".to_string(), "bad token binsize:9:9".to_string()]);
        println!("striabinmore witness: --split --bin --do binsize:320:18,binwheel:1,ruler:15,bin:0 -> B at 15 on V1, bintop 1");
    }
}
// ---- STRIATRACKGAINKEYSNEXT (LEDGER SR983): the `mute:<ch>` / `solo:<ch>` tokens (named tail block) ----
#[cfg(test)]
mod striatrackgainkeysnext_tests {
    use super::*;

    /// M3: `mute:A1` with nothing selected mutes A1 (no line, one undo step); `solo:V1` solos V1; `mute:A9` is refused by
    /// name on the message road with the state kept.
    #[test]
    fn striatrackgainkeysnext_witness_mute_channel() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "mute:A1,solo:V1").is_empty());
        assert_eq!((face.state.timeline.tracks[1].muted, face.state.timeline.tracks[0].solo, face.state.undo_depth(), face.state.selection), (true, true, 2, None));
        assert_eq!(drive(&mut face, "mute:A9"), vec![format!("mute A9: {}", timeline_core::EditError::NoTrack)]);
        assert_eq!(face.state.undo_depth(), 2);
        println!("striatrackgainkeysnext witness: mute:A1 + solo:V1 with no selection; mute:A9 -> {}", timeline_core::EditError::NoTrack);
    }
}
// ---- STRIASNAPNEXT (LEDGER SR990): the witness's face note reading (named tail block) ----
/// The witness's `"note"` field, only while a face note stands (`Face.note`, read by `message_text` after
/// `last_error`); `"` becomes `'` as in `errors`. The default line is unchanged.
fn note_json(face: &Face) -> String {
    face.notes.note.as_ref().map_or_else(String::new, |n| format!(",\"note\":\"{}\"", json_str(n))) // STRIAWITNESSESCAPE (SR9283): JSON-escaped through the one escape fn (file tail)
}

#[cfg(test)]
mod striasnapnext_tests {
    use super::*;

    /// STRIASNAPNEXT M3: no note, no field; the `snap` word leaves no error and the line carries `"note":"snap: off"`;
    /// `key:n` replaces it with `snap: on`; a taken `zoom+` word clears it and the field is gone.
    #[test]
    fn striasnapnext_note_field_only_while_a_note_stands() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(note_json(&f), "");
        assert_eq!(drive(&mut f, "snap"), Vec::<String>::new());
        assert_eq!(note_json(&f), ",\"note\":\"snap: off\"");
        assert_eq!(drive(&mut f, "key:n"), Vec::<String>::new());
        assert_eq!(note_json(&f), ",\"note\":\"snap: on\"");
        assert_eq!(drive(&mut f, "zoom+"), Vec::<String>::new());
        assert_eq!(note_json(&f), "");
        println!("striasnapnext witness: snap -> \"note\":\"snap: off\", key:n -> snap: on, zoom+ -> absent");
    }
}
// ---- STRIAXFADEMORE (LEDGER SR980): the witness's note (named tail block) ----

#[cfg(test)]
mod striaxfademore_tests {
    use super::*;

    /// `at:12:1,xfade` selects the audio clip at 10 and puts its crossfade: the reading is the `"note"` field, not an
    /// error; a bare face has no field.
    #[test]
    fn striaxfademore_note_field() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(note_json(&face), "");
        let errors = drive(&mut face, "at:12:1,xfade");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(note_json(&face), r#","note":"xfade: 10 equal""#);
        println!("striaxfademore witness: {}", note_json(&face));
    }
}
// ---- STRIATRANSITIONNEXT (LEDGER SR991): the `dur:SS:FF` / `dur:MM:SS:FF` short tokens (named tail block) ----

#[cfg(test)]
mod striatransitionnext_tests {
    use super::*;

    /// M3: `transition:0:0,dur:00:07` gives the selected dissolve 7 ticks at 25 fps (one undo step) and the face note
    /// names it; `dur:00:00:08` gives 8; a one-digit field (`dur:0:9`) is refused by name, the state left.
    #[test]
    fn striatransitionnext_witness_dur_short_token() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl0), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "transition:0:0,dur:00:07");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(transition_json(&face).contains(r#""at":10,"dur":7,"#), "{}", transition_json(&face));
        assert_eq!(face.state.undo_depth(), 1);
        assert_eq!(face.notes.note.as_deref(), Some("transition: 00:00:00:07 (7 ticks)"));
        assert!(drive(&mut face, "dur:00:00:08").is_empty());
        assert!(transition_json(&face).contains(r#""at":10,"dur":8,"#), "{}", transition_json(&face));
        let before = face.state.clone();
        assert_eq!(drive(&mut face, "dur:0:9"), vec![format!("dur 0:9: {}", timeline_core::EditError::Transition)]);
        assert_eq!(face.state, before);
    }
}
// ---- STRIAINSERTMARKSKEYSNEXT (LEDGER SR985): the insert-all / insert-marked-all / target buttons through `--do` (named tail block) ----

#[cfg(test)]
mod striainsertmarkskeysnext_tests {
    use super::*;
    use timeline_core::{Clip, SourceId};

    /// The three buttons sit just before `help`; `--do at:12:0,ruler:15,insert-all` lays B 0..10 at 15 on V1 and ripples A1
    /// (its B split at 15, the tail at 25); `target:A1` then `insert` is refused by kind on the witness's error list.
    #[test]
    fn striainsertmarkskeysnext_buttons_and_drive() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        { let w: Vec<String> = ["insert-all", "insert-marked-all", "target"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "at:12:0,ruler:15,insert-all");
        assert!(errors.is_empty(), "{errors:?}");
        let c = f.state.selected().expect("the laid clip selected");
        assert_eq!(format!("{}:{}:{}", c.at, c.src_in, c.src_out), "15:0:10");
        assert_eq!(f.state.timeline.tracks[1].clips[2], Clip::new(SourceId(1), 5, 10, 25), "A1 rippled");
        let errors = drive(&mut f, "target:A1,insert");
        assert_eq!(f.state.target, Some(1));
        assert!(errors.iter().any(|e| e.contains("video and audio tracks do not mix")), "{errors:?}");
        println!("striainsertmarkskeysnext witness: at:12:0,ruler:15,insert-all -> clip 15:0:10, A1 rippled; target:A1,insert -> {errors:?}");
    }
}
// ---- STRIAEXPORTPRESETSNEXT (LEDGER SR989): the picked preset stays named on the message line (named tail block) ----

#[cfg(test)]
mod striaexportpresetsnext_tests {
    use super::*;

    /// Three presses of the `Preset` button (the `--do` road) pick proxy; once the next input clears the note, the message
    /// line still names the pick (its last fallback); the listing names proxy's scale.
    #[test]
    fn striaexportpresetsnext_pick_stays_on_the_message_line() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        for _ in 0..3 {
            let errors = drive(&mut f, "preset");
            assert!(errors.is_empty(), "{errors:?}");
        }
        assert_eq!(f.export_preset().map(|p| p.name), Some("proxy"));
        f.on(&SMessage::BrowserMouseMove(1.0, 1.0, 0));
        assert_eq!(f.message_text().as_deref(), Some("export preset proxy"));
        assert!(presets_text().contains("proxy: h264 + aac:64 crf=32 scale=1/2"));
        println!("striaexportpresetsnext witness: {:?}", f.message_text());
    }
}
// ---- STRIAPANNEXT (LEDGER SR994): the witness's face note (named tail block) ----

#[cfg(test)]
mod striapannext_tests {
    use super::*;

    /// `at:12:1,pan+` reads the pan as the note (no error line) and the witness's field carries it; a key clears it.
    #[test]
    fn striapannext_note_field_while_a_note_stands() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(note_json(&face), "");
        let lines = drive(&mut face, "at:12:1,pan+");
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!(note_json(&face), r#","note":"pan: R 13""#);
        face.on(&SMessage::BrowserKey("Home".into()));
        assert_eq!(note_json(&face), "");
        println!("striapannext witness: pan+ -> note pan: R 13");
    }
}
// ---- STRIAMARKERJUMPKEYSNEXT (LEDGER SR984): the Marker Colour / Marker Range buttons, the markers' style keys (named tail block) ----
/// A marker's style keys inside its `"markers"` item: `,"colour":"<name>"` when not orange, `,"len":<ticks>` when a range;
/// empty for a default marker (so the pinned witness lines are unchanged).
fn marker_style_json(m: &timeline_core::Marker) -> String {
    let mut s = String::new();
    if m.colour != 0 {
        s += &format!(",\"colour\":\"{}\"", timeline_core::MARKER_COLOURS.get(usize::from(m.colour)).copied().unwrap_or("?"));
    }
    if m.len != 0 {
        s += &format!(",\"len\":{}", m.len);
    }
    s
}

#[cfg(test)]
mod striamarkerjumpkeysnext_tests {
    use super::*;

    /// STRIAMARKERJUMPKEYSNEXT M3: the two buttons sit right before `?`; a marker coloured and ranged through the face shows
    /// `"colour"` and `"len"` in the witness, a default one neither.
    #[test]
    fn striamarkerjumpkeysnext_buttons_and_marker_style_json() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let n = row.len();
        assert!(row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "marker colour")).is_some_and(|i| i + 1 < n - 1), "marker colour before help"); // STRIAMARKEREVERY (SR9459): position-based, later buttons sit between it and help
        assert!(row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "marker range")).is_some_and(|i| i < n - 1 && matches!(&row[i - 1], TetraNode::Button { id, .. } if id == "marker colour")), "marker range right after marker colour, before help");
        let at = row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "marker colour")).expect("a marker colour button"); assert!(at + 2 < n, "marker colour and marker range before help"); // STRIAMARKERCLEARMARKS (SR9457): position-relative, survives later buttons
        assert!(matches!(&row[at + 1], TetraNode::Button { id, .. } if id == "marker range")); // STRIAMARKERCLEARMARKS (SR9457): marker range right after marker colour
        let pos = |w: &str| row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == w)).expect("a button"); assert!(pos("marker colour") + 1 == pos("marker range") && pos("marker range") < n - 1); // STRIAKEYFOR (SR9450): position-relative (buttons were added after them)
        assert!(pos("marker range") < pos("help"));
        assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.state.seek(12);
        assert!(face.verb("mark"));
        assert_eq!(markers_json(&face), r#","markers":[{"t":12,"name":"M1"}]"#);
        assert!(face.verb("marker colour"));
        face.state.seek(20);
        assert!(face.verb("marker range"));
        assert_eq!(markers_json(&face), r#","markers":[{"t":12,"name":"M1","colour":"red","len":8}]"#);
        println!("striamarkerjumpkeysnext witness: {}", markers_json(&face));
    }
}

// ---- STRIATRACKGAINTHREE (LEDGER SR9024): the `track-gain:<ch>[:<dB>]` / `track-gain-:<ch>` / `track-gain+:<ch>` tokens (named tail block) ----
#[cfg(test)]
mod striatrackgainthree_tests {
    use super::*;

    /// M3: with nothing selected `track-gain:A1:-6` sets A1 and its line names A1; `track-gain+:A1` steps it; `track-gain:A1`
    /// is unity; `track-gain:A9:-6` is refused by name with the state kept.
    #[test]
    fn striatrackgainthree_witness_track_gain_channel() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!((drive(&mut face, "track-gain:A1:-6"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 -6.0 dB on A1 clip 1"))); // STRIANOSEL (SR1338, R136)
        assert_eq!((drive(&mut face, "track-gain+:A1"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 -5.0 dB on A1 clip 1"))); // STRIANOSEL (SR1338, R136)
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth(), face.state.selection), (-500, 2, None));
        assert_eq!((drive(&mut face, "track-gain:A1"), face.notes.note.as_deref()), (Vec::<String>::new(), Some("track-gain: A1 0.0 dB on A1 clip 1"))); // STRIANOSEL (SR1338, R136)
        assert_eq!(drive(&mut face, "track-gain:A9:-6"), vec![format!("track-gain A9 -6: {}", timeline_core::EditError::NoTrack)]);
        assert_eq!(face.state.undo_depth(), 3);
        println!("striatrackgainthree witness: track-gain:A1:-6 -> A1 -6.0 dB, +1 step, unity; A9 -> {}", timeline_core::EditError::NoTrack);
    }
}

// ---- STRIABINTHREE (LEDGER SR9025): the bin's pointer tokens (named tail block) ----

/// `binpress:<x>:<y>`, `binmove:<x>:<y>`, `binrelease:<x>:<y>`: a press, move or release on the bin Surface, each a plain
/// `BrowserButton` / `BrowserMouseMove` stamped with the bin's Surface number into `Face::on` (the face's own bin input:
/// SR976's thumb drag, a row's range drag). `None` with no bin (a bad token).
fn binthree_token(face: &mut Face, tok: &str) -> Option<Vec<SMessage>> {
    let parts: Vec<&str> = tok.split(':').collect();
    let (word, x, y) = match parts.as_slice() {
        [w @ ("binpress" | "binmove" | "binrelease"), x, y] => (*w, x.parse::<f64>().ok()?, y.parse::<f64>().ok()?),
        _ => return None,
    };
    let n = face.bin()?.n;
    let msg = match word {
        "binmove" => SMessage::BrowserMouseMove(x, y, n),
        w => SMessage::BrowserButton { down: w == "binpress", x, y, mods: 0, surface: n },
    };
    face.on(&msg);
    Some(Vec::new())
}

#[cfg(test)]
mod striabinthree_tests {
    use super::*;
    use timeline_core::{Clip, Mode, SourceId};

    fn bin_cli() -> Cli {
        Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false }
    }

    /// `ruler:15,binpress:20:27,binmove:168:27,binrelease:168:27` drags along row B from the strip's start to its middle:
    /// B 0..25 laid at 15 on V1, one undo step; without a bin the tokens are bad.
    #[test]
    fn striabinthree_bin_drag_tokens_lay_a_range() {
        let c = bin_cli();
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "ruler:15,binpress:20:27,binmove:168:27,binrelease:168:27", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 25, 15), Mode::Insert).unwrap());
        assert_eq!(face.state.undo_depth(), 1);
        let (tl, src) = nle_face::synth_fixture();
        let mut plain = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut plain, "binpress:20:27"), vec!["bad token binpress:20:27".to_string()]);
        println!("striabinthree witness: --split --bin --do ruler:15,binpress:20:27,binmove:168:27,binrelease:168:27 -> B 0..25 at 15 on V1");
    }
}

// ---- STRIAGAPSTHREE (LEDGER SR9028): the witness's Close Sync button and `close-gaps:keep` token (named tail block) ----
#[cfg(test)]
mod striagapsthree_tests {
    use super::*;

    /// The Close Sync button sits right before Close All; its word `close-sync` is the argument word `close-gaps sync`;
    /// `close-gaps:keep` on V1 (no fades) is the plain close, the timeline_core ops by hand; neither leaves an error.
    #[test]
    fn striagapsthree_close_sync_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| if let TetraNode::Button { id, .. } = b { Some(id.clone()) } else { None }).collect();
        let i = ids.iter().position(|x| x == "close-sync").expect("close-sync button");
        assert_eq!(ids[i + 1], "close-all");
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "close-sync").is_empty());
        assert_eq!(face.state.timeline, tl0.close_gaps_sync().unwrap());
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0,close-gaps:keep").is_empty());
        assert_eq!(face.state.timeline, tl0.close_gaps(0).unwrap());
        println!("striagapsthree witness: close-gaps:keep -> {:?}", face.state.timeline.tracks[0].clips);
    }
}

// ---- STRIAXFORMTHREE (LEDGER SR9033): the nudge buttons on the transport row (named tail block) ----
#[cfg(test)]
mod striaxformthree_tests {
    use super::*;

    /// STRIAXFORMTHREE (SR9033): the four nudge buttons stand just before the help button, each firing its VERBS word,
    /// which moves the selected placed clip one step (one undo step each).
    #[test]
    fn striaxformthree_witness_nudge_buttons() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().map(|b| match b { TetraNode::Button { id, .. } => id.clone(), _ => String::new() }).collect();
        { let w: Vec<String> = ["pip left", "pip right", "pip up", "pip down"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0,pip").is_empty());
        for b in ["pip left", "pip right", "pip up", "pip down"].iter().map(|w| row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == w)).expect("a pip button")) { // SR9837 (b): found by id, later arcs' buttons sit before help on the fold
            let TetraNode::Button { action, .. } = b else { panic!("not a button") };
            assert!(face.on(action));
        }
        assert_eq!(face.notes.error, None);
        assert_eq!(face.state.undo_depth(), 5);
        assert_eq!(face.state.selected().map(|c| c.xform), Some(timeline_core::Xform::PIP));
    }
}

// ---- STRIAXFORMKEYS (LEDGER SR9049): the witness's placement key tokens (named tail block) ----
#[cfg(test)]
mod striaxformkeys_tests {
    use super::*;

    /// STRIAXFORMKEYS (SR9049): `pip:key` / `pip:unkey` are timeline_core's key words on the selected clip at the
    /// playhead, one undo step each, no error; `pip:unkey` with no point there is refused by name and commits nothing.
    #[test]
    fn striaxformkeys_witness_key_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0").is_empty());
        face.state.playhead = 12;
        let errors = drive(&mut face, "pip:tl,pip:key");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.undo_depth(), face.state.selected().map(|c| c.xkeys.len())), (2, Some(1)));
        assert!(drive(&mut face, "pip:unkey").is_empty());
        assert_eq!(face.state.selected().map(|c| c.xkeys.len()), Some(0));
        assert_eq!(drive(&mut face, "pip:unkey"), vec![format!("pip unkey: {}", timeline_core::EditError::XKey)]);
        assert_eq!(face.state.undo_depth(), 3);
    }
}

// ---- STRIASOURCEVIEWER (LEDGER SR9045): the source monitor's tokens and the witness's loaded source (named tail block) ----

/// `source:<reel>` is the face's word `source <reel>` (load that reel); `binload:<row>` is a Shift release on that bin
/// row, stamped with the bin's Surface number into `Face::on` (the bin's load), as `bin_token` does. `None` for any other
/// token, and `binload` with no bin (a bad token). The six bare words are VERBS (`token`).
fn source_token(face: &mut Face, tok: &str) -> Option<Vec<SMessage>> {
    let parts: Vec<&str> = tok.split(':').collect();
    match parts.as_slice() {
        ["source", reel] => Some(vec![SMessage::Input { target: SURFACE.into(), text: format!("source {reel}") }]),
        ["binload", row] => {
            let row = row.parse::<usize>().ok()?;
            let b = face.bin()?;
            let (x, y) = timeline_core::view::bin_point(row);
            face.on(&SMessage::BrowserButton { down: false, x, y, mods: bandy::MOD_SHIFT, surface: b.n });
            Some(Vec::new())
        }
        _ => None,
    }
}

/// The witness's `"source"` while a source is loaded: its reel, source playhead and marks (`null` when unset); nothing
/// otherwise (the default line is unchanged).
fn source_json(face: &Face) -> String {
    let Some(m) = face.state.source.as_ref() else { return String::new() };
    let tl = &face.state.timeline;
    let reel = tl.source(m.src).map_or_else(|| m.src.0.to_string(), |s| json_str(&s.reel)); // STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
    let mark = |t: Option<i64>| t.map_or_else(|| "null".to_string(), |t| t.to_string());
    format!(",\"source\":{{\"reel\":\"{reel}\",\"at\":{},\"in\":{},\"out\":{}{}}}", m.at, mark(m.marks.0), mark(m.marks.1), matched_json(m)) // STRIAMATCHREVERSE (SR9224): the matched tick only when set (file tail)
}

#[cfg(test)]
mod striasourceviewer_tests {
    use super::*;
    use timeline_core::{Clip, Mode, SourceId};

    fn bin_cli() -> Cli {
        Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false }
    }

    /// `binload:1` loads B, the words step and mark it, `ruler:15,insert` lays B 1..3 at 15 on V1 and A1 (one undo step);
    /// `"source"` reads the monitor until `unload`; `source:A` is the face's word; `binload` without a bin is bad.
    #[test]
    fn striasourceviewer_binload_marks_insert_and_json() {
        let c = bin_cli();
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        assert_eq!(source_json(&face), "");
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "binload:1,src-next,src-in,src-next,src-next,src-out,ruler:15,insert", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        let b = Clip::new(SourceId(1), 1, 3, 15);
        assert_eq!(face.state.timeline, tl0.set_source_marks(SourceId(1), (Some(1), Some(3))).unwrap().place(0, b, Mode::Insert).unwrap().place(1, b, Mode::Insert).unwrap().link_laid(&[0, 1], b)); // STRIASOURCEMARKSDOC (SR9180): B keeps its marks on the document
        assert_eq!(face.state.undo_depth(), 1);
        assert_eq!(source_json(&face), r#","source":{"reel":"B","at":3,"in":1,"out":3}"#);
        assert!(drive_on(&mut face, "unload", Some((1, 0)), &mut presses).is_empty());
        assert_eq!(source_json(&face), "");
        assert!(matches!(source_token(&mut face, "source:A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "source A"));
        let (tl, src) = nle_face::synth_fixture();
        let mut plain = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut plain, "binload:1"), vec!["bad token binload:1".to_string()]);
        assert!(drive(&mut plain, "source:B,src-next").is_empty());
        assert_eq!(source_json(&plain), r#","source":{"reel":"B","at":1,"in":null,"out":null}"#);
        println!("striasourceviewer witness: --split --bin --do binload:1,src-next,src-in,src-next,src-next,src-out,ruler:15,insert -> B 1..3 at 15 on V1 + A1, undo 1");
    }
}

// ---- STRIAPANAUTOMATION (LEDGER SR9050): the pan point words on the witness (named tail block) ----
#[cfg(test)]
mod striapanautomation_tests {
    use super::*;

    /// `at:12:1,pan-key:-0.5` sets a pan point on the selected audio clip at the playhead (-64, no error line); `pan-unkey`
    /// clears it; each is one undo step.
    #[test]
    fn striapanautomation_do_tokens_set_and_clear_a_point() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let lines = drive(&mut face, "at:12:1,pan-key:-0.5");
        assert!(lines.is_empty(), "{lines:?}");
        let c = face.state.selected().expect("a clip is selected");
        assert_eq!((c.pan_keys.n, c.pan_at(12)), (1, -64));
        let depth = face.state.undo_depth();
        let lines = drive(&mut face, "pan-unkey");
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!(face.state.selected().map(|c| c.pan_keys.n), Some(0));
        assert_eq!(face.state.undo_depth(), depth + 1);
        println!("striapanautomation witness: pan-key -0.5 then pan-unkey");
    }
}
// ---- STRIAGAINENVELOPE (LEDGER SR9047): the `env:<dB>` token and the Env buttons (named tail block) ----
#[cfg(test)]
mod striagainenvelope_tests {
    use super::*;

    /// M3: the four Env buttons are on the row (help still last); `at:12:1,env:-6` puts a -6 dB point on the selected A1
    /// clip at the playhead's source tick (one undo step, no error line); `env+` steps it; `env-del` removes it; `env:x` is
    /// refused by name.
    #[test]
    fn striagainenvelope_witness_env() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        for w in ["env", "env-", "env+", "env-del"] {
            assert!(row.iter().any(|b| matches!(b, TetraNode::Button { id, .. } if id == w)), "{w}");
        }
        assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:1,env:-6").is_empty());
        let c = face.state.selected().unwrap();
        let s = c.src_tick(face.state.playhead);
        assert_eq!((c.gain_env.points(), face.state.undo_depth()), (&[(s, -600)][..], 1));
        assert!(face.notes.note.as_deref().is_some_and(|n| n.starts_with("env: -6.0 dB at ")));
        assert!(drive(&mut face, "env+").is_empty());
        assert_eq!(face.state.selected().unwrap().gain_env.points(), &[(s, -500)]);
        assert!(drive(&mut face, "env-del").is_empty());
        assert!(face.state.selected().unwrap().gain_env.is_empty());
        assert_eq!(drive(&mut face, "env:x"), vec![format!("env x: {}", timeline_core::EditError::Gain)]);
        assert_eq!(face.state.undo_depth(), 3);
        println!("striagainenvelope witness: at:12:1,env:-6 -> ({s}, -600); env+ -> -500; env-del -> empty; env:x -> {}", timeline_core::EditError::Gain);
    }
}
// ---- STRIAXFORMKEYSNAV (LEDGER SR9069): the witness's key / unkey buttons and point nav tokens (named tail block) ----
#[cfg(test)]
mod striaxformkeysnav_tests {
    use super::*;

    /// STRIAXFORMKEYSNAV (SR9069): the Key / Unkey buttons stand just before help and fire `pip key` / `pip unkey`;
    /// `pip:prev` / `pip:next` move the playhead between the selected clip's points with no undo step; no point that
    /// way is refused by name.
    #[test]
    fn striaxformkeysnav_witness_nav_tokens() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let texts: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { action: SMessage::Input { text, .. }, .. } => Some(text.clone()), _ => None }).collect();
        { let w = ["pip key", "pip unkey"]; let p: Vec<usize> = w.iter().map(|x| texts.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); assert_eq!(texts[texts.len() - 1], "help"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0").is_empty());
        face.state.playhead = 11;
        assert!(drive(&mut face, "pip:tl,pip:key").is_empty());
        face.state.playhead = 18;
        assert!(drive(&mut face, "pip:br").is_empty());
        let depth = face.state.undo_depth();
        assert!(drive(&mut face, "pip:prev").is_empty());
        assert_eq!((face.state.playhead, face.state.undo_depth()), (11, depth));
        assert!(drive(&mut face, "pip:next").is_empty());
        assert_eq!(face.state.playhead, 18);
        assert_eq!(drive(&mut face, "pip:next"), vec![format!("pip next: {}", timeline_core::EditError::NoPoint)]); // SR10152: was XKey
        assert_eq!(face.state.playhead, 18);
    }
}
// ---- STRIAXFORMKEYSEASE (LEDGER SR9070): the witness's placement ease tokens (named tail block) ----
#[cfg(test)]
mod striaxformkeysease_tests {
    use super::*;

    /// STRIAXFORMKEYSEASE (SR9070): `pip:ease` steps the keyed clip's curve and `pip:ease:inout` sets it, one undo step
    /// each; with the points gone `pip:ease` is refused by name and commits nothing.
    #[test]
    fn striaxformkeysease_witness_ease_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0").is_empty());
        face.state.playhead = 12;
        let errors = drive(&mut face, "pip:tl,pip:key,pip:ease");
        assert!(errors.is_empty(), "{errors:?}");
        let ease = |face: &Face| face.state.selected().map(|c| c.xkeys.ease());
        assert_eq!((face.state.undo_depth(), ease(&face)), (3, Some(timeline_core::Ease::In)));
        assert!(drive(&mut face, "pip:ease:inout").is_empty());
        assert_eq!((face.state.undo_depth(), ease(&face)), (4, Some(timeline_core::Ease::InOut)));
        assert!(drive(&mut face, "pip:unkey").is_empty());
        assert_eq!(ease(&face), Some(timeline_core::Ease::Linear));
        assert_eq!(drive(&mut face, "pip:ease"), vec![format!("pip ease: {}", timeline_core::EditError::XKey)]);
        assert_eq!(face.state.undo_depth(), 5);
    }
}

// ---- STRIADROPFRAMEFACE (LEDGER SR9078): `--do goto=<tc>` and the `goto` button (named tail block) ----

#[cfg(test)]
mod striadropframeface_tests {
    use super::*;

    /// `goto=<tc>` rides a timecode's colons verbatim: on a 30000/1001 base `goto=00:00:01;00` seeks to tick 30, a dropped
    /// number is the face's one error naming it, the bare `goto` (the button's word) names its usage; no undo step, not dirty.
    #[test]
    fn striadropframeface_do_goto_token() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::Button { id, action, .. }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "goto")) else { panic!("no button") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold
        assert_eq!(id.as_str(), "goto");
        assert!(matches!(action, SMessage::Input { target, text } if target == SURFACE && text == "goto"));
        let (mut tl, src) = nle_face::synth_fixture();
        tl.tb = timeline_core::Timebase { num: 1001, den: 30000 };
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut f, "goto=00:00:01;00").is_empty());
        assert_eq!(f.state.playhead, 30);
        let errors = drive(&mut f, "goto=00:01:00;00");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("goto: ") && errors[0].contains("dropped"), "{errors:?}");
        assert_eq!(f.state.playhead, 30, "a refused entry does not move the playhead");
        assert_eq!(drive(&mut f, "goto"), vec![String::from(nle_face::GOTO_USAGE)]);
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striadropframeface witness: goto=00:00:01;00 -> 30; ;00 at minute 1 refused; bare goto -> usage");
    }
}
// ---- STRIASPEEDREVERSE (LEDGER SR9067): the witness reads a reversed selected clip (named tail block) ----
/// STRIASPEEDREVERSE: `,"reverse":true` while the selected clip plays backwards; empty otherwise, so every forward line is
/// unchanged.
fn reverse_json(face: &Face) -> String {
    if face.state.selected().is_some_and(|c| c.reverse) { ",\"reverse\":true".into() } else { String::new() }
}

#[cfg(test)]
mod striaspeedreverse_tests {
    use super::*;

    #[test]
    fn striaspeedreverse_witness_key_only_when_reversed() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(nle_face::EditorState::new(tl), src, (320, 160), nle_face::PixelOrder::Rgba, false);
        assert_eq!(reverse_json(&face), "", "no selection");
        face.state.select(0, 0).unwrap();
        assert_eq!(reverse_json(&face), "", "a forward clip");
        assert_eq!(face.state.verb("reverse"), Some(Ok(())));
        assert_eq!(reverse_json(&face), ",\"reverse\":true");
        println!("striaspeedreverse witness: {}", reverse_json(&face));
    }
}

// ---- STRIAGAINENVCURVE (LEDGER SR9083): the Env Curve button (named tail block) ----
#[cfg(test)]
mod striagainenvcurve_tests {
    use super::*;

    /// M3: the Env Curve button is on the row (help still last); `at:12:1,env:-6,env-curve` makes the selected clip's
    /// envelope equal-power with no error line; `env-curve` again puts it back.
    #[test]
    fn striagainenvcurve_witness_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        assert!(row.iter().any(|b| matches!(b, TetraNode::Button { id, .. } if id == "env-curve")));
        assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:1,env:-6,env-curve").is_empty());
        assert_eq!(face.state.selected().unwrap().gain_env.curve(), timeline_core::Curve::EqualPower);
        assert_eq!(face.notes.note.as_deref(), Some("env curve: equal-power, 1 points"));
        assert!(drive(&mut face, "env-curve").is_empty());
        assert_eq!(face.state.selected().unwrap().gain_env.curve(), timeline_core::Curve::Linear);
        println!("striagainenvcurve witness: at:12:1,env:-6,env-curve -> equal-power; env-curve -> linear");
    }
}
// ---- STRIASOURCEDRAG (LEDGER SR9081): the witness drags the loaded source from the preview Surface onto a track (named tail block) ----
// No new token: under `--split`, `aux:press` / `aux:move` / `aux:release` already reach the face stamped with the preview
// Surface's number, which is the source drag's road (nle_face `source_drag_input`).

#[cfg(test)]
mod striasourcedrag_tests {
    use super::*;
    use timeline_core::{Clip, Mode, SourceId};

    /// `binload:1` loads B, the words mark 1..3, and an `aux:` press on the preview Surface dragged onto V1 at tick 15 and
    /// released lays B 1..3 there on V1 and A1 (Overwrite, one undo step).
    #[test]
    fn striasourcedrag_witness_aux_drag_overwrites() {
        let c = Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false };
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        let s = face.split().expect("split");
        let (x, yt) = face.layout().point(0, 15);
        let y = yt + s.preview_canvas.1 as f64;
        let script = format!("binload:1,src-next,src-in,src-next,src-next,src-out,aux:alt:press:20:10,aux:move:{x}:{y},aux:release");
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, &script, Some((s.tracks, s.preview)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        let b = Clip::new(SourceId(1), 1, 3, 15);
        assert_eq!(face.state.timeline, tl0.set_source_marks(SourceId(1), (Some(1), Some(3))).unwrap().place(0, b, Mode::Overwrite).unwrap().place(1, b, Mode::Overwrite).unwrap().link_laid(&[0, 1], b)); // SR9837 (b): STRIASOURCEMARKSDOC (SR9180): B keeps its marks on the document; STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert_eq!(face.state.undo_depth(), 1);
        println!("striasourcedrag witness: --split --bin --do binload:1,src-next,src-in,src-next,src-next,src-out,aux:alt:press:20:10,aux:move:{x}:{y},aux:release -> B 1..3 at 15 on V1 + A1, undo 1");
    }
}
// ---- STRIAOPACITYKEYSFACE (LEDGER SR9085): `--do opacity-key:<n>` and the two key buttons (named tail block) ----
#[cfg(test)]
mod striaopacitykeysface_tests {
    use super::*;

    /// `--do at:12:0,opacity-key:40` sets a point at 40 % on the clicked clip with no error and the note names it; the
    /// transport's last three buttons are `opacity-key`, `opacity-unkey`, `help`; `opacity-unkey` clears the point.
    #[test]
    fn striaopacitykeysface_do_key_and_buttons() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,opacity-key:40");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("opacity key: 40 % at 12"));
        assert_eq!(face.state.selected().map(|c| c.opacity_at(12)), Some(40));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        let p = ids.iter().position(|i| i == "opacity-key").expect("opacity-key"); assert_eq!((&ids[p..p + 2], ids[n - 1].as_str()), (&["opacity-key".to_string(), "opacity-unkey".to_string()][..], "help")); // fold: the position-free form (sibling pins went stale)
        let errors = drive(&mut face, "opacity-unkey");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("opacity key cleared at 12"));
        assert_eq!(face.state.selected().map(|c| c.opacity_keys.is_empty()), Some(true));
        println!("striaopacitykeysface: buttons {:?}", &ids[n - 4..n - 1]);
    }
}

// ---- STRIAPLAYLOOP (LEDGER SR9253): the witness's loop reading (named tail block) ----
/// The witness's `"loop"` field, only while the loop is on (`Face::looping`); the default line is unchanged.
fn loop_json(face: &Face) -> String {
    if face.looping() || face.marks_looping() { ",\"loop\":true".into() } else { String::new() } // fold: STRIALOOPMARKSPAINT (SR9349)'s loop-marks repeat reads the same field (its copy of this fn folded here)
}

#[cfg(test)]
mod striaplayloop_tests {
    use super::*;

    /// STRIAPLAYLOOP M3: `--do loop` turns the loop on (the line carries `"loop":true`, the note `loop: on`, no error, no
    /// undo step, not dirty); a second `loop` clears it; the transport's `loop` button sits right before `help`; with the
    /// loop on, `play,tick:60` over the synth fixture (end 35) is still playing.
    #[test]
    fn striaplayloop_witness_loop_field() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(loop_json(&face), "");
        let errors = drive(&mut face, "loop");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(loop_json(&face), ",\"loop\":true");
        assert_eq!(face.message_text().as_deref(), Some("loop: on"));
        assert_eq!((face.state.undo_depth(), face.dirty()), (0, false));
        let errors = drive(&mut face, "play,tick:60");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(face.playing, "a looping play keeps playing past the end");
        assert!(face.state.playhead < face.state.timeline.end());
        drive(&mut face, "play,loop");
        assert_eq!(loop_json(&face), "");
        assert_eq!(face.message_text().as_deref(), Some("loop: off"));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["loop", "help"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR10226: SR9837 (b)'s relative order, later arcs' buttons sit between them on the fold
        assert_eq!(ids.last().map(String::as_str), Some("help"));
        println!("striaplayloop witness: loop -> ,\"loop\":true; buttons {:?}", &ids[n - 2..]);
    }
}
// ---- STRIAWAVECACHEPREF (LEDGER SR9098): the peak cache as a saved preference (named tail block) ----
// `stria.waveform.peak_cache` (prefs_core SCHEMA, Bool, default false) is read ONCE at start from Principia's store,
// read-only (tabula `HighlightPrefs::load`'s shape; Principia stays the writer of record). `--peak-cache` turns the cache
// on for one run, `--no-peak-cache` off for one run whatever the preference says (`cli`). Owed: NLE-WAVEFORM-CACHE-FACE
// (no in-app toggle: `pref set stria.waveform.peak_cache true`).

/// STRIAWAVECACHEPREF (SR9098): the saved preference (an unreadable store or an unset key: off).
fn peak_cache_pref() -> bool {
    principia::PrefStore::load(principia::default_prefs_path()).is_ok_and(|store| peak_cache_from(store.get("stria", "waveform.peak_cache")))
}

/// STRIAWAVECACHEPREF (SR9098): the cache is on only for a stored `Bool(true)` (the default lives here, with the
/// consumer: unset or any other value is off).
fn peak_cache_from(v: Option<bandy::PrefValue>) -> bool {
    matches!(v, Some(bandy::PrefValue::Bool(true)))
}

#[cfg(test)]
mod striawavecachepref_tests {
    use super::peak_cache_from;
    use bandy::PrefValue;

    /// STRIAWAVECACHEPREF (SR9098): only a stored `true` turns the cache on; unset, `false` and a wrong type are off.
    #[test]
    fn striawavecachepref_pref_reads_bool() {
        assert!(peak_cache_from(Some(PrefValue::Bool(true))));
        assert!(!peak_cache_from(Some(PrefValue::Bool(false))));
        assert!(!peak_cache_from(None));
        assert!(!peak_cache_from(Some(PrefValue::Str("true".into()))));
        println!("striawavecachepref: pref true -> on; false / unset / string -> off");
    }
}
// ---- STRIASEQFACE (LEDGER SR9088): the witness's `seqrate:<rate>` token (named tail block) ----
#[cfg(test)]
mod striaseqface_tests {
    use super::*;

    /// `seqrate:<rate>` is the face's `seqrate <rate>` word, bare `seqrate` the Rate button's; over the synthetic (movie)
    /// fixture with nothing selected the word is taken and refused by name, the timeline unchanged.
    #[test]
    fn striaseqface_token_carries_the_rate() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        for (tok, want) in [("seqrate:12", "seqrate 12"), ("seqrate:25/2", "seqrate 25/2"), ("seqrate", "seqrate")] {
            let m = token(&mut face, tok).expect(tok);
            assert!(matches!(m.as_slice(), [SMessage::Input { target, text }] if target == SURFACE && text == want), "{tok}");
        }
        let mut face = face;
        assert_eq!(drive(&mut face, "seqrate:12"), vec![format!("seqrate: {}", timeline_core::EditError::NoClip)]);
        assert_eq!(face.state.timeline, tl);
    }
}

// ---- STRIASEQIMPORT (LEDGER SR9122): the witness's `seq:<reel>:<pattern>` token (named tail block) ----
#[cfg(test)]
mod striaseqimport_tests {
    use super::*;

    /// `seq:<reel>:<pattern>` is the face's `seq <reel> <pattern>` word (a `:` in the pattern kept), bare `seq` the Seq
    /// button's; over the synthetic fixture the bare word is taken and refused with its usage, a pattern matching no file
    /// refused by name, the timeline unchanged.
    #[test]
    fn striaseqimport_token_carries_the_pattern() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        for (tok, want) in [("seq:SHOT:/d/f_%04d.png@25/2", "seq SHOT /d/f_%04d.png@25/2"), ("seq:SHOT:/a:b/f_%d.png", "seq SHOT /a:b/f_%d.png"), ("seq", "seq")] {
            let m = token(&mut face, tok).expect(tok);
            assert!(matches!(m.as_slice(), [SMessage::Input { target, text }] if target == SURFACE && text == want), "{tok}");
        }
        let mut face = face;
        assert_eq!(drive(&mut face, "seq"), vec![format!("seq: {}", nle_face::SEQ_USAGE)]);
        let errs = drive(&mut face, "seq:SHOT:/nonexistent-striaseqimport/f_%04d.png");
        assert!(errs.len() == 1 && errs[0].starts_with("seq: SHOT: "), "{errs:?}");
        assert_eq!(face.state.timeline, tl);
    }
}
// ---- STRIASEQHOLES (LEDGER SR9137): the witness's `seq-holes:<policy>` token (named tail block) ----
#[cfg(test)]
mod striaseqholes_tests {
    use super::*;

    /// `seq-holes:hold` / `seq-holes:refuse` are the face's `seq-holes <policy>` word, bare `seq-holes` the Holes button's; over
    /// the synthetic (movie) fixture with nothing selected the word is taken and refused by name, the timeline unchanged.
    #[test]
    fn striaseqholes_token_carries_the_policy() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        for (tok, want) in [("seq-holes:hold", "seq-holes hold"), ("seq-holes:refuse", "seq-holes refuse"), ("seq-holes", "seq-holes")] {
            let m = token(&mut face, tok).expect(tok);
            assert!(matches!(m.as_slice(), [SMessage::Input { target, text }] if target == SURFACE && text == want), "{tok}");
        }
        let mut face = face;
        assert_eq!(drive(&mut face, "seq-holes:hold"), vec![format!("seq-holes: {}", timeline_core::EditError::NoClip)]);
        assert_eq!(face.state.timeline, tl);
    }
}
// ---- STRIASEQPATH (LEDGER SR9144): `load` opens a sequence reel from the document's `* UNA SEQPATH` (named tail block) ----
#[cfg(test)]
mod striaseqpath_tests {
    use super::*;

    /// An EDL whose sequence reel names its pattern loads with NO `--src` for it (the loader no longer dies); the pattern
    /// here points at a missing directory, so the reel stays empty and the face's message row names the refusal.
    #[test]
    fn striaseqpath_load_needs_no_src() {
        let dir = std::env::current_exe().unwrap().parent().unwrap().join(format!("striaseqpath-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let gone = format!("{}/gone/f_%04d.png", dir.display());
        let mut tl = Timeline::new(25);
        let s = tl.add_source("SHOT", 3);
        tl.add_track(timeline_core::Kind::Video);
        tl.tracks[0].clips = vec![timeline_core::Clip::new(s, 0, 3, 0)];
        tl.sources[0].seq_path = Some(gone.clone());
        let edl_path = dir.join("shot.edl");
        std::fs::write(&edl_path, edl::write(&tl, "shot").unwrap()).unwrap();
        let c = Cli { edl: Some(edl_path.display().to_string()), synth: false, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: false, mute: false, keys: None, served: false, clips: false, keymap: None, bin: false, peak_cache: false };
        let (opened, sources) = load(&c);
        assert_eq!(opened, tl, "the document loaded whole");
        let mut face = Face::new(EditorState::new(opened), sources, (320, 160), PixelOrder::Rgba, false);
        let err = face.notes.error.take().expect("the refusal on the message row");
        assert!(err.starts_with("SHOT: ") && err.contains(&gone), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
// ---- STRIAPROXYEXPORTWITNESS (LEDGER SR9164): the witness's watch object (named tail block) ----
/// The witness's `"watch"` object, only while reels are watched (`Face::watching`): the reels, the sources generation, the
/// last watch note and whether the last finished export was stale by the range rule (`null` before one finished; its
/// reloaded reels as `stale_reels` when stale). `export_json` is untouched; the default line is unchanged.
fn watch_json(face: &Face) -> String {
    if !face.watching() {
        return String::new();
    }
    let q = |s: &str| format!("\"{}\"", json_str(s)); // STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
    let reels: Vec<String> = face.watch_reels().iter().map(|r| q(r.as_str())).collect();
    let note = face.watch_note().map(q).unwrap_or_else(|| "null".into());
    let stale = match face.export_stale_reels() {
        None => "null".to_string(),
        Some([]) => "false".to_string(),
        Some(rs) => format!("true,\"stale_reels\":[{}]", rs.iter().map(|r| q(r.as_str())).collect::<Vec<_>>().join(",")),
    };
    format!(",\"watch\":{{\"reels\":[{}],\"gen\":{},\"note\":{note},\"export_stale\":{stale}{}}}", reels.join(","), face.sources_gen(), lost_json(face)) // STRIAWATCHRELINK (SR9181): `"lost"` only when a reel is lost (file tail)
}

#[cfg(test)]
mod striaproxyexportwitness_tests {
    use super::*;

    /// STRIAPROXYEXPORTWITNESS M3: no reel paths -> no `"watch"` field; paths that do not exist (nothing written) -> the
    /// object with generation 0, no note and no finished export.
    #[test]
    fn striaproxyexportwitness_watch_field_only_while_watching() {
        let (tl, src) = nle_face::synth_fixture();
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(watch_json(&f), "");
        let (tl, src) = nle_face::synth_fixture();
        let paths = vec![("A".to_string(), "no-such-reel-a.mp4".into()), ("B".to_string(), "no-such-reel-b.mp4".into())];
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_reel_paths(paths);
        assert_eq!(watch_json(&f), r#","watch":{"reels":["A","B"],"gen":0,"note":null,"export_stale":null}"#);
        assert!(drive(&mut f, "zoom+").is_empty());
        assert_eq!(watch_json(&f), r#","watch":{"reels":["A","B"],"gen":0,"note":null,"export_stale":null}"#);
        println!("striaproxyexportwitness witness: {}", watch_json(&f));
    }
}
// ---- STRIAKEYSCONFIG (LEDGER SR9161): `--keys <file>` rebinds the face's key table (named tail block) ----

/// STRIAKEYSCONFIG (SR9161): the face with `--keys <file>`'s table (`Face::with_keys`); a file that cannot be read is
/// refused by name on `last_error` (`keys: <path>: <why>`) and the face opens with the built-in map. No `--keys`: as is.
fn keys_file(c: &Cli, face: Face) -> Face {
    let Some(path) = c.keys.as_deref() else { return face };
    match std::fs::read_to_string(path) {
        Ok(text) => face.with_keys(&text),
        Err(e) => {
            let mut face = face;
            face.notes.error = Some(format!("keys: {path}: {e}"));
            face
        }
    }
}

#[cfg(test)]
mod striakeysconfig_tests {
    use super::*;

    /// STRIAKEYSCONFIG M3: a `--keys` path that cannot be read is refused by name in the witness's errors and the face
    /// keeps the built-in map; with no `--keys` the face is untouched (writes no file).
    #[test]
    fn striakeysconfig_witness_missing_file_is_refused() {
        let path = "striakeysconfig-no-such-keys-file.txt";
        let c = Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: false, mute: false, keys: Some(path.into()), served: false, clips: false, keymap: None, bin: false, peak_cache: false };
        let (tl, src) = nle_face::synth_fixture();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        let e = face.notes.error.take().expect("a refusal");
        assert!(e.starts_with(&format!("keys: {path}: ")), "{e}");
        assert!(face.keys().iter().map(|(k, a)| (k.as_str(), *a)).eq(nle_face::KEYS.iter().copied()));
        let (tl, src) = nle_face::synth_fixture();
        let plain = route(&Cli { keys: None, ..c }, Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false));
        assert!(plain.notes.error.is_none());
        assert_eq!(plain.keys().len(), nle_face::KEYS.len());
        println!("striakeysconfig witness: --keys {path} -> {e}");
    }
}

// ---- STRIAKEYSUNBIND (LEDGER SR9185): `--keys-dump` prints the effective key table as a keys file (named tail block) ----

/// STRIAKEYSUNBIND (SR9185): `--keys-dump`'s text: `None` without the flag; else the table `parse_keys` makes of the
/// `--keys` file's text (of "" without `--keys`: the built-in map) written by `keys_dump`, or the refusal by name
/// (`keys: <path>: <why>` for a file that cannot be read, `parse_keys`'s message for a refused one).
fn keys_dump_text(args: &[String]) -> Option<Result<String, String>> {
    if !args.iter().any(|a| a == "--keys-dump") {
        return None;
    }
    let text = match args.iter().position(|a| a == "--keys").and_then(|i| args.get(i + 1)) {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) => return Some(Err(format!("keys: {path}: {e}"))),
        },
        None => String::new(),
    };
    Some(nle_face::parse_keys(&text).map(|keys| nle_face::keys_dump(&keys)))
}

/// STRIAKEYSUNBIND (SR9185): with `--keys-dump`, print the table to stdout and exit 0 (a refusal: `die`, exit 1); runs
/// before `cli()`, so the dump needs no `<edl>`. Without the flag: returns.
fn keys_dump_main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match keys_dump_text(&args) {
        None => {}
        Some(Ok(text)) => {
            print!("{text}");
            std::process::exit(0);
        }
        Some(Err(e)) => die(e),
    }
}

#[cfg(test)]
mod striakeysunbind_tests {
    use super::*;

    /// STRIAKEYSUNBIND M3: no `--keys-dump` is no dump; the flag alone dumps the built-in map; a `--keys` path that cannot
    /// be read is refused by name (writes no file).
    #[test]
    fn striakeysunbind_dump_args() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        assert!(keys_dump_text(&args(&["--synth"])).is_none());
        let builtin = nle_face::parse_keys("").expect("the built-in map");
        let text = keys_dump_text(&args(&["--keys-dump"])).expect("a dump").expect("no refusal");
        assert_eq!(text, nle_face::keys_dump(&builtin));
        assert!(text.contains("Space = play\n"), "{text}");
        assert_eq!(nle_face::parse_keys(&text), Ok(builtin));
        let path = "striakeysunbind-no-such-keys-file.txt";
        let e = keys_dump_text(&args(&["--keys", path, "--keys-dump"])).expect("a dump").expect_err("a refusal");
        assert!(e.starts_with(&format!("keys: {path}: ")), "{e}");
        println!("striakeysunbind witness: --keys-dump -> {} lines; --keys {path} -> {e}", text.lines().count());
    }
}

// ---- STRIASEQRELINK (LEDGER SR9174): the `seq-relink:<reel>:<pattern>` token, the Relink button, a relative SEQPATH (named tail block) ----
#[cfg(test)]
mod striaseqrelink_tests {
    use super::*;

    /// `seq-relink:<reel>:<pattern>` is the face's `seq-relink <reel> <pattern>` word (a `:` in the pattern kept); the
    /// Relink button sits right before the help button; bare, the word is refused with its usage, the timeline unchanged.
    #[test]
    fn striaseqrelink_token_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        for (tok, want) in [("seq-relink:SHOT:/a:b/f_%04d.png", "seq-relink SHOT /a:b/f_%04d.png"), ("seq-relink", "seq-relink")] {
            let m = token(&mut face, tok).expect(tok);
            assert!(matches!(m.as_slice(), [SMessage::Input { target, text }] if target == SURFACE && text == want), "{tok}");
        }
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let Some(TetraNode::Button { id, .. }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "seq-relink")) else { panic!("no button before help") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold
        assert_eq!(id, "seq-relink");
        let mut face = face;
        assert_eq!(drive(&mut face, "seq-relink"), vec![format!("seq-relink: {}", nle_face::SEQ_RELINK_USAGE)]);
        assert_eq!(face.state.timeline, tl);
    }

    /// An EDL whose SEQPATH is relative is read against the EDL's folder, not the working directory: the refusal for a
    /// missing folder names the joined absolute pattern, and the model keeps the document's relative text.
    #[test]
    fn striaseqrelink_load_resolves_relative() {
        let dir = std::env::current_exe().unwrap().parent().unwrap().join(format!("striaseqrelink-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut tl = Timeline::new(25);
        let s = tl.add_source("SHOT", 3);
        tl.add_track(timeline_core::Kind::Video);
        tl.tracks[0].clips = vec![timeline_core::Clip::new(s, 0, 3, 0)];
        tl.sources[0].seq_path = Some(String::from("gone/f_%04d.png"));
        let edl_path = dir.join("shot.edl");
        std::fs::write(&edl_path, edl::write(&tl, "shot").unwrap()).unwrap();
        let c = Cli { edl: Some(edl_path.display().to_string()), synth: false, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: false, mute: false, keys: None, served: false, clips: false, keymap: None, bin: false, peak_cache: false };
        let (opened, sources) = load(&c);
        assert_eq!(opened, tl, "the model keeps the relative text");
        let mut face = Face::new(EditorState::new(opened), sources, (320, 160), PixelOrder::Rgba, false);
        let err = face.notes.error.take().expect("the refusal on the message row");
        assert!(err.contains(&format!("{}/gone/f_%04d.png", dir.display())), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- STRIAWATCHRELINK (LEDGER SR9181): the watch object's lost reels (named tail block) ----
// `Face::watch_lost` (a reel whose file vanished after it was read, or that would not reopen) prints as `,"lost":["A"]`
// inside SR9164's `"watch"` object, only when a reel is lost: every witness line without a lost reel stays byte-identical.

/// STRIAWATCHRELINK (LEDGER SR9181): `""` when no reel is lost, else `,"lost":["A",..]`.
fn lost_json(face: &Face) -> String {
    let lost = face.watch_lost();
    if lost.is_empty() {
        return String::new();
    }
    let reels: Vec<String> = lost.iter().map(|r| format!("\"{}\"", json_str(r))).collect(); // STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
    format!(",\"lost\":[{}]", reels.join(","))
}

#[cfg(test)]
mod striawatchrelink_tests {
    use super::*;

    /// STRIAWATCHRELINK M3: a watched reel whose file is removed after it was read is lost once: the watch object gains
    /// `"lost":["A"]`; paths that never existed lose nothing (SR9164's object unchanged).
    #[test]
    fn striawatchrelink_lost_field_only_when_lost() {
        let (tl, src) = nle_face::synth_fixture();
        let paths = vec![("A".to_string(), "no-such-reel-a.mp4".into())];
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_reel_paths(paths);
        assert!(drive(&mut f, "zoom+").is_empty());
        assert_eq!(lost_json(&f), "", "a file missing at open is not lost");
        let dir = std::env::current_exe().unwrap().parent().unwrap().join(format!("striawatchrelink-witness-{}", std::process::id())); // beside the test binary, inside the target dir
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pa = dir.join("A.mp4");
        std::fs::write(&pa, stria::nle::synth_source(0, 50, 25)).unwrap();
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_reel_paths(vec![("A".to_string(), pa.clone())]);
        assert_eq!(lost_json(&f), "");
        std::fs::remove_file(&pa).unwrap();
        let _ = drive(&mut f, "zoom+");
        assert_eq!(lost_json(&f), r#","lost":["A"]"#);
        assert!(watch_json(&f).ends_with(r#""export_stale":null,"lost":["A"]}"#), "{}", watch_json(&f));
        let _ = std::fs::remove_dir_all(&dir);
        println!("striawatchrelink witness: {}", watch_json(&f));
    }
}
// ---- STRIAOPACITYEASE (LEDGER SR9192): `--do opacity-ease:<leave>` (named tail block) ----
#[cfg(test)]
mod striaopacityease_tests {
    use super::*;

    /// `--do at:12:0,opacity-key:40,opacity-ease:hold` holds the point at the playhead with no error; an unknown leave
    /// is refused by name on the message row.
    #[test]
    fn striaopacityease_do_hold() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,opacity-key:40,opacity-ease:hold");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| c.opacity_keys.leave_of(c.key_tick(12))), Some(None), "held");
        let errors = drive(&mut face, "opacity-ease:fast");
        assert!(!errors.is_empty(), "an unknown leave is refused");
        println!("striaopacityease: --do opacity-ease:hold, opacity-ease:fast -> {errors:?}");
    }
}
// ---- STRIAKEYSLIVE (LEDGER SR9195): `--do keys-save:<path>` / `keys-load:<path>` reach the face's typed words (named tail block) ----

#[cfg(test)]
mod striakeyslive_tests {
    use super::*;

    /// STRIAKEYSLIVE M3: a `keys-save:<p>` / `keys-save!:<p>` / `keys-load:<p>` token is the one typed word the window sends
    /// (`Input { SURFACE, "<word> <p>" }`); no file is written.
    #[test]
    fn striakeyslive_do_keys_save_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        for w in ["keys-save", "keys-save!", "keys-load"] {
            let msgs = token(&mut face, &format!("{w}:mine.keys")).expect("a token");
            assert!(matches!(msgs.as_slice(), [SMessage::Input { target, text }] if target == SURFACE && *text == format!("{w} mine.keys")), "{w}: {msgs:?}");
        }
        println!("striakeyslive witness: keys-save / keys-save! / keys-load tokens");
    }
}
// ---- STRIASEQBIN (LEDGER SR9187): the witness's bin rows name a reel's facts (named tail block) ----
/// STRIASEQBIN: a bin row's `,"facts":"<text>"` (`Face::bin_facts`: a sequence reel's line, a lost reel's `lost: <why>`);
/// empty when the reel has none, so a movie reel's row is unchanged.
fn bin_facts_json(face: &Face, id: timeline_core::SourceId) -> String {
    face.bin_facts(id).map(|f| format!(",\"facts\":\"{}\"", json_str(&f))).unwrap_or_default() // STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
}

#[cfg(test)]
mod striaseqbin_tests {
    use super::*;

    /// A document whose sequence reel failed to open: the witness's bin row names it `lost: <why>`, the movie-free synth
    /// rows stay as they were, and `bin:0` on the lost row is refused by name with no edit.
    #[test]
    fn striaseqbin_bin_json_carries_facts() {
        let dir = std::env::current_exe().unwrap().parent().unwrap().join(format!("striaseqbin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let gone = format!("{}/gone/f_%04d.png", dir.display());
        let mut tl = Timeline::new(25);
        let s = tl.add_source("SHOT", 3);
        tl.add_track(timeline_core::Kind::Video);
        tl.tracks[0].clips = vec![timeline_core::Clip::new(s, 0, 3, 0)];
        tl.sources[0].seq_path = Some(gone.clone());
        let edl_path = dir.join("shot.edl");
        std::fs::write(&edl_path, edl::write(&tl, "shot").unwrap()).unwrap();
        let c = Cli { edl: Some(edl_path.display().to_string()), synth: false, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false };
        let (opened, sources) = load(&c);
        let mut face = route(&c, Face::new(EditorState::new(opened.clone()), sources, c.size, PixelOrder::Rgba, false));
        let _ = face.notes.error.take();
        let j = bin_json(&c, &face);
        assert!(j.starts_with(r#","bin":[{"reel":"SHOT","dur":"00:00:00:03","kind":"V","facts":"lost: "#), "{j}");
        assert!(j.contains("gone"), "names the pattern: {j}");
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "bin:0", Some((1, 0)), &mut presses);
        assert_eq!(errors.len(), 1, "{errors:?}"); // fold3 r7: `drive_on` moves `last_error` into the errors it returns (`if let Some(e) = face.last_error.take() { errors.push(e); }`); the form of striabinlostrangewit
        assert!(errors[0].starts_with("SHOT: lost: "), "{errors:?}");
        assert_eq!((&face.state.timeline, face.state.undo_depth()), (&opened, 0), "no edit, no undo step");
        let (tl, src) = nle_face::synth_fixture();
        let plain = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        assert!(!bin_json(&c, &plain).contains("facts"), "movie reels carry no facts");
        let _ = std::fs::remove_dir_all(&dir);
        println!("striaseqbin witness: a lost SEQPATH reel's bin row reads `lost: ...`; bin:0 refused, no edit");
    }
}
// ---- STRIACLIPDISABLE (LEDGER SR9199): `--do clip-off` and its button (named tail block) ----
#[cfg(test)]
mod striaclipdisable_tests {
    use super::*;

    /// The transport's `clip-off` button sits right before the help button and fires its VERBS word; `--do
    /// at:12:0,clip-off` switches the clicked clip off with no error.
    #[test]
    fn striaclipdisable_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["clip-off"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let errors = drive(&mut face, "at:12:0,clip-off");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| c.off), Some(true));
        println!("striaclipdisable: buttons {:?}", &ids[n - 2..]);
    }
}
// ---- STRIASTALEWITNESS (LEDGER SR9209): the witness's scan object (named tail block) ----
/// The witness's `"scan"` object, only once a normalize or loudness scan has been joined (`Face::scan_seen`): its kind
/// and whether its reading was stale (`stale_reels`, the reels reloaded after its clone, when it was). The default line
/// is unchanged; `export_json` is untouched.
fn scan_json(face: &Face) -> String {
    let Some((kind, reels)) = face.scan_seen() else { return String::new() };
    let stale = if reels.is_empty() {
        "false".to_string()
    } else {
        let list: Vec<String> = reels.iter().map(|r| format!("\"{}\"", json_str(r))).collect(); // STRIAWITNESSESCAPE (SR9283): JSON-escaped through the one escape fn (file tail)
        format!("true,\"stale_reels\":[{}]", list.join(","))
    };
    format!(",\"scan\":{{\"kind\":\"{}\",\"stale\":{stale}}}", json_str(kind)) // STRIAWITNESSJSONESCAPEVOCAB (SR9978): through the one escape fn (file tail)
}

#[cfg(test)]
mod striastalewitness_tests {
    use super::*;

    /// STRIASTALEWITNESS M3: no field before a scan is joined (an unrelated word joins nothing); a joined loudness
    /// measure with no reload prints `{"kind":"loudness","stale":false}`.
    #[test]
    fn striastalewitness_scan_field_only_after_a_joined_scan() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(scan_json(&f), "");
        let _ = drive(&mut f, "zoom+");
        assert_eq!(scan_json(&f), "");
        assert!(f.verb("loudness"));
        assert!(f.wait_loudness());
        let _ = f.notes.error.take();
        assert_eq!(scan_json(&f), r#","scan":{"kind":"loudness","stale":false}"#);
        println!("striastalewitness witness: {}", scan_json(&f));
    }
}
// ---- STRIAMATCHFRAME (LEDGER SR9201): `match` on the witness (named tail block) ----

#[cfg(test)]
mod striamatchframe_tests {
    use super::*;

    /// `--do ruler:15,match` loads B at 5 with the clip's range as marks, the timeline and undo untouched; a gap tick is
    /// refused on the message line and loads nothing.
    #[test]
    fn striamatchframe_token_loads_the_matched_reel() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "ruler:15,match");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(source_json(&face), r#","source":{"reel":"B","at":5,"in":0,"out":10,"matched":5}"#); // STRIAMATCHREVERSE (SR9224): the matched tick named
        assert_eq!((face.state.timeline.clone(), face.state.undo_depth()), (tl0, 0));
        let (tl, src) = nle_face::synth_fixture();
        let mut gap = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut gap, "ruler:22,match"), vec!["match: no such clip".to_string()]);
        assert_eq!(source_json(&gap), "");
        println!("striamatchframe witness: --do ruler:15,match -> source B at 5 in 0 out 10; ruler:22,match -> match: no such clip");
    }
}
// ---- STRIACLIPFIND (LEDGER SR9211): `--do find-clip:<text>` (named tail block) ----
#[cfg(test)]
mod striaclipfind_tests {
    use super::*;

    /// `--do find-clip:B` selects the two B clips with no error, the playhead at 10, and the note names the count.
    #[test]
    fn striaclipfind_do_find_clip() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "find-clip:B");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("find-clip: 2 clips of B"));
        assert_eq!((face.state.selection, face.state.playhead), (Some((0, 1)), 10));
        println!("striaclipfind: --do find-clip:B -> {:?}", face.message_text());
    }
}

// ---- STRIAOPACITYEASEFACE (LEDGER SR9212): the `opacity-ease` button and `--do opacity-ease` (named tail block) ----
#[cfg(test)]
mod striaopacityeaseface_tests {
    use super::*;

    /// The transport's button before help is `opacity-ease`; `--do at:12:0,opacity-key:40,opacity-ease` holds the point
    /// at the playhead with no error and the message reads the key with its leave.
    #[test]
    fn striaopacityeaseface_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["opacity-ease"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,opacity-key:40,opacity-ease");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("opacity key: 40 % at 12 hold"));
        println!("striaopacityeaseface: buttons {:?}", &ids[n - 2..]);
    }
}
// ---- STRIACLIPDUP (LEDGER SR9202): the dup / dup-ripple buttons and `--do` words (named tail block) ----

#[cfg(test)]
mod striaclipdup_tests {
    use super::*;

    /// `--do at:12:0,dup`: B (V1, 0..10 at 10) gets a copy at 20, no error, ONE undo step; `dup-ripple` then ripples
    /// V1; the two buttons sit before the help button.
    #[test]
    fn striaclipdup_witness_dup_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,dup");
        assert_eq!(errors, vec!["dup: clips overlap".to_string()], "A 23..33 sits at 25");
        let errors = drive(&mut face, "dup-ripple");
        assert!(errors.is_empty(), "{errors:?}");
        let v1: Vec<(i64, i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.src_in, c.src_out, c.at)).collect();
        assert_eq!(v1, vec![(13, 23, 0), (0, 10, 10), (0, 10, 20), (23, 33, 35)]);
        assert_eq!(face.state.timeline.tracks[1], tl0.tracks[1]);
        assert_eq!((face.state.undo_depth(), face.state.selection), (1, Some((0, 2))));
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let words: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { action: SMessage::Input { text, .. }, .. } => Some(text.clone()), _ => None }).collect();
        let p = words.iter().position(|w| w == "dup").expect("dup"); assert!(words[p..p + 2] == ["dup", "dup-ripple"] && words.last().map(String::as_str) == Some("help")); // STRIAPASTEHERE (SR9318): `copy-here` now sits between these and help
        println!("striaclipdup witness: V1 {v1:?}");
    }
}
// ---- STRIATOPTAIL (LEDGER SR9213): `--do top` and its siblings reach the editor's trim to the playhead (named tail block) ----
#[cfg(test)]
mod striatoptail_tests {
    use super::*;

    /// `at:13:0` selects B[0,10)@10 at 13; `top` trims its head to the playhead (src_in 3, at 13) in one undo step; the
    /// ripple word is a token too (refused by name at B's new head: not strictly inside); a word that is no token is refused.
    #[test]
    fn striatoptail_do_top_and_ripple() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:13:0");
        assert!(errors.is_empty(), "{errors:?}");
        let d0 = face.state.undo_depth();
        let errors = drive(&mut face, "top");
        assert!(errors.is_empty(), "{errors:?}");
        let c = face.state.timeline.tracks[0].clips[1];
        assert_eq!((c.src_in, c.at, face.state.undo_depth()), (3, 13, d0 + 1));
        let tl1 = face.state.timeline.clone();
        assert_eq!(drive(&mut face, "tail-ripple"), vec![timeline_core::face::notes::nothing_to_cut_note("tail-ripple")], "13 is B's head now: not strictly inside"); // STRIANOSEL (SR1338, R136)
        assert_eq!(face.state.timeline, tl1);
        assert_eq!(drive(&mut face, "toptail"), vec!["bad token toptail".to_string()]);
        println!("striatoptail: --do top -> B src_in {} at {}", c.src_in, c.at);
    }
}

// ---- STRIAEXPORTPRESETDIR (LEDGER SR9218): the witness's export presets (named tail block) ----
/// The witness's `"presets"` field: every export preset of the document as `{"name","format","audio","range","dir"}` in
/// stored order (`range` the kind: `all`, `marks` or `marker`; `dir` as the document stores it, relative to its folder
/// when under it), only when the document holds one (a `"` shown `'`, `markers_json`'s rule); the default line is unchanged.
fn presets_json(face: &Face) -> String {
    let p = &face.state.timeline.export_presets;
    if p.is_empty() {
        return String::new();
    }
    let q = |s: &str| json_str(s); // STRIAEXPORTPRESETWITNESS (SR9234): JSON-escaped through the one escape fn (file tail)
    let items: Vec<String> = p
        .iter()
        .map(|k| {
            let range = match k.range {
                timeline_core::PresetRange::Whole => "all",
                timeline_core::PresetRange::Marks(..) => "marks",
                timeline_core::PresetRange::Marker(_) => "marker",
            };
            format!("{{\"name\":\"{}\",\"format\":\"{}\",\"audio\":\"{}\",\"range\":\"{range}\",\"dir\":\"{}\"}}", q(&k.name), q(&k.fmt), q(&k.audio), q(&k.dir))
        })
        .collect();
    format!(",\"presets\":[{}]", items.join(","))
}

#[cfg(test)]
mod striaexportpresetdir_tests {
    use super::*;

    fn preset(name: &str, dir: &str, range: timeline_core::PresetRange) -> timeline_core::ExportPreset {
        timeline_core::ExportPreset { name: name.to_string(), dir: dir.to_string(), fmt: "png".to_string(), audio: "aac:96".to_string(), range, knob: None }
    }

    /// STRIAEXPORTPRESETDIR M3: no `"presets"` on a fresh face; two presets (a relative directory, a marker range) listed
    /// in stored order with the directory as stored.
    #[test]
    fn striaexportpresetdir_witness_presets_field() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(presets_json(&face), "");
        assert!(face.state.save_export_preset(preset("Daily cut", "out", timeline_core::PresetRange::Whole)));
        assert!(face.state.save_export_preset(preset("Take \"1\"", "/abs/x", timeline_core::PresetRange::Marker("Take".to_string()))));
        assert_eq!(
            presets_json(&face),
            r#","presets":[{"name":"Daily cut","format":"png","audio":"aac:96","range":"all","dir":"out"},{"name":"Take \"1\"","format":"png","audio":"aac:96","range":"marker","dir":"/abs/x"}]"#
        );
        println!("striaexportpresetdir witness: {}", presets_json(&face));
    }

    /// STRIAEXPORTPRESETDIR M3: `export-preset-run:<name>` carries the name (spaces kept) to the face's word; a name holding
    /// `:` is a bad token (owed NLE-EXPORT-PRESET-WITNESS-COLON).
    #[test]
    fn striaexportpresetdir_run_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let ms = token(&mut face, "export-preset-run:Daily cut").expect("the token");
        assert!(matches!(ms.as_slice(), [SMessage::Input { text, .. }] if text == "export-preset run Daily cut"), "{ms:?}");
        assert!(token(&mut face, "export-preset-run:a:b").is_none());
        assert!(token(&mut face, "export-preset-run").is_none());
    }
}
// ---- STRIAMATCHREVERSE (LEDGER SR9224): the matched tick in the source JSON and `match-back` on the witness (named tail block) ----
// SR9201 owed NLE-MATCH-FRAME-JSON: `source_json` names the tick `match` loaded at (`SourceMon::matched`) only when one is
// set, so every other load reads as before.

/// `,"matched":<tick>` when the monitor was loaded by `match`, else nothing.
fn matched_json(m: &timeline_core::editor::SourceMon) -> String {
    m.matched.map_or_else(String::new, |t| format!(",\"matched\":{t}"))
}

#[cfg(test)]
mod striamatchreverse_tests {
    use super::*;

    /// `source:B` names no matched tick; `ruler:15,match` names 5; `ruler:0,match-back` puts the timeline playhead back on
    /// 15 with no undo step; with nothing loaded `match-back` is refused by name.
    #[test]
    fn striamatchreverse_json_and_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "match-back"), vec!["match-back: no such source".to_string()]);
        assert!(drive(&mut face, "source:B").is_empty());
        assert!(!source_json(&face).contains("matched"));
        let errors = drive(&mut face, "ruler:15,match,ruler:0,match-back");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(source_json(&face), r#","source":{"reel":"B","at":5,"in":0,"out":10,"matched":5}"#);
        assert_eq!((face.state.playhead, face.state.undo_depth()), (15, 0));
        println!("striamatchreverse witness: --do ruler:15,match,ruler:0,match-back -> source B at 5 matched 5, playhead 15");
    }
}
// ---- STRIAWITNESSWAIT (LEDGER SR9222): the witness's wait token (named tail block) ----
/// The most face-clock ticks one `wait` token drives before it gives up by name.
const WAIT_TICKS: u32 = 3000;

/// `wait` / `wait:<kind>` (`kind` one of `nle_face::BUSY_KINDS`; bare `wait`: any of them): drive the face clock
/// ([`Face::clock_tick`], `serve`'s body, one frame of the timeline's rate apart) until `Face::busy(kind)` is false, a
/// repaint after each tick that asks for one; each tick's `last_error` (a failure, refusal or cancel) goes to `errors`, a progress or success line is the face note and only the last one stands for `"note"` (STRIAFACENOTEWITNESSPROGRESS SR10055), except an export's finished line, which still rides `last_error` and so `errors` (STRIAEXPORTDURATIONWIT SR10148). Still busy after
/// the bound: the named error `<tok>: still running after <n> ticks`. Any other token is `None`
/// (`wait:x` stays a bad token). Playback and a hover dwell are not waited on.
/// STRIAWITNESSWAITMORE (SR9237): `wait:<kind>:<ticks>` sets the bound (`<ticks>` ASCII digits, a u32 of at least 1;
/// [`WAIT_TICKS`] without it); a bad bound (empty, 0, a sign, a non-digit, an overflow, a further `:`) and `wait::<n>`
/// are bad tokens.
/// STRIAWITNESSWAITWATCH (SR9979): on a served face (`scan.thread`) every fps-th tick also runs one `watch` pass.
fn wait_token(face: &mut Face, tok: &str, errors: &mut Vec<String>) -> Option<Vec<SMessage>> {
    let (kind, bound) = match tok.strip_prefix("wait") {
        Some("") => ("", WAIT_TICKS),
        Some(rest) => {
            let rest = rest.strip_prefix(':')?;
            let (kind, bound) = match rest.split_once(':') {
                Some((k, n)) => (k, Some(n)),
                None => (rest, None),
            };
            let kind = Some(kind).filter(|k| nle_face::BUSY_KINDS.contains(k))?;
            let bound = match bound {
                None => WAIT_TICKS,
                Some(n) => Some(n).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse::<u32>().ok()).filter(|n| *n >= 1)?,
            };
            (kind, bound)
        }
        None => return None,
    };
    let frame = std::time::Duration::from_nanos(1_000_000_000 / face.state.timeline.fps().unwrap_or(25).max(1) as u64);
    for n in 0..bound { // STRIAWITNESSWAITWATCH (SR9979): n counts the ticks for the served 1 s watch pass (file tail)
        if !face.busy(kind) {
            return Some(Vec::new());
        }
        std::thread::sleep(frame);
        if face.clock_tick() {
            let _ = face.frames();
        }
        striawitnesswaitwatch_pass(face, n, errors); // STRIAWITNESSWAITWATCH (SR9979): a served face runs SR9255's watch pass once every fps ticks, as `serve`'s 1 s arm does (file tail)
        if let Some(e) = face.notes.error.take() {
            errors.push(e);
        }
    }
    if face.busy(kind) {
        errors.push(format!("{tok}: still running after {bound} ticks"));
    }
    Some(Vec::new())
}

#[cfg(test)]
mod striawitnesswait_tests {
    use super::*;

    /// STRIAWITNESSWAIT M3: `loudness,wait:loudness` joins the measure inside the script: its line is among the errors,
    /// no timeout, nothing left running, and the scan object reads fresh.
    #[test]
    fn striawitnesswait_wait_joins_loudness() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "loudness,wait:loudness");
        assert!(!errors.iter().any(|e| e.contains("still running")), "{errors:?}");
        assert!(!errors.iter().any(|e| e.starts_with("loudness: ")) && f.notes.note.as_deref().is_some_and(|n| n.starts_with("loudness: ")), "{errors:?} {:?}", f.notes.note); // STRIAFACENOTEJOBS (SR10033): the job line is the note
        assert!(!f.busy(""));
        assert_eq!(scan_json(&f), r#","scan":{"kind":"loudness","stale":false}"#);
        println!("striawitnesswait witness: {}", scan_json(&f));
    }

    /// STRIAWITNESSWAIT M3: `wait` with nothing running returns at once with no error; `wait:bogus` is a bad token.
    #[test]
    fn striawitnesswait_wait_idle_and_bad_kind() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let t = std::time::Instant::now();
        assert!(drive(&mut f, "wait").is_empty());
        assert!(t.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(drive(&mut f, "wait:bogus"), vec!["bad token wait:bogus".to_string()]);
        assert_eq!(drive(&mut f, "waitx"), vec!["bad token waitx".to_string()]);
    }
}
// ---- STRIATRANSITIONALL (LEDGER SR9217): `--do transition-all[:<kind>][:<ticks>]` / `transition-none` (named tail block) ----
#[cfg(test)]
mod striatransitionall_tests {
    use super::*;

    /// Over the synthetic cut list (A@0, B@10 butted, a gap, A@25), Ctrl+A then `transition-all:4` puts a 4-tick
    /// Dissolve on the one butted cut (V1 10) as one undo step; `transition-none` takes it off as one more; a bare
    /// `transition-all` (one second = 25 ticks, past B's 10) refuses whole and names the cut, nothing changed.
    #[test]
    fn striatransitionall_do_words() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "key:Ctrl+a,transition-all:4");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline, tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap());
        assert_eq!(face.state.undo_depth(), 1);
        let errors = drive(&mut face, "transition-none");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline, tl);
        assert_eq!(face.state.undo_depth(), 2);
        let errors = drive(&mut face, "transition-all");
        assert_eq!(errors, vec!["transition-all: cut at V1 10: transition is longer than a clip's handle".to_string()]);
        assert_eq!((face.state.timeline == tl, face.state.undo_depth()), (true, 2));
        println!("striatransitionall: do words -> {errors:?}");
    }
}
// ---- STRIABINSORT (LEDGER SR9214): the witness's bin rows in THE shown order, its view named (named tail block) ----
/// STRIABINSORT: the bin's rows as the face shows them (timeline_core view's `bin_shown` under `Face::bin_view` and the
/// face's facts), the one order the painter and the click read.
fn bin_shown_rows(face: &Face) -> Vec<timeline_core::view::BinRow> {
    let facts = |id: timeline_core::SourceId| face.bin_facts(id);
    timeline_core::view::bin_shown(&face.state.timeline, Some(face.bin_view()), Some(&facts as &dyn Fn(timeline_core::SourceId) -> Option<String>)).into_iter().map(|(_, r)| r).collect()
}

/// STRIABINSORT: `,"binview":"<header>"` (`sort: <order>` / `filter: <text>`) whenever the view is not the default, even
/// when the canvas leaves no slot for the painted header; empty for the default view (the line unchanged).
fn bin_view_json(face: &Face) -> String {
    face.bin_view().header().map(|h| format!(",\"binview\":\"{}\"", json_str(&h))).unwrap_or_default() // STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
}

#[cfg(test)]
mod striabinsort_tests {
    use super::*;

    fn bin_cli() -> Cli {
        Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false }
    }

    /// The two buttons sit just before `help`; `bin-sort:name` + `bin-filter:b` narrow the witness's bin rows to B and name
    /// the view; `bin:0` with the header on its slot is B's row (SR852's insert), and bare `bin-filter` restores both rows
    /// with no `binview` field.
    #[test]
    fn striabinsort_bin_json_follows_the_view() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        { let w: Vec<String> = ["bin-sort", "bin-filter"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let c = bin_cli();
        let (tl, src) = nle_face::synth_fixture();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        let errors = drive(&mut face, "bin-sort:name,bin-filter:b");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(bin_json(&c, &face), r#","bin":[{"reel":"B","dur":"00:00:02:00","kind":"AV"}],"binview":"sort: name  filter: b""#);
        assert_eq!(face.state.undo_depth(), 0, "a view, not an edit");
        assert_eq!(face.bin_top(), 1, "one row on a two-row canvas: the header shows");
        let errors = drive(&mut face, "bin:0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.undo_depth(), 1, "bin:0 is the shown row B, not the header");
        assert_eq!(face.state.timeline.tracks[0].clips.iter().filter(|k| k.src == timeline_core::SourceId(1)).count(), 2);
        drive(&mut face, "bin-filter,bin-sort:doc");
        assert_eq!(bin_json(&c, &face), r#","bin":[{"reel":"A","dur":"00:00:02:00","kind":"AV"},{"reel":"B","dur":"00:00:02:00","kind":"AV"}]"#);
        println!("striabinsort witness: bin-sort:name,bin-filter:b -> bin [B] binview `sort: name  filter: b`; bin:0 inserts B");
    }
}
// ---- STRIAFINDNEXT (LEDGER SR9225): the `Find <` / `Find >` buttons and `--do find-next` (named tail block) ----
#[cfg(test)]
mod striafindnext_tests {
    use super::*;

    /// The transport's last three buttons are `find-prev`, `find-next`, `help`; `--do find-clip:B,find-next` steps with
    /// no error and the note names the position.
    #[test]
    fn striafindnext_buttons_and_do() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["find-prev", "find-next"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "find-clip:B,find-next");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("find-clip: 2 of 2 clips of B"));
        assert_eq!((face.state.selection, face.state.playhead), (Some((1, 1)), 10));
        println!("striafindnext: buttons {:?}; find-next -> {:?}", &ids[n - 3..], face.message_text());
    }
}
// ---- STRIACLIPLABELMORE (LEDGER SR9227): the witness's `"label"` field (named tail block) ----
/// The witness's `"label"` field: the PRIMARY selected clip's label name, only while that clip is labelled (the default
/// line unchanged).
fn label_json(face: &Face) -> String {
    face.state.selected().filter(|c| c.label != 0).map(|c| format!(",\"label\":\"{}\"", timeline_core::clip_label_name(c.label))).unwrap_or_default()
}

#[cfg(test)]
mod striacliplabelmore_tests {
    use super::*;

    /// `at:12:0,label:red` labels the clicked clip: the field reads `"label":"red"`, the note names it, the reel line carries
    /// ` [red]`; `label:none` takes the field away again.
    #[test]
    fn striacliplabelmore_witness_label_field() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(label_json(&face), "");
        let errors = drive(&mut face, "at:12:0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(label_json(&face), "", "an unlabelled clip has no field");
        let errors = drive(&mut face, "label:red");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(label_json(&face), ",\"label\":\"red\"");
        assert_eq!(face.message_text().as_deref(), Some("label: red on 1 clip"));
        assert!(reel_json(&face).starts_with(",\"reel\":\"B [red]: "), "{}", reel_json(&face));
        let errors = drive(&mut face, "label:none");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(label_json(&face), "");
        println!("striacliplabelmore witness: label:red -> \"label\":\"red\", label:none -> absent");
    }
}
// ---- STRIATOPTAILKEYS (LEDGER SR9232): `--do extend-in` / `extend-out` reach the editor's extend to the playhead (named tail block) ----
#[cfg(test)]
mod striatoptailkeys_tests {
    use super::*;

    /// `at:27:0` selects A[23,33)@25; at 22 `extend-in` grows its head back to the playhead (src_in 20, at 22) in one undo
    /// step; `extend-out` at 22 is refused by name (the playhead is not after the clip) and nothing moves.
    #[test]
    fn striatoptailkeys_do_extend() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:27:0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selection, Some((0, 2)));
        face.state.seek(22);
        let d0 = face.state.undo_depth();
        let errors = drive(&mut face, "extend-in");
        assert!(errors.is_empty(), "{errors:?}");
        let c = face.state.timeline.tracks[0].clips[2];
        assert_eq!((c.src_in, c.at, c.src_out, face.state.undo_depth()), (20, 22, 33, d0 + 1));
        let tl1 = face.state.timeline.clone();
        assert_eq!(drive(&mut face, "extend-out"), vec![timeline_core::face::notes::needs_selection_note("extend-out")]); // STRIANOSEL (SR1338, R136)
        assert_eq!(face.state.timeline, tl1);
        println!("striatoptailkeys: --do extend-in at 22 -> A src_in {} at {}", c.src_in, c.at);
    }
}
// ---- STRIATIMELINEINFO (LEDGER SR9228): the `Stats` button and `--do stats` / `stats:<reel>` (named tail block) ----
#[cfg(test)]
mod striatimelineinfo_tests {
    use super::*;

    /// The `Stats` button sits right before `?` and fires `stats`; `--do stats` and `--do stats:B` read their note with no
    /// error, no undo step, the document not dirtied.
    #[test]
    fn striatimelineinfo_button_and_do() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        { let w: Vec<String> = ["stats"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let d0 = face.state.undo_depth();
        let errors = drive(&mut face, "stats");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("stats: 2 tracks (1 V, 1 A), 6 clips, 00:00:01:10, 0 transitions, reels 2 used 0 unused"));
        let errors = drive(&mut face, "stats:B");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("stats: B on V1 at 00:00:00:10; A1 at 00:00:00:10"));
        assert_eq!((face.state.undo_depth(), face.dirty()), (d0, false));
        println!("striatimelineinfo: {:?}", face.message_text());
    }
}
// ---- STRIAFADEBOTH (LEDGER SR9233): the witness takes `fade-both:<n>` and the bare `fade-both` (named tail block) ----
#[cfg(test)]
mod striafadeboth_tests {
    use super::*;

    #[test]
    fn striafadeboth_witness_token_sets_and_bare_clears() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:15:0,fade-both:2");
        assert_eq!((errors, face.notes.note.as_deref()), (Vec::<String>::new(), Some("fade-in 2, fade-out 2"))); // STRIACLIPGAINMSG (SR9893): the success line is the note
        let c = face.state.selected().expect("a clip selected");
        assert_eq!((c.fade_in, c.fade_out), (2, 2));
        let errors = drive(&mut face, "fade-both");
        assert_eq!((errors, face.notes.note.as_deref()), (Vec::<String>::new(), Some("fade-in 0, fade-out 0"))); // STRIACLIPGAINMSG (SR9893): the success line is the note
        let c = face.state.selected().expect("a clip selected");
        assert_eq!((c.fade_in, c.fade_out), (0, 0));
        println!("striafadeboth witness: fade-both:2 -> (2, 2), bare -> (0, 0)");
    }
}

// ---- STRIAWITNESSWAITMORE (LEDGER SR9237): served witness and the wait bound tests (named tail block) ----
#[cfg(test)]
mod striawitnesswaitmore_tests {
    use super::*;

    /// STRIAWITNESSWAITMORE M3: a held export under `wait:export:3` gives up after exactly 3 ticks with the named error;
    /// once cancelled, `wait:export:200` joins it with no timeout.
    #[test]
    fn striawitnesswaitmore_bound_names_its_ticks() {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("striawitnesswaitmore-bound");
        let _ = std::fs::remove_dir_all(&dir);
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.export_paused_at(&dir, "png", 3).unwrap();
        let errors = drive(&mut f, "wait:export:3");
        let timeouts: Vec<&String> = errors.iter().filter(|e| e.contains("still running")).collect();
        assert_eq!(timeouts, vec![&"wait:export:3: still running after 3 ticks".to_string()], "{errors:?}");
        assert!(f.busy("export"));
        assert!(f.cancel_export());
        let errors = drive(&mut f, "wait:export:200");
        assert!(!errors.iter().any(|e| e.contains("still running")), "{errors:?}");
        assert!(!f.busy("export"));
        let _ = std::fs::remove_dir_all(&dir);
        println!("striawitnesswaitmore bound: {timeouts:?}");
    }

    /// STRIAWITNESSWAITMORE M3: a bad bound is a bad token (and so is `wait::<n>`); a good bound with nothing running
    /// returns at once with no error.
    #[test]
    fn striawitnesswaitmore_bad_bounds() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        for tok in ["wait:loudness:0", "wait:loudness:x", "wait:loudness:", "wait:loudness:-1", "wait:loudness:+1", "wait:loudness:1:2", "wait:loudness:99999999999", "wait:", "wait::5"] {
            assert_eq!(drive(&mut f, tok), vec![format!("bad token {tok}")], "{tok}");
        }
        let t = std::time::Instant::now();
        assert!(drive(&mut f, "wait:export:5").is_empty());
        assert!(drive(&mut f, "wait:normalize:007").is_empty());
        assert!(t.elapsed() < std::time::Duration::from_secs(1));
    }

    /// STRIAWITNESSWAITMORE M3: a served witness face (`serve_threads`, what `--served` calls) measures normalize on its
    /// own thread (`normalize: measuring`) and `wait:normalize` joins it: no timeout, nothing running, the scan fresh.
    #[test]
    fn striawitnesswaitmore_served_normalize() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.serve_threads();
        assert!(f.scan.thread);
        let errors = drive(&mut f, "at:5:1,normalize,wait:normalize");
        assert!(!errors.iter().any(|e| e == "normalize: measuring") && errors.iter().map(String::as_str).chain(f.notes.note.as_deref()).any(|e| e.starts_with("normalize: ")), "{errors:?} {:?}", f.notes.note); // STRIAFACENOTEJOBS (SR10033): the job line is the note: `measuring` left the errors
        assert!(!errors.iter().any(|e| e.contains("still running")), "{errors:?}");
        assert!(!f.busy("normalize"));
        assert_eq!(scan_json(&f), r#","scan":{"kind":"normalize","stale":false}"#);
        println!("striawitnesswaitmore served: {errors:?} {}", scan_json(&f));
    }
}

// ---- STRIAEXPORTPRESETWITNESS (LEDGER SR9234): the witness's one JSON string escape (named tail block) ----
/// A string's body for a JSON string literal: `\` as `\\`, `"` as `\"`, newline / return / tab as `\n` `\r` `\t`, any
/// other control character as `\u00XX`, everything else as is. The `"presets"` and `"markers"` fields route through it.
/// STRIAWITNESSJSONESCFACE (SR10088): the rule lives in timeline_core (`timeline_core::json_str`, shared with
/// `Timeline::info_json` and `nle marks`); this fn delegates to it.
fn json_str(s: &str) -> String {
    timeline_core::json_str(s)
}

#[cfg(test)]
mod striaexportpresetwitness_tests {
    use super::*;

    fn preset(name: &str, dir: &str) -> timeline_core::ExportPreset {
        timeline_core::ExportPreset { name: name.to_string(), dir: dir.to_string(), fmt: "png".to_string(), audio: "aac:96".to_string(), range: timeline_core::PresetRange::Whole, knob: None }
    }

    /// STRIAEXPORTPRESETWITNESS M3: `export-preset-save:<name>` / `export-preset-drop:<name>` carry the name to the face's
    /// words; save on a fresh face refuses by name; drop through the token removes the preset as ONE undo step.
    #[test]
    fn striaexportpresetwitness_save_drop_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let ms = token(&mut face, "export-preset-save:Daily cut").expect("the save token");
        assert!(matches!(ms.as_slice(), [SMessage::Input { text, .. }] if text == "export-preset save Daily cut"), "{ms:?}");
        let ms = token(&mut face, "export-preset-drop:X").expect("the drop token");
        assert!(matches!(ms.as_slice(), [SMessage::Input { text, .. }] if text == "export-preset drop X"), "{ms:?}");
        assert!(token(&mut face, "export-preset-save:a:b").is_none());
        assert_eq!(drive(&mut face, "export-preset-save:Daily cut"), vec!["export-preset save: nothing finished yet".to_string()]);
        assert!(face.state.save_export_preset(preset("Daily cut", "out")));
        let depth = face.state.undo_depth();
        assert!(drive(&mut face, "export-preset-drop:Daily cut").is_empty());
        assert_eq!(presets_json(&face), "");
        assert_eq!(face.state.undo_depth(), depth + 1);
        println!("striaexportpresetwitness: save / drop tokens through the face words");
    }

    /// STRIAEXPORTPRESETWITNESS M3: a backslash, a quote and a newline are JSON-escaped in the presets and markers fields.
    #[test]
    fn striaexportpresetwitness_json_escape() {
        assert_eq!(json_str("a\\b\"c\n"), r#"a\\b\"c\n"#);
        assert_eq!(json_str("\u{1}"), r#"\u0001"#);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.state.save_export_preset(preset("Take \"1\"", "C:\\out")));
        assert_eq!(presets_json(&face), r#","presets":[{"name":"Take \"1\"","format":"png","audio":"aac:96","range":"all","dir":"C:\\out"}]"#);
        face.state.seek(3);
        assert!(face.state.mark(Some("M \"1\"\\x")).is_ok());
        assert_eq!(markers_json(&face), r#","markers":[{"t":3,"name":"M \"1\"\\x"}]"#);
        println!("striaexportpresetwitness witness: {}", presets_json(&face));
    }
}

// ---- STRIATRANSITIONALLMORE (LEDGER SR9236): the `All Trans` / `No Trans` buttons and their note (named tail block) ----
#[cfg(test)]
mod striatransitionallmore_tests {
    use super::*;

    /// The transport's last three buttons are `transition-all`, `transition-none`, `help`; over the synthetic cut list
    /// (one butted cut, V1 10) Ctrl+A then `transition-all:4` writes the gained note, the bare `transition-none` button
    /// word the lost note, one undo step each, no error.
    #[test]
    fn striatransitionallmore_buttons_and_notes() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["transition-all", "transition-none"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "key:Ctrl+a,transition-all:4");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("transition-all: 1 cut gained a transition"));
        assert_eq!(face.state.undo_depth(), 1);
        let errors = drive(&mut face, "transition-none");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("transition-none: 1 cut lost a transition"));
        assert_eq!((face.state.timeline == tl, face.state.undo_depth()), (true, 2));
        println!("striatransitionallmore: buttons {:?}; notes gained / lost 1", &ids[n - 3..]);
    }
}

// ---- STRIABINSORTMORE (LEDGER SR9240): the witness's binview names the direction and the field (named tail block) ----
#[cfg(test)]
mod striabinsortmore_tests {
    use super::*;

    fn bin_cli() -> Cli {
        Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false }
    }

    /// `bin-sort:name:desc` + `bin-filter:reel:b` (the token joins its rest with ':', the order word splits on it) narrow the
    /// witness's bin to B and name the view `sort: name desc  filter: reel:b`; a repeated `bin-sort:name` turns ascending.
    #[test]
    fn striabinsortmore_binview_names_direction_and_field() {
        let c = bin_cli();
        let (tl, src) = nle_face::synth_fixture();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        let errors = drive(&mut face, "bin-sort:name:desc,bin-filter:reel:b");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(bin_json(&c, &face), r#","bin":[{"reel":"B","dur":"00:00:02:00","kind":"AV"}],"binview":"sort: name desc  filter: reel:b""#);
        drive(&mut face, "bin-filter,bin-sort:name");
        assert_eq!(bin_json(&c, &face), r#","bin":[{"reel":"A","dur":"00:00:02:00","kind":"AV"},{"reel":"B","dur":"00:00:02:00","kind":"AV"}],"binview":"sort: name""#);
        assert_eq!(face.state.undo_depth(), 0, "a view, not an edit");
        println!("striabinsortmore witness: bin-sort:name:desc,bin-filter:reel:b -> bin [B] binview `sort: name desc  filter: reel:b`");
    }
}
// ---- STRIAEXTENDRIPPLE (LEDGER SR9249): `--do extend-in-ripple` / `extend-out-ripple` reach the editor's ripple extend (named tail block) ----
#[cfg(test)]
mod striaextendripple_tests {
    use super::*;

    /// `at:5:0` selects A[13,23)@0; at 15 `extend-out-ripple` grows it to the playhead (src_out 28) and pushes B to 15 and
    /// the second A to 30 in one undo step; `extend-in-ripple` there is refused by name (the playhead is not before it).
    #[test]
    fn striaextendripple_do_extend_out_ripple() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:5:0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selection, Some((0, 0)));
        face.state.seek(15);
        let d0 = face.state.undo_depth();
        let errors = drive(&mut face, "extend-out-ripple");
        assert!(errors.is_empty(), "{errors:?}");
        let cl = &face.state.timeline.tracks[0].clips;
        assert_eq!((cl[0].src_in, cl[0].src_out, cl[0].at, cl[1].at, cl[2].at, face.state.undo_depth()), (13, 28, 0, 15, 30, d0 + 1));
        let tl1 = face.state.timeline.clone();
        assert_eq!(drive(&mut face, "extend-in-ripple"), vec![timeline_core::face::notes::needs_selection_note("extend-in-ripple")]); // STRIANOSEL (SR1338, R136)
        assert_eq!(face.state.timeline, tl1);
        println!("striaextendripple: --do extend-out-ripple at 15 -> A src_out 28, B at 15, A2 at 30");
    }
}
// ---- STRIASTATSMORE (LEDGER SR9252): the witness's "stats" object (named tail block) ----
/// The witness's `"stats"` field, ALWAYS: timeline_core's ONE writer (`Timeline::info_json`, what `nle stats` prints), the
/// frame-rate fallback nle's default 25.
fn stats_json(face: &Face) -> String {
    format!(",\"stats\":{}", face.state.timeline.info_json(25))
}

#[cfg(test)]
mod striastatsmore_tests {
    use super::*;

    /// The field is `,"stats":` + the core's object (two tracks, six clips, end 35 on the fixture), and the `stats` word
    /// leaves it, the undo depth and the dirty flag as they were.
    #[test]
    fn striastatsmore_witness_stats_field() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let j = stats_json(&face);
        assert_eq!(j, format!(",\"stats\":{}", face.state.timeline.info_json(25)));
        assert!(j.starts_with(",\"stats\":{\"tracks\":2,") && j.contains("\"clips\":6,\"end\":35,"), "{j}");
        let d0 = face.state.undo_depth();
        let errors = drive(&mut face, "stats");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((stats_json(&face), face.state.undo_depth(), face.dirty()), (j.clone(), d0, false));
        println!("striastatsmore witness: {j}");
    }
}
// ---- STRIAWITNESSWATCH (LEDGER SR9255): the witness's watch token (named tail block) ----
// `serve`'s 1 s arm runs the idle reel watch through `Face::watch_wake`; the witness had no token that reached that idle
// pass (acting tokens scan through `Face::on`, but a script could not ask for a quiet-input scan). `watch` calls the SAME
// fn once, now, with no sleep; the reload verdict (`Face.note`, `watch: A: reloaded <n> bytes`) goes into the witness's
// message row (`errors`), a refusal through `last_error` as before. Every face is armed at open (`with_reel_paths`), so
// the token needs no `--served`. NLE-WITNESS-WAIT-WATCH BUILT by SR9979; NLE-WITNESS-NOTE-JSON BUILT by SR9268.

/// `watch`: one idle reel-watch pass ([`Face::watch_wake`], what `serve`'s 1 s arm calls); a pass that moved the note to
/// a `watch:` line pushes it to `errors`. Any other token is `None` (so `watchx` stays a bad token).
fn watch_token(face: &mut Face, tok: &str, errors: &mut Vec<String>) -> Option<Vec<SMessage>> {
    if tok != "watch" {
        return None;
    }
    if face.watch_wake() {
        if let Some(n) = face.notes.note.clone().filter(|n| n.starts_with("watch:")) {
            errors.push(n);
        }
    }
    Some(Vec::new())
}

#[cfg(test)]
mod striawitnesswatch_tests {
    use super::*;

    /// A face over reel A's file (`with_reel_paths`, as `main` builds it), the file in a fresh dir beside the test binary.
    fn watched_face(case: &str) -> (std::path::PathBuf, std::path::PathBuf, Face) {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join(case);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pa = dir.join("A.mp4");
        std::fs::write(&pa, stria::nle::synth_source(0, 50, 25)).unwrap();
        let (tl, src) = nle_face::synth_fixture();
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_reel_paths(vec![("A".into(), pa.clone())]);
        (dir, pa, f)
    }

    /// STRIAWITNESSWATCH M3: `watch` over an unchanged reel is quiet; after A's file is rewritten, `watch` reloads it and
    /// its verdict is the one message line; a second `watch` is quiet again.
    #[test]
    fn striawitnesswatch_watch_reloads() {
        let (dir, pa, mut f) = watched_face("striawitnesswatch-reload");
        assert!(drive(&mut f, "watch").is_empty());
        std::fs::write(&pa, stria::nle::synth_source(5000, 60, 25)).unwrap();
        let errors = drive(&mut f, "watch");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("watch: A: reloaded "), "{errors:?}");
        assert!(drive(&mut f, "watch").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        println!("striawitnesswatch reload: {errors:?}");
    }

    /// STRIAWITNESSWATCH M3: with no reel paths `watch` is accepted and quiet; `watchx` and `watch:1` stay bad tokens.
    #[test]
    fn striawitnesswatch_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut f, "watch").is_empty());
        assert_eq!(drive(&mut f, "watchx"), vec!["bad token watchx".to_string()]);
        assert_eq!(drive(&mut f, "watch:1"), vec!["bad token watch:1".to_string()]);
    }

    /// STRIAWITNESSWATCH M3: a served face (`serve_threads`, what `--served` calls) sees the rewrite through `watch`: the
    /// reload, or the note that it reloads after the running job; either line names A.
    #[test]
    fn striawitnesswatch_served_watch() {
        let (dir, pa, mut f) = watched_face("striawitnesswatch-served");
        f.serve_threads();
        std::fs::write(&pa, stria::nle::synth_source(5000, 60, 25)).unwrap();
        let errors = drive(&mut f, "watch");
        assert!(errors.iter().any(|e| e.starts_with("watch: A: ")), "{errors:?}");
        let _ = std::fs::remove_dir_all(&dir);
        println!("striawitnesswatch served: {errors:?}");
    }
}

// ---- STRIASNAPSHOTFACE (LEDGER SR9258): the witness's kept snapshot names and the snapshots button (named tail block) ----
/// The witness's `"snapshots"` field: the kept names oldest first, only while the store is not empty (the default line is
/// unchanged); `\` and `"` in a name escaped.
fn snapshots_json(face: &Face) -> String {
    let names = face.state.snapshot_names();
    if names.is_empty() {
        return String::new();
    }
    let q: Vec<String> = names.iter().map(|n| format!("\"{}\"", json_str(n))).collect(); // STRIAWITNESSJSONESCREST (SR9974): JSON-escaped through the one escape fn (file tail)
    format!(",\"snapshots\":[{}]", q.join(","))
}

#[cfg(test)]
mod striasnapshotface_tests {
    use super::*;

    /// The transport's `snapshots` button sits immediately before help and fires the `snapshots` word; `--do
    /// snapshot:a,snapshot:b,snapshot-drop:a` meets no error and the line carries `"snapshots":["b"]`; `snapshot-restore:b`
    /// meets no error; an empty store carries no field.
    #[test]
    fn striasnapshotface_button_tokens_and_field() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let n = row.len();
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "snapshots")) else { panic!("not a button") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold;  STRIASNAPSHOTPICK (SR9273): snapshot / restore sit between it and help
        assert_eq!((id.as_str(), label.as_str()), ("snapshots", "Snapshots"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "snapshots"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(snapshots_json(&face), "");
        let errors = drive(&mut face, "snapshot:a,snapshot:b,snapshot-drop:a");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(snapshots_json(&face), ",\"snapshots\":[\"b\"]");
        let errors = drive(&mut face, "snapshot-restore:b,snapshots");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("snapshots: b"));
        let errors = drive(&mut face, "snapshot-drop:b");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(snapshots_json(&face), "");
        println!("striasnapshotface witness: button before help; a, b, drop a -> [\"b\"]; drop b -> no field");
    }
}

// ---- STRIASPLITEVERY (LEDGER SR9259): `--do split-every:<ticks>` (named tail block) ----
#[cfg(test)]
mod striasplitevery_tests {
    use super::*;

    /// `--do at:12:0,split-every:4` cuts the clicked B[0,10)@10 into 4 + 4 + 2 with no error, the three pieces selected,
    /// the primary on the head piece; the word is not a VERBS button (the transport is unchanged).
    #[test]
    fn striasplitevery_do_split_every_ticks() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,split-every:4");
        assert!(errors.is_empty(), "{errors:?}");
        let ats: Vec<(i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.at, c.len())).collect();
        assert_eq!(ats, vec![(0, 10), (10, 4), (14, 4), (18, 2), (25, 10)]);
        assert_eq!(face.state.set, vec![(0, 1), (0, 2), (0, 3)]);
        assert_eq!(face.state.selection, Some((0, 1)));
        assert!(!nle_face::VERBS.contains(&"split-every"));
        println!("striasplitevery: track 0 {ats:?}, set {:?}", face.state.set);
    }
}
// ---- STRIAWITNESSNOTE (LEDGER SR9268): the face note on the witness (named tail block) ----
// The face's success line (`Face.note`: a normalize result, a watch reload verdict, a stale clause appended to either)
// reached the JSON only where a token copied it into `errors`. `"note"` carries it whenever one stands at the end of the
// script (an acting input clears it); escaped by `json_str` (STRIAWITNESSESCAPE SR9283, file tail); was owed as:
// NLE-WITNESS-JSON-ESCAPE (one escape fn for every witness text field).

// fold: `note_json` is STRIASNAPNEXT's (SR990, same output), kept ONCE.

#[cfg(test)]
mod striawitnessnote_tests {
    use super::*;

    /// STRIAWITNESSNOTE M3: a fresh face has no note, so no field.
    #[test]
    fn striawitnessnote_absent() {
        let (tl, src) = nle_face::synth_fixture();
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(note_json(&f), "");
    }

    /// STRIAWITNESSNOTE M3: a standing note is the field, its double quotes escaped (`json_str`).
    #[test]
    fn striawitnessnote_quotes() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.notes.note = Some("a \"b\"".into());
        assert_eq!(note_json(&f), r#","note":"a \"b\"""#);
    }

    /// STRIAWITNESSNOTE M3: after reel A's file is rewritten, `watch` leaves its reload verdict in `"note"` (and still
    /// in errors); an acting token after it clears the note and the field.
    #[test]
    fn striawitnessnote_watch() {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("striawitnessnote-watch");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pa = dir.join("A.mp4");
        std::fs::write(&pa, stria::nle::synth_source(0, 50, 25)).unwrap();
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_reel_paths(vec![("A".into(), pa.clone())]);
        assert!(drive(&mut f, "watch").is_empty());
        assert_eq!(note_json(&f), "");
        std::fs::write(&pa, stria::nle::synth_source(5000, 60, 25)).unwrap();
        let errors = drive(&mut f, "watch");
        let j = note_json(&f);
        assert!(j.starts_with(",\"note\":\"watch: A: reloaded "), "{j} {errors:?}");
        assert_eq!(errors.len(), 1, "{errors:?}");
        let errors = drive(&mut f, "at:5:0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(note_json(&f), "");
        let _ = std::fs::remove_dir_all(&dir);
        println!("striawitnessnote watch: {j}");
    }
}

// ---- STRIABINHEADERTOKEN (LEDGER SR9269): the bin:header token and the witness's "header" (named tail block) ----

/// `bin:header`: a click on the bin header's slot (`view::bin_point(0)`), stamped with the bin's Surface number and sent
/// through `Face::on`, so the face's one bin click road (`bin_click` -> `bin_header_click`) takes it. `None` (a bad token)
/// with no bin or while no header shows (`Face::bin_top` is 0).
fn bin_header_token(face: &mut Face) -> Option<Vec<SMessage>> {
    let b = face.bin()?;
    if face.bin_top() == 0 {
        return None;
    }
    let (x, y) = timeline_core::view::bin_point(0);
    face.on(&SMessage::BrowserClick(x, y, b.n));
    Some(Vec::new())
}

/// `,"header":true` with `--bin` while the bin's header takes its slot (`Face::bin_top` > 0); empty otherwise (the line
/// unchanged).
fn bin_header_json(c: &Cli, face: &Face) -> String {
    if c.bin && face.bin_top() > 0 { ",\"header\":true".to_string() } else { String::new() }
}

#[cfg(test)]
mod striabinheadertoken_tests {
    use super::*;

    fn bin_cli() -> Cli {
        Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false }
    }

    fn clips(face: &Face) -> usize {
        face.state.timeline.tracks.iter().map(|t| t.clips.len()).sum()
    }

    /// `bin:header` is a bad token on the default view; once `bin-filter:b` leaves a free slot the header shows, the
    /// witness names `"header":true`, and each `bin:header` cycles the order through the face's click (name, then dur):
    /// no undo step, not dirty, no insert.
    #[test]
    fn striabinheadertoken_header_token_clicks_the_header_slot() {
        let c = bin_cli();
        let (tl, src) = nle_face::synth_fixture();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        let n = clips(&face);
        assert_eq!(drive(&mut face, "bin:header"), vec!["bad token bin:header".to_string()]);
        assert_eq!(bin_header_json(&c, &face), "");
        assert_eq!(face.bin_view().sort, timeline_core::view::BinSort::Doc);
        let errors = drive(&mut face, "bin-filter:b");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.bin_top(), 1, "one row on a two-row bin: the header shows");
        assert_eq!(bin_header_json(&c, &face), ",\"header\":true");
        let errors = drive(&mut face, "bin:header");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.bin_view().header().as_deref(), Some("sort: name  filter: b"));
        let errors = drive(&mut face, "bin:header");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.bin_view().header().as_deref(), Some("sort: dur  filter: b"));
        assert_eq!(face.state.undo_depth(), 0, "a view, not an edit");
        assert!(!face.dirty());
        assert_eq!(clips(&face), n, "the header inserts nothing");
        println!("striabinheadertoken witness: bin-filter:b,bin:header -> binview `sort: name  filter: b` \"header\":true; again -> dur");
    }

    /// While the shown rows fill every slot (`bin-sort:name`, two rows on a two-row bin) no header shows: `bin:header` is
    /// a bad token and the witness names no header; a face without `--bin` refuses it too.
    #[test]
    fn striabinheadertoken_no_header_no_token() {
        let c = bin_cli();
        let (tl, src) = nle_face::synth_fixture();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        let errors = drive(&mut face, "bin-sort:name");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.bin_top(), 0);
        assert_eq!(drive(&mut face, "bin:header"), vec!["bad token bin:header".to_string()]);
        assert_eq!(bin_header_json(&c, &face), "");
        assert_eq!(face.bin_view().header().as_deref(), Some("sort: name"));
        let plain_c = Cli { bin: false, ..bin_cli() };
        let (tl, src) = nle_face::synth_fixture();
        let mut plain = route(&plain_c, Face::new(EditorState::new(tl), src, plain_c.size, PixelOrder::Rgba, false));
        assert_eq!(drive(&mut plain, "bin:header"), vec!["bad token bin:header".to_string()]);
        assert_eq!(bin_header_json(&plain_c, &plain), "");
    }
}

// ---- STRIASPLITCOUNT (LEDGER SR9277): `--do split-count:<n>` (named tail block) ----
#[cfg(test)]
mod striasplitcount_tests {
    use super::*;

    /// `--do at:12:0,split-count:3` cuts the clicked B[0,10)@10 into 4 + 3 + 3 (the remainder tick to the first piece)
    /// with no error, the three pieces selected, the primary on the head piece; not a VERBS button.
    #[test]
    fn striasplitcount_do_split_count() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,split-count:3");
        assert!(errors.is_empty(), "{errors:?}");
        let ats: Vec<(i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.at, c.len())).collect();
        assert_eq!(ats, vec![(0, 10), (10, 4), (14, 3), (17, 3), (25, 10)]);
        assert_eq!(face.state.set, vec![(0, 1), (0, 2), (0, 3)]);
        assert_eq!(face.state.selection, Some((0, 1)));
        assert!(!nle_face::VERBS.contains(&"split-count"));
        println!("striasplitcount: track 0 {ats:?}, set {:?}", face.state.set);
    }
}
// ---- STRIASNAPSHOTPICK (LEDGER SR9273): the bare snapshot / restore buttons and the chord in the witness (named tail block) ----
#[cfg(test)]
mod striasnapshotpick_tests {
    use super::*;

    /// The `snapshot` / `snapshot-restore` buttons sit right before help and fire the bare words; `--do snapshot,snapshot`
    /// keeps `snap-1` then `snap-2`; `key:Ctrl+Shift+R` puts back the newest and the note names it.
    #[test]
    fn striasnapshotpick_buttons_and_chord() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let n = row.len();
        for (b, want) in [(row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "snapshot")).expect("a snapshot button"), ("snapshot", "Snapshot")), (row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "snapshot-restore")).expect("a snapshot-restore button"), ("snapshot-restore", "Restore"))] { // SR9837 (b): found by id / relative order, later arcs' buttons sit between on the fold
            let TetraNode::Button { id, label, action } = b else { panic!("not a button") };
            assert_eq!((id.as_str(), label.as_str()), want);
            let SMessage::Input { target, text } = action else { panic!("not an Input") };
            assert_eq!((target.as_str(), text.as_str()), (SURFACE, want.0));
        }
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "snapshot,snapshot");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(snapshots_json(&face), ",\"snapshots\":[\"snap-1\",\"snap-2\"]");
        assert_eq!(face.message_text().as_deref(), Some("snapshot kept: snap-2"));
        let errors = drive(&mut face, "key:Ctrl+Shift+R");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("snapshot restored: snap-2"));
        println!("striasnapshotpick witness: snapshot x2 -> [snap-1, snap-2]; Ctrl+Shift+R restores snap-2");
    }
}

// ---- STRIAMARKSELECTION (LEDGER SR9272): `--do mark-selection` / `--do mark-clip` and their two buttons (named tail block) ----
#[cfg(test)]
mod striamarkselection_tests {
    use super::*;

    /// The two mark buttons sit right before the help button; `mark-selection` with nothing selected is refused by name and
    /// the marks stay; over V1's first clip and A1's last it marks (0, 35); `mark-clip` at 27 marks V1's clip there
    /// (25, 35) and in the gap at 22 is refused by name.
    #[test]
    fn striamarkselection_do_words_and_buttons() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["mark-selection", "mark-clip", "mark-track"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIAMARKTRACK (SR9353): Mark Track now sits between these and help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "mark-selection");
        assert_eq!(errors, vec!["mark-selection: no such clip".to_string()]);
        assert_eq!(face.state.timeline.marks, (None, None));
        face.state.select_many(&[(0, 0), (1, 2)], false);
        let errors = drive(&mut face, "mark-selection");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.marks, (Some(0), Some(35)));
        let errors = drive(&mut face, "ruler:27,mark-clip");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.marks, (Some(25), Some(35)));
        let errors = drive(&mut face, "ruler:22,mark-clip");
        assert_eq!(errors, vec!["mark-clip: no such clip".to_string()]);
        assert_eq!(face.state.timeline.marks, (Some(25), Some(35)));
        println!("striamarkselection: buttons {:?}; marks {:?}", &ids[n - 3..], face.state.timeline.marks);
    }
}
// ---- STRIAWITNESSESCAPE (LEDGER SR9283): the witness's one JSON string escape (named tail block) ----
// Every free-text field the witness prints (`"errors"`, `"reel"`, `"proxy"`, `"stale_reels"`, `"note"`) swapped `"` for
// `'` inline and passed a backslash or control character raw. They all go through `json_str`, whose name and body are
// the sibling STRIAEXPORTPRESETWITNESS (SR9234) block's byte for byte: the fold keeps ONE copy. Owed:
// NLE-WITNESS-JSON-ESCAPE-VOCAB (the fixed-vocabulary fields: transition kind / ease, export audio, scan kind).

// fold: `json_str` is STRIAEXPORTPRESETWITNESS's (same body), kept ONCE (NOTES).

#[cfg(test)]
mod striawitnessescape_tests {
    use super::*;

    /// STRIAWITNESSESCAPE M3: the named characters, a bare control character, and plain text unchanged.
    #[test]
    fn striawitnessescape_json_str() {
        assert_eq!(json_str("a\\b\"c\n\r\t\u{1}"), r#"a\\b\"c\n\r\t\u0001"#);
        assert_eq!(json_str("B: utp1 64x48"), "B: utp1 64x48");
    }

    /// STRIAWITNESSESCAPE M3: a standing note with a quote, a backslash and a newline is a valid JSON string.
    #[test]
    fn striawitnessescape_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.notes.note = Some("q \"x\" \\ y\nz".into());
        assert_eq!(note_json(&f), r#","note":"q \"x\" \\ y\nz""#);
    }

    /// STRIAWITNESSESCAPE M3: the synth fixture's reel line has nothing to escape, so the field is the line as is.
    #[test]
    fn striawitnessescape_reel_plain() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut f, "at:12:0").is_empty());
        let line = f.reel_line().expect("a selected clip");
        assert_eq!(reel_json(&f), format!(",\"reel\":\"{}\"", line));
    }
}

// ---- STRIAPLAYAROUND (LEDGER SR9278): `--do play-around` and its Around button (named tail block) ----
#[cfg(test)]
mod striaplayaround_tests {
    use super::*;

    /// `--do ruler:20,play-around` names the bound on the note with no error; `tick:100` plays it out and the playhead is
    /// back at 20, stopped; the transport's last two buttons are `play-around`, `help`.
    #[test]
    fn striaplayaround_do_word_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "ruler:20,play-around");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("play-around: 00:00:00:00 .. 00:00:01:10"));
        assert!(face.playing);
        assert!(drive(&mut face, "tick:100").is_empty());
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 20, None));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["play-around", "play-marks", "loop-marks", "help"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR10226: SR9837 (b)'s relative order, later arcs' buttons sit between them on the fold; STRIAPLAYMARKSLOOP (SR9328): Loop Marks sits after these; STRIAPLAYMARKS (SR9313): Play Marks sits between Around and help
        assert_eq!(ids.last().map(String::as_str), Some("help"));
        println!("striaplayaround: buttons {:?}; back at {}", &ids[n - 2..], face.state.playhead);
    }
}

// ---- STRIACLIPSWAPSYNC (LEDGER SR9279): `--do swap-next:sync` swaps the mirroring tracks too (named tail block) ----
#[cfg(test)]
mod striaclipswapsync_tests {
    use super::*;

    /// `--do at:12:0,swap-next:sync` on the fixture (V1 and A1 hold the same clips) swaps the clicked B past the A after
    /// it on BOTH tracks with no error: V1 == A1, B last at 25.
    #[test]
    fn striaclipswapsync_do_swap_next_sync() {
        let (tl, src) = nle_face::synth_fixture();
        let b = tl.tracks[0].clips[1].src;
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,swap-next:sync");
        assert!(errors.is_empty(), "{errors:?}");
        let tracks = &face.state.timeline.tracks;
        assert_eq!(tracks[0].clips, tracks[1].clips, "the audio mirror swapped with the video");
        assert_eq!((tracks[0].clips[2].src, tracks[0].clips[2].at), (b, 25));
        println!("striaclipswapsync: swap-next:sync moved B to 25 on V1 and A1");
    }
}
// ---- STRIAMOVETOPLAYHEAD (LEDGER SR9287): the `Move Here` button and `--do move-here[:end]` (named tail block) ----
#[cfg(test)]
mod striamovetoplayhead_tests {
    use super::*;

    /// The transport's last two buttons are `move-here` and `help`; `--do at:30:0,move-here` leaves the clicked clip
    /// A[23,33) at 30 (its start was 25, the playhead 30) with no error, and `move-here:end` (its end 40) brings it back
    /// to 20, butted to B.
    #[test]
    fn striamovetoplayhead_button_and_do() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["move-here", "clips-up"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIAMOVETRACKS (SR9317): `clips-up` / `clips-down` now sit between move-here and help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:30:0,move-here");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| (c.at, c.end())), Some((30, 40)));
        let errors = drive(&mut face, "move-here:end");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| (c.at, c.end())), Some((20, 30)));
        println!("striamovetoplayhead: buttons {:?}; at:30:0,move-here -> 30; move-here:end -> 20", &ids[n - 2..]);
    }
}

// ---- STRIACLIPDURATION (LEDGER SR9286): `--do duration:<ticks>` (named tail block) ----
#[cfg(test)]
mod striaclipduration_tests {
    use super::*;

    /// `--do at:12:0,duration:15` makes the clicked B[0,10)@10 15 ticks long (it now butts A at 25) with no error;
    /// `duration:16` runs into A and is refused by name, the timeline unchanged.
    #[test]
    fn striaclipduration_do_duration() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,duration:15");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| (c.src_out, c.end())), Some((15, 25)));
        let before = face.state.timeline.clone();
        let errors = drive(&mut face, "duration:16");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("clips overlap"), "{errors:?}");
        assert_eq!(face.state.timeline, before);
        println!("striaclipduration: duration:16 -> {errors:?}");
    }
}
// ---- STRIAWITNESSTIMELINE (LEDGER SR9292): the witness's timeline object (named tail block) ----
// A script checking an edit had to parse the EDL. `--clips` adds `"timeline"` (the entry's `"tracks"` is already the
// track count): each track's kind and its clips' reel (through `json_str`), `at`, `in`, `out`, and only the extras the
// clip carries off their default (`gain` centi-dB, `fade_in`, `fade_out`). Without the switch the line is unchanged.
// Owed: NLE-WITNESS-TIMELINE-TRANSITIONS (transitions / audio crossfades / marks), NLE-WITNESS-TIMELINE-SIBLINGS (the
// fields sibling arcs add print their non-default extra here: BUILT by SR9995, clip_siblings_json, file tail).

/// The witness's `"timeline"` field, only with `on` (`--clips`): every track's kind and clips, in model order.
fn clips_json(on: bool, face: &Face) -> String {
    if !on {
        return String::new();
    }
    let tl = &face.state.timeline;
    let clip = |c: &timeline_core::Clip| {
        let reel = tl.source(c.src).map(|s| json_str(&s.reel)).unwrap_or_default();
        let mut o = format!("{{\"reel\":\"{reel}\",\"at\":{},\"in\":{},\"out\":{}", c.at, c.src_in, c.src_out);
        if c.gain_cdb != 0 {
            o.push_str(&format!(",\"gain\":{}", c.gain_cdb));
        }
        if c.fade_in != 0 {
            o.push_str(&format!(",\"fade_in\":{}", c.fade_in));
        }
        if c.fade_out != 0 {
            o.push_str(&format!(",\"fade_out\":{}", c.fade_out));
        }
        o.push_str(&clip_siblings_json(c)); // STRIAWITNESSTIMELINESIBLINGS (SR9995): the sibling arcs' clip fields off their default (file tail)
        o.push('}');
        o
    };
    let tracks: Vec<String> = tl
        .tracks
        .iter()
        .map(|t| {
            let kind = if t.kind == timeline_core::Kind::Video { "V" } else { "A" };
            let clips: Vec<String> = t.clips.iter().map(&clip).collect();
            let flags = track_flags_json(t); // STRIAWITNESSTIMELINETRACKFLAGS (SR9998): the track's flags off their default (file tail)
            format!("{{\"kind\":\"{kind}\",\"clips\":[{}]{}{flags}}}", clips.join(","), transitions_json(t)) // STRIAWITNESSJOINS (SR9304): the track's joins (file tail)
        })
        .collect();
    let sources = timeline_sources_json(tl); // STRIAWITNESSTIMELINESOURCES (SR10023): the sources off their default (file tail)
    format!(",\"timeline\":[{}]{}{sources}", tracks.join(","), xfades_marks_json(face)) // STRIAWITNESSJOINS (SR9304): the crossfades and marks (file tail); STRIAWITNESSTIMELINESOURCES (SR10023): then the sources (file tail)
}

#[cfg(test)]
mod striawitnesstimeline_tests {
    use super::*;

    const FIXTURE_TRACK: &str = r#"[{"reel":"A","at":0,"in":13,"out":23},{"reel":"B","at":10,"in":0,"out":10},{"reel":"A","at":25,"in":23,"out":33}]"#;

    fn fixture_line() -> String {
        let t = FIXTURE_TRACK;
        format!(r#","timeline":[{{"kind":"V","clips":{t}}},{{"kind":"A","clips":{t}}}]"#)
    }

    /// STRIAWITNESSTIMELINE M3: without the switch the field is absent.
    #[test]
    fn striawitnesstimeline_off() {
        let (tl, src) = nle_face::synth_fixture();
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(clips_json(false, &f), "");
    }

    /// STRIAWITNESSTIMELINE M3: the untouched fixture, both tracks, four fields per clip and no extras.
    #[test]
    fn striawitnesstimeline_fixture() {
        let (tl, src) = nle_face::synth_fixture();
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(clips_json(true, &f), fixture_line());
    }

    /// STRIAWITNESSTIMELINE M3: a split at tick 12 on V1 cuts B in two there (A1 untouched); an undo restores the fixture.
    #[test]
    fn striawitnesstimeline_split_undo() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "at:12:0,split");
        assert!(errors.is_empty(), "{errors:?}");
        let v = r#"[{"reel":"A","at":0,"in":13,"out":23},{"reel":"B","at":10,"in":0,"out":2},{"reel":"B","at":12,"in":2,"out":10},{"reel":"A","at":25,"in":23,"out":33}]"#;
        let a = FIXTURE_TRACK;
        let want = format!(r#","timeline":[{{"kind":"V","clips":{v}}},{{"kind":"A","clips":{a}}}]"#);
        assert_eq!(clips_json(true, &f), want);
        let errors = drive(&mut f, "undo");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(clips_json(true, &f), fixture_line());
    }

    /// STRIAWITNESSTIMELINE M3: a clip off its default gain / fades prints those extras after `"out"`, in that order.
    #[test]
    fn striawitnesstimeline_extras() {
        let (mut tl, src) = nle_face::synth_fixture();
        tl.tracks[1].clips[0] = tl.tracks[1].clips[0].gained(-600).faded(5, 3);
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let j = clips_json(true, &f);
        assert!(j.contains(r#"{"kind":"A","clips":[{"reel":"A","at":0,"in":13,"out":23,"gain":-600,"fade_in":5,"fade_out":3},{"reel":"B""#), "{j}");
    }
}
// ---- STRIAPLAYAROUNDMORE (LEDGER SR9294): `--do play-around:<n>` and `key:Alt+a` (named tail block) ----
#[cfg(test)]
mod striaplayaroundmore_tests {
    use super::*;

    /// `play-around:3` reaches the word with its length (the 25 fps fixture clamps both ends, so the note reads as at 2 s);
    /// `play-around:0` is refused by name; `key:Alt+a` fires the bare word.
    #[test]
    fn striaplayaroundmore_do_length_and_key() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "ruler:20,play-around:3");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("play-around: 00:00:00:00 .. 00:00:01:10"));
        assert_eq!(face.around(), Some((35, 20)));
        let errors = drive(&mut face, "play-around:0");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("play-around: 0 is not 0.1 to 30 seconds (tenths at most)"), "{errors:?}"); // SR9837 (b): the refusal text SR9426 rewrote; was: "is not whole seconds 1 to 30"
        assert!(drive(&mut face, "tick:100").is_empty());
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 20, None));
        assert!(drive(&mut face, "key:Alt+a").is_empty());
        assert!(face.playing && face.around().is_some());
        println!("striaplayaroundmore: play-around:3 / :0 refused / key:Alt+a plays, bound {:?}", face.around());
    }
}

// ---- STRIAGAPWORDS (LEDGER SR9289): `--do gap-next,gap-select,gap-close` (named tail block) ----
#[cfg(test)]
mod striagapwords_tests {
    use super::*;

    /// The synth fixture's V1 gap 20..25: the three tokens step there, mark it and close it with no error; the third V1
    /// clip then starts at 20.
    #[test]
    fn striagapwords_do_gap_words() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "gap-next,gap-select,gap-close");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.playhead, face.marks()), (20, (Some(20), Some(25))));
        assert_eq!((face.state.timeline.tracks[0].clips[2].at, face.state.undo_depth()), (20, 2));
        let errors = drive(&mut face, "gap-prev");
        assert_eq!(errors, vec![format!("gap-prev: {}", timeline_core::EditError::Gap)]);
        println!("striagapwords: --do gap-next,gap-select,gap-close");
    }
}

// ---- STRIATRACKHEIGHT (LEDGER SR9290): the row height buttons and the witness's `"rows"` field (named tail block) ----
/// The witness's `"rows"` field (the face's row height in px), only off the default (the default line is unchanged).
fn rows_json(face: &Face) -> String {
    if face.row_h() == nle_face::ROW_H { String::new() } else { format!(",\"rows\":{}", face.row_h()) }
}

#[cfg(test)]
mod striatrackheight_tests {
    use super::*;

    /// The three rows buttons sit right before help and fire their VERBS words; `--do rows+` gives `"rows":64`, `rows0`
    /// takes the field away again with no error.
    #[test]
    fn striatrackheight_buttons_and_witness() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert_eq!(ids.iter().position(|i| i == "rows-").map(|k| &ids[k..k + 3]), Some(&["rows-".to_string(), "rows+".to_string(), "rows0".to_string()][..])); assert_eq!(ids[n - 1], "help"); // STRIATRACKHEIGHTSCROLL (SR9356): found by position (the scroll buttons now sit before help)
        assert_eq!(rows_json(&face), "");
        let errors = drive(&mut face, "rows+");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(rows_json(&face), ",\"rows\":64");
        let errors = drive(&mut face, "rows-,rows-");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(rows_json(&face), ",\"rows\":24");
        let errors = drive(&mut face, "rows0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((rows_json(&face), face.state.undo_depth(), face.dirty()), (String::new(), 0, false));
        println!("striatrackheight: buttons {:?}", &ids[n - 4..]);
    }
}
// ---- STRIAREPLACELINKED (LEDGER SR9298): `--do replace:all` is the face's word `replace all` (named tail block) ----

#[cfg(test)]
mod striareplacelinked_tests {
    use super::*;
    use timeline_core::SourceId;

    /// `--do at:5:0,source:B,replace:all` selects V1's clip 0 (A 13..23 at 0), loads B at its tick 0 and replaces that
    /// clip AND its A1 mirror: both B 0..10 at 0, no error, ONE undo step.
    #[test]
    fn striareplacelinked_witness_replace_all() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:5:0,source:B,replace:all");
        assert!(errors.is_empty(), "{errors:?}");
        for t in 0..2 {
            let c = face.state.timeline.tracks[t].clips[0];
            assert_eq!((c.src, c.src_in, c.src_out, c.at), (SourceId(1), 0, 10, 0), "track {t}");
        }
        assert_eq!(face.state.undo_depth(), 1);
        println!("striareplacelinked witness: --split --do at:5:0,source:B,replace:all -> V1 and A1 clip 0 = B 0..10 at 0");
    }
}

// ---- STRIASELECTTRANSITIONS (LEDGER SR9291): the transition step buttons and `--do transition-next` (named tail block) ----
#[cfg(test)]
mod striaselecttransitions_tests {
    use super::*;

    /// The transport's two transition step buttons sit right before help; `--do transition-next` on a fixture with a
    /// dissolve at 10 selects it with no error, the playhead at 10, and the note names it.
    #[test]
    fn striaselecttransitions_buttons_and_do_next() {
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["transition-prev", "transition-next", "transitions"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIATRANSITIONSTEPMORE (SR9310): the `transitions` button now sits between these and help
        let errors = drive(&mut face, "transition-next");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.transition, face.state.playhead), (Some((0, 0)), 10));
        assert_eq!(face.message_text().as_deref(), Some("transition: D 00:00:00:05 (5 ticks) on V1"));
        assert!(!face.dirty());
        println!("striaselecttransitions: buttons {:?}", &ids[n - 3..]);
    }
}

// ---- STRIASELECTSHORT (LEDGER SR9296): `--do select-short:<ticks>` / `select-gaps-short:<ticks>` (named tail block) ----
#[cfg(test)]
mod striaselectshort_tests {
    use super::*;

    /// On the synth fixture (V1 and A1 each A[13,23)@0, B[0,10)@10, A[23,33)@25: three 10-tick clips, the gap 20..25),
    /// `select-short:11` selects all six clips with no error and no undo step; `select-gaps-short:6` moves the playhead to
    /// 20 and names the gap; `select-short:10` is a named refusal.
    #[test]
    fn striaselectshort_witness_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let d0 = face.state.undo_depth();
        let errors = drive(&mut face, "select-short:11");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.set.len(), face.state.undo_depth()), (6, d0));
        assert_eq!(face.message_text().as_deref(), Some("select-short: 6 clips shorter than 11"));
        let errors = drive(&mut face, "select-gaps-short:6");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 20);
        assert_eq!(face.message_text().as_deref(), Some("select-gaps-short: 5-tick gap at 20 on V1"));
        let errors = drive(&mut face, "select-short:10");
        assert_eq!(errors, vec![format!("select-short: {}", timeline_core::EditError::NoShort)]);
        println!("striaselectshort: witness select-short:11 -> 6 picks, select-gaps-short:6 -> 20");
    }
}

// ---- STRIAWITNESSJOINS (LEDGER SR9304): the witness's joins and marks (named tail block) ----
// The parent's `"timeline"` object (SR9292) carried clips only. Under the same `--clips` switch each track object gains
// `"transitions"` (only when the track has any: at / kind as the EDL word / dur, plus only the non-default ease /
// from_black / to_black), and the top level gains `"xfades"` (the explicit audio crossfades, only when any) and
// `"marks"` (only the set sides, absent when neither). Without the switch the line is unchanged.
// Owed: NLE-WITNESS-TIMELINE-WANT (a fitted transition's asked length).

/// A track's `"transitions"` field inside its timeline object; empty when the track has none.
fn transitions_json(t: &timeline_core::Track) -> String {
    if t.transitions.is_empty() {
        return String::new();
    }
    let xs: Vec<String> = t
        .transitions
        .iter()
        .map(|x| {
            let kind = json_str(&transition_kind_word(x.kind)); // STRIAWITNESSJSONESCAPEVOCAB (SR9978): through the one escape fn (file tail); STRIAWITNESSKIND (SR9315): the one kind word (file tail)
            let mut o = format!("{{\"at\":{},\"kind\":\"{kind}\",\"dur\":{}{}", x.at, x.dur, want_json(x)); // STRIAWITNESSKIND (SR9315): a fit's ask (file tail)
            if x.ease != timeline_core::Ease::Linear {
                o.push_str(&format!(",\"ease\":\"{}\"", json_str(x.ease.name()))); // STRIAWITNESSJSONESCAPEVOCAB (SR9978): through the one escape fn (file tail)
            }
            if x.from_black {
                o.push_str(",\"from_black\":true");
            }
            if x.to_black {
                o.push_str(",\"to_black\":true");
            }
            o.push('}');
            o
        })
        .collect();
    format!(",\"transitions\":[{}]", xs.join(","))
}

/// The timeline object's top-level `"xfades"` (only when any) and `"marks"` (only the set sides; absent when neither).
fn xfades_marks_json(face: &Face) -> String {
    let mut o = String::new();
    let xf = &face.state.timeline.audio_xfades;
    if !xf.is_empty() {
        let xs: Vec<String> = xf
            .iter()
            .map(|x| {
                let curve = if x.curve == timeline_core::Curve::EqualPower { "equal" } else { "linear" };
                format!("{{\"track\":{},\"at\":{},\"dur\":{},\"curve\":\"{}\"}}", x.track, x.at, x.dur, json_str(curve)) // STRIAWITNESSJSONESCAPEVOCAB (SR9978): through the one escape fn (file tail)
            })
            .collect();
        o.push_str(&format!(",\"xfades\":[{}]", xs.join(",")));
    }
    let (a, b) = face.marks();
    let sides: Vec<String> = [("in", a), ("out", b)].into_iter().filter_map(|(k, v)| v.map(|v| format!("\"{k}\":{v}"))).collect();
    if !sides.is_empty() {
        o.push_str(&format!(",\"marks\":{{{}}}", sides.join(",")));
    }
    o
}

#[cfg(test)]
mod striawitnessjoins_tests {
    use super::*;
    use timeline_core::{Curve, Ease, TransitionKind, WipeDir};

    const TRACK: &str = r#"[{"reel":"A","at":0,"in":13,"out":23},{"reel":"B","at":10,"in":0,"out":10},{"reel":"A","at":25,"in":23,"out":33}]"#;

    /// STRIAWITNESSJOINS M3: without the switch the field is absent, joins and marks or not.
    #[test]
    fn striawitnessjoins_off() {
        let (tl, src) = nle_face::synth_fixture();
        let mut tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).expect("dissolve");
        tl.marks = (Some(5), Some(30));
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(clips_json(false, &f), "");
    }

    /// STRIAWITNESSJOINS M3: a dissolve on V1 lands in V1's object only; both marks print; no crossfade, no key.
    #[test]
    fn striawitnessjoins_dissolve_marks() {
        let (tl, src) = nle_face::synth_fixture();
        let mut tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).expect("dissolve");
        tl.marks = (Some(5), Some(30));
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let t = TRACK;
        let want = format!(
            r#","timeline":[{{"kind":"V","clips":{t},"transitions":[{{"at":10,"kind":"D","dur":4}}]}},{{"kind":"A","clips":{t}}}],"marks":{{"in":5,"out":30}}"#
        );
        assert_eq!(clips_json(true, &f), want);
    }

    /// STRIAWITNESSJOINS M3: a from-black dissolve and an eased wipe (in tick order), an equal-power audio crossfade,
    /// and only the out mark.
    #[test]
    fn striawitnessjoins_extras() {
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.add_transition_from_black(0, 0, TransitionKind::Dissolve, 3).expect("from black");
        let mut tl = tl.add_transition(0, 10, TransitionKind::Wipe(WipeDir::LeftToRight), 4).expect("wipe");
        let w = tl.tracks[0].transitions.iter_mut().find(|x| x.at == 10).expect("the wipe");
        w.ease = Ease::InOut;
        let mut tl = tl.add_audio_xfade(1, 10, 4, Curve::EqualPower).expect("xfade");
        tl.marks = (None, Some(30));
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let j = clips_json(true, &f);
        assert!(j.contains(r#","transitions":[{"at":0,"kind":"D","dur":3,"from_black":true},{"at":10,"kind":"W001","dur":4,"ease":"inout"}]}"#), "{j}");
        assert!(j.ends_with(r#"}],"xfades":[{"track":1,"at":10,"dur":4,"curve":"equal"}],"marks":{"out":30}"#), "{j}");
    }
}

// ---- STRIADURATIONFACE (LEDGER SR9302): `--do duration:<ticks>:ripple` and the step buttons (named tail block) ----
#[cfg(test)]
mod striadurationface_tests {
    use super::*;

    /// `--do at:12:0,duration:15:ripple` makes the clicked B[0,10)@10 15 ticks long and A[23,33)@25 follows to 30, with
    /// no error and the note naming the length; `duration-` then shortens it to 14.
    #[test]
    fn striadurationface_do_duration_ripple() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,duration:15:ripple");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| (c.src_out, c.end())), Some((15, 25)));
        assert_eq!(face.state.timeline.tracks[0].clips[2].at, 30, "the ripple moves A");
        assert_eq!(face.message_text().as_deref(), Some("duration: 15 (00:00:00:15)"));
        let errors = drive(&mut face, "duration-");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| c.len()), Some(14));
        println!("striadurationface: duration:15:ripple then duration- -> {:?}", face.message_text());
    }
}

// ---- STRIAALIGNCLIPS (LEDGER SR9306): the two align buttons and `--do align-start` (named tail block) ----
#[cfg(test)]
mod striaalignclips_tests {
    use super::*;

    /// The transport's last three buttons are `align-start`, `align-end`, `help`; `--do align-start` with nothing selected
    /// is refused by name on the message row (one error naming the word).
    #[test]
    fn striaalignclips_buttons_and_do() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["align-start", "align-end", "align-here", "align-end-here", "butt", "fill-gaps", "fill-gaps-before"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIACLIPSBUTT (SR9386): `butt` before help; STRIAALIGNENDHERE (SR9348): `align-end-here` before help; STRIAALIGNMORE (SR9325): `align-here` sits between these and help; STRIAFILLGAPSALL (SR9420): fill-gaps sits between fill-gap-before and help; STRIAFILLGAPSBEFORE (SR9446): fill-gaps-before sits before help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "align-start");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("align-start"), "{errors:?}");
        println!("striaalignclips: buttons {:?}; align-start -> {errors:?}", &ids[n - 3..]);
    }
}

// ---- STRIAGOTOEDIT (LEDGER SR9305): `--do goto-edit` and its button (named tail block) ----
#[cfg(test)]
mod striagotoedit_tests {
    use super::*;

    /// The `Go Edit` button sits right before the help button and fires `goto-edit`; `--do at:16:0,split,prev,goto-edit` (a
    /// step back after the split) lands on 16 and the note names it.
    #[test]
    fn striagotoedit_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        let n = ids.iter().position(|i| i == "goto-edit").map_or(n, |i| i + 1); assert_eq!(&ids[n - 1..n], &["goto-edit".to_string()]); assert_eq!(ids.last().map(String::as_str), Some("help")); // STRIAGOTOREDO (SR9326): anchored on the goto-edit button (Go Redo now sits between it and help)
        let errors = drive(&mut face, "at:16:0,split,prev,goto-edit");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 16);
        assert_eq!(face.message_text().as_deref(), Some("goto-edit: 00:00:00:16 (tick 16)"));
        println!("striagotoedit: buttons {:?}", &ids[n - 2..]);
    }
}
// ---- STRIAWITNESSKIND (LEDGER SR9315): the witness's one kind word and a fit's ask (named tail block) ----
// The joins field (SR9304) spells a transition's kind through ONE fn, the EDL word D / Wnnn, and carries `"want"` (the
// length a trim's fit is below) under the EDL writer's own predicate (edl.rs `want_line`: `want != dur`), so the key is
// present exactly when the EDL carries `* UNA WANT`. NLE-WITNESS-KIND-WORD-SELECTED BUILT by SR9883 (`transition_json`
// reads `edl::kind_code`); owed NLE-WITNESS-TRANSITION-WANT (the selected field does not print `want`).

/// The EDL kind word of a transition: `D` for a dissolve, `Wnnn` for a wipe (its SMPTE code), through `edl::kind_code`.
fn transition_kind_word(k: timeline_core::TransitionKind) -> String {
    edl::kind_code(k) // STRIATRANSKINDWORDSWAP (SR9883): the one kind code (file tail)
}

/// A join's `"want"` field: the asked length while a trim's fit holds `dur` below it; empty otherwise.
fn want_json(x: &timeline_core::Transition) -> String {
    match x.want.filter(|&w| w != x.dur) {
        Some(w) => format!(",\"want\":{w}"),
        None => String::new(),
    }
}

#[cfg(test)]
mod striawitnesskind_tests {
    use super::*;
    use timeline_core::{TransitionKind, WipeDir};

    /// STRIAWITNESSKIND M3: the one kind word.
    #[test]
    fn striawitnesskind_word() {
        assert_eq!(transition_kind_word(TransitionKind::Dissolve), "D");
        assert_eq!(transition_kind_word(TransitionKind::Wipe(WipeDir::LeftToRight)), "W001");
    }

    /// STRIAWITNESSKIND M3: a dissolve a trim fitted below its ask carries `"want"`; grown back to the ask it does not.
    #[test]
    fn striawitnesskind_want() {
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 9).expect("dissolve");
        let fit = tl.trim_out(0, 1, 5).expect("trim");
        let x = fit.tracks[0].transitions[0];
        assert_eq!((x.dur, x.want), (5, Some(9)));
        let back = fit.trim_out(0, 1, 10).expect("trim back");
        let f = Face::new(EditorState::new(fit), src, (320, 160), PixelOrder::Rgba, false);
        let j = clips_json(true, &f);
        assert!(j.contains(r#","transitions":[{"at":10,"kind":"D","dur":5,"want":9}]"#), "{j}");
        let (_, src) = nle_face::synth_fixture();
        let f = Face::new(EditorState::new(back), src, (320, 160), PixelOrder::Rgba, false);
        let j = clips_json(true, &f);
        assert!(j.contains(r#","transitions":[{"at":10,"kind":"D","dur":9}]"#), "{j}");
        assert!(!j.contains("\"want\""), "{j}");
    }
}
// ---- STRIAPLAYMARKS (LEDGER SR9313): `--do play-marks` and its Play Marks button (named tail block) ----
#[cfg(test)]
mod striaplaymarks_tests {
    use super::*;
    /// With the marks 5..15 set, `--do ruler:30,play-marks` names the range on the note with no error; `tick:100` plays it
    /// out and the playhead stands at the out mark, stopped; the transport's last two buttons are `play-marks`, `help`.
    #[test]
    fn striaplaymarks_do_word_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(face.state.set_marks((Some(5), Some(15))), Ok(()));
        let errors = drive(&mut face, "ruler:30,play-marks");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("play-marks: 00:00:00:05 .. 00:00:00:15"));
        assert!(face.playing);
        assert!(drive(&mut face, "tick:100").is_empty());
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 15, None));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["play-marks", "loop-marks"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIAPLAYMARKSLOOP (SR9328): Loop Marks sits between Play Marks and help
        println!("striaplaymarks: buttons {:?}; stopped at {}", &ids[n - 2..], face.state.playhead);
    }
}
// ---- STRIAGAPWORDSKEYS (LEDGER SR9307): the four gap buttons (named tail block) ----
#[cfg(test)]
mod striagapwordskeys_tests {
    use super::*;

    /// The transport's last five buttons are the four gap words then help, each firing its VERBS word; the `Gap >`
    /// button's message steps the synth fixture's V1 to its gap 20..25 and the note names the span as timecode.
    #[test]
    fn striagapwordskeys_gap_buttons() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert!(ids.windows(8).any(|w| w == ["gap-prev", "gap-next", "gap-select", "gap-close", "gap-close-all", "gap-close-tracks", "gap-close-sync", "gaps"]) && ids.last().map(String::as_str) == Some("help"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.on(&SMessage::Input { target: SURFACE.into(), text: "gap-next".into() }));
        assert_eq!((face.notes.error.take(), face.state.playhead), (None, 20));
        assert_eq!(face.message_text().as_deref(), Some("gap-next: gap 00:00:00:20 - 00:00:01:00"));
        println!("striagapwordskeys: buttons {:?}", &ids[n - 5..]);
    }
}

// ---- STRIAUNDOCOUNT (LEDGER SR9311): the undo / redo tokens name the depths or refuse by name (named tail block) ----
#[cfg(test)]
mod striaundocount_tests {
    use super::*;

    /// `--do undo` on a fresh face is refused by name; `--do at:12:0,split,undo` has no error and the note names both
    /// depths (the witness's `"redo"` field reads `redo_depth`); a second `redo` past the stack is refused by name.
    #[test]
    fn striaundocount_witness_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "undo"), vec!["undo: nothing to undo".to_string()]);
        let errors = drive(&mut face, "at:12:0,split,undo");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("undo: 0 back, 1 forward; duration: 10 (00:00:00:10)")); // SR10228: the undo gives B back its length 10, so SR9818's length line follows the depths
        assert_eq!((face.state.undo_depth(), face.state.redo_depth()), (0, 1));
        let errors = drive(&mut face, "redo");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("redo: 1 back, 0 forward; duration: 8 (00:00:00:08)")); // SR10228: the redo splits B again and the selected right half is 8 long
        assert_eq!(drive(&mut face, "redo"), vec!["redo: nothing to redo".to_string()]);
        println!("striaundocount: witness undo / redo tokens");
    }
}

// ---- STRIASOURCEUSED (LEDGER SR9316): `--do used` / `used:all` and the Used button (named tail block) ----
#[cfg(test)]
mod striasourceused_tests {
    use super::*;
    /// `--do at:5:0,used:all` selects the four A clips (V and A tracks) with no error and the note counts them; `used`
    /// then narrows to the two that overlap A 13..23; the transport's button before help is `used`.
    #[test]
    fn striasourceused_do_used_all() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:5:0,used:all");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("used all: 4 clips of A"));
        assert_eq!((face.state.selection, face.state.set.len()), (Some((0, 0)), 4));
        let errors = drive(&mut face, "used");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("used: 2 clips of A overlap 13..23"));
        assert_eq!(face.state.set, vec![(0, 0), (1, 0)]);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        assert!(ids.iter().position(|x| x == "used").is_some_and(|i| ids[i + 1] == "unused" && i + 1 < ids.len() - 1)); // STRIASOURCELIST (SR9486): anchored on its own first word, so a later word before help does not flip it; STRIASOURCESINFO (SR9441): `sources-info` sits before help too; STRIASOURCEUSEDNEXT (SR9387): `used-prev` `used-next` sit before help too; STRIASOURCEPURGE (SR9350): `purge-unused` sits before help too; STRIASOURCEUNUSED (SR9334): `unused` sits between it and help
        println!("striasourceused: used:all then used -> {:?}", face.state.set);
    }
}
// ---- STRIATRANSITIONSTEPMORE (LEDGER SR9310): the `transitions` button and `--do transitions` (named tail block) ----
#[cfg(test)]
mod striatransitionstepmore_tests {
    use super::*;

    /// The transport's `transitions` button sits right before help, after the two step buttons; `--do transitions` on a
    /// fixture with a dissolve at 10 writes the count note with no error, selects nothing and does not dirty.
    #[test]
    fn striatransitionstepmore_button_and_do_transitions() {
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["transition-prev", "transition-next", "transitions"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIATRANSITIONEDGEKEYS (SR9335): the two edge buttons now sit between these and help
        let errors = drive(&mut face, "transitions");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("transitions: 1 (1 D)"));
        assert_eq!(face.state.transition, None);
        assert!(!face.dirty());
        println!("striatransitionstepmore: buttons {:?}", &ids[n - 4..]);
    }
}

// ---- STRIAMARKSNUDGE (LEDGER SR9312): `--do in-` ... and the five marks buttons (named tail block) ----
#[cfg(test)]
mod striamarksnudge_tests {
    use super::*;

    /// `--do at:12:0,in,in-` sets the in mark at 12 then steps it to 11 with no error, the note naming the marks as
    /// timecode; the five marks buttons sit right before the help button and fire their VERBS words.
    #[test]
    fn striamarksnudge_do_and_buttons() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,in,in-");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.marks, (Some(11), None));
        assert_eq!(face.message_text().as_deref(), Some("marks: 00:00:00:11 .. unset"));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["in-", "in+", "out-", "out+", "marks-here", "in--"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIAMARKSINFO (SR9425): one more button before help; STRIAMARKSGOTO (SR9388): two more buttons before help; STRIAMARKSALL (SR9352): one more button before help; STRIAMARKSNUDGETEN (SR9338): the four ten-frame buttons now sit between these and help
        println!("striamarksnudge: buttons {:?}; in- -> {:?}", &ids[n - 14..n - 9], face.message_text()); // STRIAMARKSINFO (SR9425): re-anchored; STRIAMARKSGOTO (SR9388): re-anchored; STRIAMARKSALL (SR9352): re-anchored; STRIAMARKSNUDGETEN (SR9338): re-anchored
    }
}
// ---- STRIAMOVETRACKS (LEDGER SR9317): the `Clips Up` / `Clips Down` buttons (named tail block) ----
#[cfg(test)]
mod striamovetracks_tests {
    use super::*;

    /// The transport's last three buttons are `clips-up`, `clips-down`, `help`; on the fixture (V1 and A1 only) the
    /// clicked V1 clip has no video track above or below it, so `--do at:12:0,clips-up` names `NoTrack` and moves nothing.
    #[test]
    fn striamovetracks_buttons_and_do() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["clips-up", "clips-down"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,clips-up");
        assert_eq!(errors, vec![format!("clips-up: {}", timeline_core::EditError::NoTrack)]);
        assert_eq!(face.state.timeline, tl);
        println!("striamovetracks: buttons {:?}; at:12:0,clips-up -> {errors:?}", &ids[n - 3..]);
    }
}
// ---- STRIAPASTEHERE (LEDGER SR9318): the `Copy Here` button and `--do copy-here[:insert]` (named tail block) ----

#[cfg(test)]
mod striapastehere_tests {
    use super::*;

    /// `--do at:12:0` selects B (V1, 0..10 at 10); with the playhead at 30 `copy-here` lays its copy there (A 23..33
    /// at 25 carved to 25..30), no error, ONE undo step; `copy-here:insert` is the word `copy-here insert`; the button
    /// sits between `dup-ripple` and `help`.
    #[test]
    fn striapastehere_witness_copy_here_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0").is_empty());
        face.state.seek(30);
        let errors = drive(&mut face, "copy-here");
        assert!(errors.is_empty(), "{errors:?}");
        let v1: Vec<(i64, i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.src_in, c.src_out, c.at)).collect();
        assert_eq!(v1, vec![(13, 23, 0), (0, 10, 10), (23, 28, 25), (0, 10, 30)]);
        assert_eq!(face.state.timeline.tracks[1], tl0.tracks[1]);
        assert_eq!((face.state.undo_depth(), face.state.selection), (1, Some((0, 3))));
        let msgs = token(&mut face, "copy-here:insert").expect("copy-here:insert is a token");
        assert!(matches!(msgs.as_slice(), [SMessage::Input { text, .. }] if text == "copy-here insert"));
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let words: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { action: SMessage::Input { text, .. }, .. } => Some(text.clone()), _ => None }).collect();
        let p = words.iter().position(|w| w == "copy-here").expect("copy-here button");
        assert_eq!(words[p - 1].as_str(), "dup-ripple"); assert_eq!(words.last().map(String::as_str), Some("help")); // SR9837 (b): found by id / relative order, later arcs' buttons sit between on the fold; was: words[p + 1] == "help"
        println!("striapastehere witness: V1 {v1:?}");
    }
}

// ---- STRIAGOTOREDO (LEDGER SR9326): `--do goto-redo` and its button (named tail block) ----
#[cfg(test)]
mod striagotoredo_tests {
    use super::*;

    /// The `Go Redo` button sits right before the help button and fires `goto-redo`; `--do at:16:0,split,prev,undo,goto-redo`
    /// (a step back after the split, then the split undone) lands on 16 and the note names it.
    #[test]
    fn striagotoredo_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert!(ids.iter().position(|i| i == "goto-redo") < ids.iter().position(|i| i == "goto-saved") && ids.iter().any(|i| i == "goto-redo")); // SR9837 (b): found by id / relative order, later arcs' buttons sit between on the fold; assert_eq!(ids.last().map(String::as_str), Some("help")); // STRIAGOTOSAVED (SR9344): anchored on the goto-redo button (Go Saved now sits between it and help)
        let errors = drive(&mut face, "at:16:0,split,prev,undo,goto-redo");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 16);
        assert_eq!(face.message_text().as_deref(), Some("goto-redo: 00:00:00:16 (tick 16)"));
        println!("striagotoredo: buttons {:?}", &ids[n - 2..]);
    }
}

// ---- STRIACLIPCENTER (LEDGER SR9323): the `clip-center` button and `--do clip-center` (named tail block) ----
#[cfg(test)]
mod striaclipcenter_tests {
    use super::*;

    /// The transport's second-last button is `clip-center` / `Clip Center` firing the VERBS word; `--do clip-center` with
    /// nothing selected is the named refusal; `--do at:30:0,clip-center` with the playhead at the clip's middle moves
    /// nothing and errs nothing.
    #[test]
    fn striaclipcenter_do_and_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let n = row.len();
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "clip-center")) else { panic!("not a button") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold
        assert_eq!((id.as_str(), label.as_str()), ("clip-center", "Clip Center"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "clip-center"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "clip-center");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("clip-center needs a selected clip"), "{errors:?}");
        let errors = drive(&mut face, "at:30:0,clip-center");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline, tl);
        println!("striaclipcenter: button {id}/{label}; no selection -> {:?}", "clip-center needs a selected clip");
    }
}
// ---- STRIAUNDOALL (LEDGER SR9330): the Undo All / Redo All buttons and their `--do` tokens (named tail block) ----
#[cfg(test)]
mod striaundoall_tests {
    use super::*;

    /// The transport's last three buttons are `undo-all`, `redo-all`, `help`; `--do undo-all` on a fresh face is refused
    /// by name; `--do at:12:0,split,split,undo-all` has no error and the note names both depths; `redo-all` walks back.
    #[test]
    fn striaundoall_buttons_and_tokens() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["undo-all", "redo-all", "undo-saved"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIADOCINFO (SR9455): Doc ? after it; STRIAUNDOINFO (SR9434): Undo ? after it; STRIAUNDOSAVEDREDO (SR9392): Redo Saved after it; STRIAUNDOSAVED (SR9347): Undo Saved before help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "undo-all"), vec!["undo-all: nothing to undo".to_string()]);
        let errors = drive(&mut face, "at:12:0,split,at:17:0,split,undo-all");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("undo-all: 0 back, 2 forward"));
        assert_eq!(face.state.timeline, tl);
        let errors = drive(&mut face, "redo-all");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("redo-all: 2 back, 0 forward"));
        assert_eq!(drive(&mut face, "redo-all"), vec!["redo-all: nothing to redo".to_string()]);
        println!("striaundoall: buttons {:?}", &ids[n - 3..]);
    }
}
// ---- STRIAALIGNMORE (LEDGER SR9325): the `align-here` button and `--do align-here` (named tail block) ----
#[cfg(test)]
mod striaalignmore_tests {
    use super::*;

    /// The transport's last two buttons are `align-here`, `help`; `--do align-here` with nothing selected is refused by
    /// name on the message row (one error naming the word and `EditError::AlignNone`'s text).
    #[test]
    fn striaalignmore_button_and_do() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["align-here", "align-end-here", "butt"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIACLIPSBUTT (SR9386): `butt` before help; STRIAALIGNENDHERE (SR9348): `align-end-here` sits between these
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "align-here");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("align-here needs a selected clip"), "{errors:?}");
        println!("striaalignmore: buttons {:?}; align-here -> {errors:?}", &ids[n - 2..]);
    }
}

// ---- STRIAPLAYMARKSLOOP (LEDGER SR9328): `--do loop-marks` and its Loop Marks button (named tail block) ----
#[cfg(test)]
mod striaplaymarksloop_tests {
    use super::*;

    /// With the marks 5..15 set, `--do ruler:30,loop-marks` names the range on the note with no error; `tick:40` is still
    /// looping inside the range; `play` stops it; the transport's last two buttons are `loop-marks`, `help`.
    #[test]
    fn striaplaymarksloop_do_word_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(face.state.set_marks((Some(5), Some(15))), Ok(()));
        let errors = drive(&mut face, "ruler:30,loop-marks");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("loop-marks: 00:00:00:05 .. 00:00:00:15"));
        assert!(drive(&mut face, "tick:40").is_empty());
        assert!(face.playing && face.marks_looping() && (5..=15).contains(&face.state.playhead));
        assert!(drive(&mut face, "play").is_empty());
        assert_eq!((face.playing, face.marks_looping()), (false, false));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["loop-marks"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        println!("striaplaymarksloop: buttons {:?}; paused at {}", &ids[n - 2..], face.state.playhead);
    }
}

// ---- STRIASOURCEUNUSED (LEDGER SR9334): `--do unused` and the Unused button (named tail block) ----
#[cfg(test)]
mod striasourceunused_tests {
    use super::*;

    /// `--do unused` on the synthetic cut (A and B both played) is taken with no error and the note says every reel is
    /// used; the transport's button before help is `unused`.
    #[test]
    fn striasourceunused_do_unused() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "unused");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("unused: every reel is used"));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        assert!(ids.iter().position(|x| x == "unused").is_some_and(|i| ids[i + 1] == "purge-unused" && i + 1 < ids.len() - 1)); // STRIASOURCELIST (SR9486): anchored on its own first word, so a later word before help does not flip it; STRIASOURCESINFO (SR9441): `sources-info` sits before help too; STRIASOURCEUSEDNEXT (SR9387): `used-prev` `used-next` sit before help too; STRIASOURCEPURGE (SR9350): `purge-unused` sits between it and help
        println!("striasourceunused: --do unused -> {:?}", face.message_text());
    }
}
// ---- STRIAMARKSNUDGETEN (LEDGER SR9338): `--do in--` ... and the four ten-frame marks buttons (named tail block) ----
#[cfg(test)]
mod striamarksnudgeten_tests {
    use super::*;
    /// `--do at:30:0,in,in--` sets the in mark at 30 (inside the third clip) then steps it ten frames to 20 with no error, the note naming the
    /// marks as timecode; the four ten-frame buttons sit right before the help button and fire their VERBS words.
    #[test]
    fn striamarksnudgeten_do_and_buttons() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:30:0,in,in--");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.marks, (Some(20), None));
        assert_eq!(face.message_text().as_deref(), Some("marks: 00:00:00:20 .. unset"));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["in--", "in++", "out--", "out++", "marks-all"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIAMARKSINFO (SR9425): one more button before help; STRIAMARKSGOTO (SR9388): two more buttons before help; STRIAMARKSALL (SR9352): the marks-all button now sits between these and help
        println!("striamarksnudgeten: buttons {:?}; in-- -> {:?}", &ids[n - 9..n - 5], face.message_text()); // STRIAMARKSINFO (SR9425): re-anchored; STRIAMARKSGOTO (SR9388): re-anchored; STRIAMARKSALL (SR9352): re-anchored
    }
}

// ---- STRIAMARKSALL (LEDGER SR9352): `--do marks-all` and the Marks All button (named tail block) ----
#[cfg(test)]
mod striamarksall_tests {
    use super::*;

    /// `--do marks-all` sets the export marks to the whole programme (0 .. 35 on the synthetic fixture) with no error, the
    /// note naming them as timecode; the Marks All button sits right before the help button and fires its VERBS word.
    #[test]
    fn striamarksall_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "marks-all");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.marks, (Some(0), Some(35)));
        assert_eq!(face.message_text().as_deref(), Some("marks: 00:00:00:00 .. 00:00:01:10"));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["marks-all", "goto-in"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIAMARKSINFO (SR9425): one more button before help; STRIAMARKSGOTO (SR9388): the Go In / Go Out buttons now sit between marks-all and help
        println!("striamarksall: button {:?}; marks-all -> {:?}", &ids[n - 5], face.message_text()); // STRIAMARKSINFO (SR9425): re-anchored; STRIAMARKSGOTO (SR9388): re-anchored
    }
}

// ---- STRIAMARKSGOTO (LEDGER SR9388): `--do goto-in` / `goto-out` and the Go In / Go Out buttons (named tail block) ----
#[cfg(test)]
mod striamarksgoto_tests {
    use super::*;

    /// `--do goto-in` seeks the playhead to the in mark (5 on the synthetic fixture) with no error, the note naming the tick
    /// as timecode, no undo step, the document clean; the Go In / Go Out buttons sit right before the help button.
    #[test]
    fn striamarksgoto_do_and_buttons() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.state.set_marks((Some(5), Some(15))).unwrap();
        let d0 = face.state.undo_depth();
        let errors = drive(&mut face, "goto-in");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.playhead, face.state.undo_depth()), (5, d0));
        assert_eq!(face.message_text().as_deref(), Some("goto-in: 00:00:00:05"));
        let errors = drive(&mut face, "goto-out");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 15);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let labels: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { label, .. } => Some(label.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["goto-in", "goto-out", "marks-info"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIAMARKSINFO (SR9425): the Marks ? button now sits between these and help
        { let at = |w: &str| ids.iter().position(|i| i == w).expect(w); assert_eq!([labels[at("goto-in")].as_str(), labels[at("goto-out")].as_str()], ["Go In", "Go Out"]); } // SR9837 (b): label read at its own id, later arcs' buttons sit before help on the fold; was: assert_eq!(&labels[n - 4..n - 2], &["Go In", "Go Out"].map(String::from));
        println!("striamarksgoto: buttons {:?}; goto-out -> {:?}", &ids[n - 4..n - 2], face.message_text()); // STRIAMARKSINFO (SR9425): re-anchored
    }
}

// ---- STRIAMARKSINFO (LEDGER SR9425): `--do marks-info` and the Marks ? button (named tail block) ----
#[cfg(test)]
mod striamarksinfo_tests {
    use super::*;

    /// `--do marks-info` with marks (5,15) on the synthetic fixture leaves the note naming both marks and the length as
    /// timecode (no clip lies wholly inside), no error, no undo step, the playhead kept; the Marks ? button sits right before
    /// the help button.
    #[test]
    fn striamarksinfo_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.state.set_marks((Some(5), Some(15))).unwrap();
        let (d0, ph0) = (face.state.undo_depth(), face.state.playhead);
        let errors = drive(&mut face, "marks-info");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.undo_depth(), face.state.playhead), (d0, ph0));
        assert_eq!(face.message_text().as_deref(), Some("marks-info: 00:00:00:05 .. 00:00:00:15, 00:00:00:10, playhead 00:00:00:05 before the in mark")); // STRIAMARKSINFOMORE (SR9453): the playhead suffix
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let labels: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { label, .. } => Some(label.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["marks-info"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        assert_eq!(labels[ids.iter().position(|i| i == "marks-info").expect("marks-info")], "Marks ?"); // SR9837 (b): label read at its own id, later arcs' buttons sit before help on the fold; was: labels[n - 2]
        println!("striamarksinfo: button {:?}; marks-info -> {:?}", &ids[n - 2], face.message_text());
    }
}
// ---- STRIAGAPCLOSEALL (LEDGER SR9329): the Close Gaps button (named tail block) ----
#[cfg(test)]
mod striagapcloseall_tests {
    use super::*;

    /// The transport's last three buttons are Close Gap, Close Gaps and help; the `Close Gaps` button's message closes the
    /// synth fixture's one V1 gap 20..25 in one undo step and the note names the count.
    #[test]
    fn striagapcloseall_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert!(ids.windows(5).any(|w| w == ["gap-close", "gap-close-all", "gap-close-tracks", "gap-close-sync", "gaps"]) && ids.last().map(String::as_str) == Some("help")); // STRIAGAPCLOSESYNC (SR9375): the Close Sync Gaps button sits before help; STRIAGAPCLOSETRACKS (SR9351): the Close All Gaps button sits before help; STRIAGAPLONGEST (SR9476): position-based, survives later words before help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.on(&SMessage::Input { target: SURFACE.into(), text: "gap-close-all".into() }));
        assert_eq!((face.notes.error.take(), face.state.undo_depth()), (None, 1));
        assert_eq!(face.state.timeline.tracks[0].clips[2].at, 20);
        assert_eq!(face.message_text().as_deref(), Some("gap-close-all: 1 gap closed"));
        let errors = drive(&mut face, "gap-close-all");
        assert_eq!(errors, vec![format!("gap-close-all: {}", timeline_core::EditError::Gap)]);
        println!("striagapcloseall: buttons {:?}", &ids[n - 3..]);
    }
}
// ---- STRIATRANSITIONEDGEKEYS (LEDGER SR9335): the `Trans |<` / `Trans >|` buttons and `--do transition-last,transition-first` (named tail block) ----
#[cfg(test)]
mod striatransitionedgekeys_tests {
    use super::*;

    /// The transport's two edge buttons sit right before help, after `transitions`; `--do transition-last` then
    /// `transition-first` on a fixture with a dissolve at 10 and a W001 from black at 25 selects the last then the first, no error, not dirty.
    #[test]
    fn striatransitionedgekeys_buttons_and_do_edges() {
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
        let tl = tl.add_transition_from_black(0, 25, timeline_core::TransitionKind::Wipe(timeline_core::WipeDir::LeftToRight), 5).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["transitions", "transition-first", "transition-last"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let errors = drive(&mut face, "transition-last");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.transition, face.state.playhead), (Some((0, 1)), 25));
        let errors = drive(&mut face, "transition-first");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.transition, face.state.playhead), (Some((0, 0)), 10));
        assert!(!face.dirty());
        println!("striatransitionedgekeys: buttons {:?}", &ids[n - 4..]);
    }
}

// ---- STRIATRACKDUP (LEDGER SR9320): `--do track-dup` and its button (named tail block) ----
#[cfg(test)]
mod striatrackdup_tests {
    use super::*;

    /// `--do at:12:0,track-dup` copies V1 right after it with no error (three tracks, V1' == V1); the transport's last
    /// two buttons are `track-dup` and `help`.
    #[test]
    fn striatrackdup_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,track-dup");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks.len(), 3);
        assert_eq!(face.state.timeline.tracks[1], face.state.timeline.tracks[0]);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["track-dup"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        println!("striatrackdup: buttons {:?}; tracks {}", &ids[n - 2..], face.state.timeline.tracks.len());
    }
}

// ---- STRIATRACKCLEAR (LEDGER SR9321): `--do track-clear` / `track-clear:<row>` and the Clear Track button (named tail block) ----
#[cfg(test)]
mod striatrackclear_tests {
    use super::*;

    /// `--do at:12:0,track-clear` empties V1 (the clicked clip's track) with no error, `track-clear:1` empties A1; the
    /// transport's last two buttons are `track-clear`, `help`.
    #[test]
    fn striatrackclear_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,track-clear");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(face.state.timeline.tracks[0].clips.is_empty());
        assert_eq!(face.state.timeline.tracks[1], tl.tracks[1]);
        let errors = drive(&mut face, "track-clear:1");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(face.state.timeline.tracks.iter().all(|t| t.clips.is_empty()));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["track-clear", "track-clear-after"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIATRACKCUTMARKS (SR9407): the cut button sits before help too; STRIATRACKCLEARMARKS (SR9380): the marks button sits before help too; STRIATRACKCLEARSIDE (SR9359): the two side buttons sit between `track-clear` and help
        println!("striatrackclear: buttons {:?}", &ids[n - 2..]);
    }
}
// ---- STRIAGOTOSAVED (LEDGER SR9344): `--do goto-saved` and its button (named tail block) ----
#[cfg(test)]
mod striagotosaved_tests {
    use super::*;

    /// The `Go Saved` button sits right before the help button and fires `goto-saved`; `--do at:16:0,split,prev,goto-saved`
    /// (the split leaves the timeline differing from the one opened at tick 16) lands on 16 and the note names it.
    #[test]
    fn striagotosaved_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        let n = ids.iter().position(|i| i == "goto-saved").map_or(n, |i| i + 2); assert_eq!(&ids[n - 2..n], &["goto-saved".to_string(), "changed".to_string()]); assert_eq!(ids.last().map(String::as_str), Some("help")); // STRIACHANGEDNOTE (SR9360): anchored on the goto-saved button (Changed ? now sits between it and help)
        let errors = drive(&mut face, "at:16:0,split,prev,goto-saved");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 16);
        assert_eq!(face.message_text().as_deref(), Some("goto-saved: 00:00:00:16 (tick 16)"));
        println!("striagotosaved: buttons {:?}", &ids[n - 2..]);
    }
}
// ---- STRIALOOPMARKSPAINT (LEDGER SR9349): the witness's loop reading (named tail block) ----

#[cfg(test)]
mod strialoopmarkspaint_tests {
    use super::*;

    /// No key at rest; `--do ruler:30,loop-marks,tick:40` (marks 5..15) carries `,"loop":true`; `play` ends the loop and the key.
    #[test]
    fn strialoopmarkspaint_witness_loop_key() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(face.state.set_marks((Some(5), Some(15))), Ok(()));
        assert_eq!(loop_json(&face), "");
        let errors = drive(&mut face, "ruler:30,loop-marks,tick:40");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(loop_json(&face), ",\"loop\":true");
        assert!(drive(&mut face, "play").is_empty());
        assert_eq!(loop_json(&face), "");
        println!("strialoopmarkspaint witness: loop-marks -> ,\"loop\":true; play -> cleared");
    }
}
// ---- STRIAALIGNENDHERE (LEDGER SR9348): the `align-end-here` button and `--do align-end-here` (named tail block) ----
#[cfg(test)]
mod striaalignendhere_tests {
    use super::*;

    /// The transport's last two buttons are `align-end-here`, `help`; `--do align-end-here` with nothing selected is
    /// refused by name on the message row (one error naming the word and `EditError::AlignNone`'s widened text).
    #[test]
    fn striaalignendhere_button_and_do() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["align-end-here", "butt"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIACLIPSBUTT (SR9386): `butt` before help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "align-end-here");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("align-end-here or align-here needs a selected clip"), "{errors:?}");
        println!("striaalignendhere: buttons {:?}; align-end-here -> {errors:?}", &ids[n - 2..]);
    }
}
// ---- STRIAUNDOSAVED (LEDGER SR9347): the Undo Saved button and its `--do` token (named tail block) ----
#[cfg(test)]
mod striaundosaved_tests {
    use super::*;

    /// The transport's last three buttons are `redo-all`, `undo-saved`, `help`; `--do undo-saved` on a fresh face is
    /// refused (nothing changed); after two splits it walks back to the opened timeline and notes both depths.
    #[test]
    fn striaundosaved_button_and_token() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["redo-all", "undo-saved", "redo-saved"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIADOCINFO (SR9455): Doc ? after Undo ?; STRIAUNDOINFO (SR9434): Undo ? next; STRIAUNDOSAVEDREDO (SR9392): Redo Saved before help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "undo-saved"), vec!["undo-saved: nothing changed since the save".to_string()]);
        let errors = drive(&mut face, "at:12:0,split,at:17:0,split,undo-saved");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("undo-saved: 0 back, 2 forward"));
        assert_eq!(face.state.timeline, tl);
        assert!(!face.dirty());
        println!("striaundosaved: buttons {:?}", &ids[n - 3..]);
    }
}
// ---- STRIAMARKTRACK (LEDGER SR9353): `--do mark-track` and its button (named tail block) ----
#[cfg(test)]
mod striamarktrack_tests {
    use super::*;

    /// The Mark Track button sits right before the help button; with nothing selected `mark-track` marks V1's span
    /// (0, 35); with A1's first clip selected the same span (A1 carries the same clips); a cleared V1 with nothing selected
    /// is refused by name and the marks stay.
    #[test]
    fn striamarktrack_do_word_and_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["mark-track"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "mark-track");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.marks, (Some(0), Some(35)));
        face.state.select(1, 0).unwrap();
        let errors = drive(&mut face, "mark-track");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.marks, (Some(0), Some(35)));
        face.state.deselect();
        face.state.timeline.tracks[0].clips.clear();
        let errors = drive(&mut face, "mark-track");
        assert_eq!(errors, vec!["mark-track: no such clip".to_string()]);
        assert_eq!(face.state.timeline.marks, (Some(0), Some(35)));
        println!("striamarktrack: buttons {:?}; marks {:?}", &ids[n - 2..], face.state.timeline.marks);
    }
}
// ---- STRIASOURCEPURGE (LEDGER SR9350): `--do purge-unused` and the Purge Unused button (named tail block) ----
#[cfg(test)]
mod striasourcepurge_tests {
    use super::*;

    /// `--do purge-unused` on the synthetic cut (A and B both played) is refused by name and the timeline does not move;
    /// the transport's button before help is `purge-unused`.
    #[test]
    fn striasourcepurge_do_purge() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "purge-unused");
        assert_eq!(errors, vec!["purge-unused: every reel is used".to_string()]);
        assert_eq!((face.state.undo_depth(), &face.state.timeline), (0, &tl));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        assert!(ids.iter().position(|x| x == "purge-unused").is_some_and(|i| ids[i + 1] == "used-prev" && i + 1 < ids.len() - 1)); // STRIASOURCELIST (SR9486): anchored on its own first word, so a later word before help does not flip it; STRIASOURCESINFO (SR9441): `sources-info` sits before help too; STRIASOURCEUSEDNEXT (SR9387): `used-prev` `used-next` sit between it and help
        println!("striasourcepurge: --do purge-unused -> {errors:?}");
    }
}
// ---- STRIACOPYHERETRACK (LEDGER SR9340): `--do copy-here:track[ <label>][ insert]` (named tail block) ----

#[cfg(test)]
mod striacopyheretrack_tests {
    use super::*;

    /// SR9318's `copy-here:<arg>` arm carries the track words as they are: `copy-here:track` is the word `copy-here track`
    /// and the three-word form is ONE token with spaces, `copy-here:track A1 insert` (shell-quoted); a second `:` makes a
    /// token no arm takes.
    #[test]
    fn striacopyheretrack_witness_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0").is_empty());
        face.state.seek(30);
        let errors = drive(&mut face, "copy-here:track");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.undo_depth(), face.state.selection), (1, Some((0, 3))));
        let msgs = token(&mut face, "copy-here:track A1 insert").expect("copy-here:track A1 insert is a token");
        assert!(matches!(msgs.as_slice(), [SMessage::Input { text, .. }] if text == "copy-here track A1 insert"));
        assert!(token(&mut face, "copy-here:track:A1").is_none());
        println!("striacopyheretrack witness: copy-here:track -> one undo");
    }
}
// ---- STRIAGAPCLOSETRACKS (LEDGER SR9351): the Close All Gaps button (named tail block) ----
#[cfg(test)]
mod striagapclosetracks_tests {
    use super::*;

    /// The transport's last three buttons are Close Gaps, Close All Gaps and help; the `Close All Gaps` button's message
    /// closes the synth fixture's V1 and A1 gaps 20..25 in one undo step and the note names gaps and tracks.
    #[test]
    fn striagapclosetracks_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert!(ids.windows(4).any(|w| w == ["gap-close-all", "gap-close-tracks", "gap-close-sync", "gaps"]) && ids.last().map(String::as_str) == Some("help")); // STRIAGAPCLOSESYNC (SR9375): the Close Sync Gaps button sits before help; STRIAGAPLONGEST (SR9476): position-based, survives later words before help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.on(&SMessage::Input { target: SURFACE.into(), text: "gap-close-tracks".into() }));
        assert_eq!((face.notes.error.take(), face.state.undo_depth()), (None, 1));
        assert_eq!((face.state.timeline.tracks[0].clips[2].at, face.state.timeline.tracks[1].clips[2].at), (20, 20));
        assert_eq!(face.message_text().as_deref(), Some("gap-close-tracks: 2 gaps closed on 2 tracks"));
        let errors = drive(&mut face, "gap-close-tracks");
        assert_eq!(errors, vec![format!("gap-close-tracks: {}", timeline_core::EditError::Gap)]);
        println!("striagapclosetracks: buttons {:?}", &ids[n - 3..]);
    }
}
// ---- STRIACHANGEDNOTE (LEDGER SR9360): `--do changed` and its button (named tail block) ----
#[cfg(test)]
mod striachangednote_tests {
    use super::*;

    /// The `Changed ?` button sits right before the help button and fires `changed`; after `--do at:16:0,split,prev` (the
    /// split leaves one track differing from the one opened, first at tick 16) `--do changed` notes it and leaves the
    /// playhead where `prev` put it.
    #[test]
    fn striachangednote_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["changed"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let errors = drive(&mut face, "at:16:0,split,prev");
        assert!(errors.is_empty(), "{errors:?}");
        let at = face.state.playhead;
        let errors = drive(&mut face, "changed");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, at);
        assert_eq!(face.message_text().as_deref(), Some("changed: V1 differs, first at 00:00:00:16 (tick 16)"));
        println!("striachangednote: buttons {:?}", &ids[n - 2..]);
    }
}

// ---- STRIACLIPFILLGAP (LEDGER SR9361): `--do fill-gap` and the Fill Gap button (named tail block) ----
#[cfg(test)]
mod striaclipfillgap_tests {
    use super::*;

    /// `--do at:12:0,fill-gap` puts the clicked B's out edge on the next clip's start (25) with no error; the Fill Gap
    /// button sits right before the help button and fires THE `fill-gap` verb.
    #[test]
    fn striaclipfillgap_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,fill-gap");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| c.end()), Some(25));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let n = row.len();
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "fill-gap")) else { panic!("not a button") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold;  STRIAFILLGAPSBEFORE (SR9446): Fill Gaps < too; STRIAFILLGAPSALL (SR9420): Fill Gaps too; STRIACLIPFILLGAPMORE (SR9379): Fill Before now sits between it and help
        assert_eq!((id.as_str(), label.as_str()), ("fill-gap", "Fill Gap"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "fill-gap"));
        println!("striaclipfillgap: --do fill-gap -> end 25; button {id:?} {label:?}");
    }
}
// ---- STRIATRACKCLEARSIDE (LEDGER SR9359): `--do track-clear-after` / `track-clear-before:<row>` and their buttons (named tail block) ----
#[cfg(test)]
mod striatrackclearside_tests {
    use super::*;

    /// `--do at:12:0,track-clear-after` drops V1's clip at 25 (the clicked B spans 12 and stays) with no error,
    /// `track-clear-before:1` drops A1's clip ending at 10; the transport's last three buttons are the two side words and help.
    #[test]
    fn striatrackclearside_do_and_buttons() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,track-clear-after");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[0].clips, tl.tracks[0].clips[..2].to_vec());
        assert_eq!(face.state.timeline.tracks[1], tl.tracks[1]);
        let errors = drive(&mut face, "track-clear-before:1");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[1].clips, tl.tracks[1].clips[1..].to_vec());
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert_eq!(&ids[n - 5..n - 3], &["track-clear-after".to_string(), "track-clear-before".to_string()]); // STRIATRACKCUTMARKS (SR9407): `track-cut-marks` sits before help too; STRIATRACKCLEARMARKS (SR9380): `track-clear-marks` sits between these and help
        println!("striatrackclearside: buttons {:?}", &ids[n - 3..]);
    }
}
// ---- STRIATRACKHEIGHTSCROLL (LEDGER SR9356): the two scroll buttons (named tail block) ----
#[cfg(test)]
mod striatrackheightscroll_tests {
    use super::*;

    /// `Rows Up` / `Rows Down` sit right before help and fire their VERBS words; on the default face every row fits, so
    /// `--do rows-up` is refused by name and the view does not move.
    #[test]
    fn striatrackheightscroll_buttons() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert_eq!(ids.iter().position(|i| i == "rows-up").map(|k| &ids[k..k + 2]), Some(&["rows-up".to_string(), "rows-down".to_string()][..])); assert_eq!(ids[n - 1], "help"); // STRIAVIEWINFO (SR9449): found by position (view-info now sits before help)
        let errors = drive(&mut face, "rows-up");
        assert_eq!((errors.len(), face.row0(), face.state.undo_depth(), face.dirty()), (1, 0, 0, false), "{errors:?}");
        assert!(errors[0].contains("rows-up: the first track row is at the top"), "{errors:?}");
        println!("striatrackheightscroll: buttons {:?}; rows-up -> {errors:?}", &ids[n - 3..]);
    }
}

// ---- STRIAGAPCLOSESYNC (LEDGER SR9375): the Close Sync Gaps button (named tail block) ----
#[cfg(test)]
mod striagapclosesync_tests {
    use super::*;

    /// The transport's last three buttons are Close All Gaps, Close Sync Gaps and help; the `Close Sync Gaps` button's
    /// message closes the synth fixture's span 20..25 (empty on V1 and A1) in one undo step and the note names spans and ticks.
    #[test]
    fn striagapclosesync_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert!(ids.windows(3).any(|w| w == ["gap-close-tracks", "gap-close-sync", "gaps"]) && ids.last().map(String::as_str) == Some("help")); // STRIAGAPLONGEST (SR9476): position-based, survives later words before help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.on(&SMessage::Input { target: SURFACE.into(), text: "gap-close-sync".into() }));
        assert_eq!((face.notes.error.take(), face.state.undo_depth()), (None, 1));
        assert_eq!((face.state.timeline.tracks[0].clips[2].at, face.state.timeline.tracks[1].clips[2].at), (20, 20));
        assert_eq!(face.message_text().as_deref(), Some("gap-close-sync: 1 span closed, 5 ticks"));
        let errors = drive(&mut face, "gap-close-sync");
        assert_eq!(errors, vec![format!("gap-close-sync: {}", timeline_core::EditError::Gap)]);
        println!("striagapclosesync: buttons {:?}", &ids[n - 3..]);
    }
}
// ---- STRIACLIPFILLGAPMORE (LEDGER SR9379): `--do fill-gap-before` and the Fill Before button (named tail block) ----
#[cfg(test)]
mod striaclipfillgapmore_tests {
    use super::*;

    /// `--do at:27:0,fill-gap-before` pulls the clicked third clip's start to B's end (20) with no error; the Fill Before
    /// button sits right before the help button and fires THE `fill-gap-before` verb.
    #[test]
    fn striaclipfillgapmore_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:27:0,fill-gap-before");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| c.at), Some(20));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let n = row.len();
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "fill-gap-before")) else { panic!("not a button") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold;  STRIAFILLGAPSBEFORE (SR9446): Fill Gaps < too; STRIAFILLGAPSALL (SR9420): Fill Gaps now sits between it and help
        assert_eq!((id.as_str(), label.as_str()), ("fill-gap-before", "Fill Before"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "fill-gap-before"));
        println!("striaclipfillgapmore: --do fill-gap-before -> at 20; button {id:?} {label:?}");
    }
}
// ---- STRIACOPYHEREKEYS (LEDGER SR9374): `--do key:Ctrl+Alt+Shift+D` fires the bare copy-here word (named tail block) ----

#[cfg(test)]
mod striacopyherekeys_tests {
    use super::*;

    /// The generic `key:<name>` token sends `Ctrl+Alt+Shift+D` as the one `BrowserKey` GTK sends; the face's KEYS row
    /// fires `copy-here`: the same V1 as SR9318's witness, ONE undo step, the copy selected.
    #[test]
    fn striacopyherekeys_witness_chord() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0").is_empty());
        face.state.seek(30);
        let msgs = token(&mut face, "key:Ctrl+Alt+Shift+D").expect("key:Ctrl+Alt+Shift+D is a token");
        assert!(matches!(msgs.as_slice(), [SMessage::BrowserKey(k)] if k == "Ctrl+Alt+Shift+D"));
        let errors = drive(&mut face, "key:Ctrl+Alt+Shift+D");
        assert!(errors.is_empty(), "{errors:?}");
        let v1: Vec<(i64, i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.src_in, c.src_out, c.at)).collect();
        assert_eq!(v1, vec![(13, 23, 0), (0, 10, 10), (23, 28, 25), (0, 10, 30)]);
        assert_eq!((face.state.undo_depth(), face.state.selection), (1, Some((0, 3))));
        println!("striacopyherekeys witness: key:Ctrl+Alt+Shift+D -> V1 {v1:?}");
    }
}
// ---- STRIACLIPSTOTRACK (LEDGER SR9381): `--do clips-to:<label>` (named tail block) ----
#[cfg(test)]
mod striaclipstotrack_tests {
    use super::*;

    /// On the fixture (V1, A1) with two video tracks added (V2, V3): `--do at:12:0,clips-to:V1` names `SameTrack`,
    /// `clips-to:A1` names `NoTrack`, both moving nothing; `clips-to:V3` lands the clicked V1 clip on V3 (two steps) with
    /// no error and ONE undo step.
    #[test]
    fn striaclipstotrack_do_token_moves_to_v3() {
        let (mut tl, src) = nle_face::synth_fixture();
        let v2 = tl.add_track(timeline_core::Kind::Video);
        let v3 = tl.add_track(timeline_core::Kind::Video);
        assert_eq!((tl.track_number(v2), tl.track_number(v3)), (Some(2), Some(3)));
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,clips-to:V1,clips-to:A1");
        assert_eq!(errors, vec![format!("clips-to V1: {}", timeline_core::EditError::SameTrack), format!("clips-to A1: {}", timeline_core::EditError::NoTrack)]);
        assert_eq!(face.state.timeline, tl);
        let moved = face.state.selected();
        let errors = drive(&mut face, "clips-to:V3");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.undo_depth(), 1);
        assert_eq!(face.state.selection.map(|p| p.0), Some(v3));
        assert_eq!(face.state.selected(), moved);
        println!("striaclipstotrack: at:12:0,clips-to:V1 / A1 -> {:?}; clips-to:V3 -> track {v3}", (timeline_core::EditError::SameTrack, timeline_core::EditError::NoTrack));
    }
}

// ---- STRIAATTRSCLIPKEYS (LEDGER SR9384): `--do attrs-paste:<family>` and the copy chord (named tail block) ----
#[cfg(test)]
mod striaattrsclipkeys_tests {
    use super::*;

    /// `--do at:12:0,attrs-copy,attrs-paste:gain` copies the clicked clip's attributes and pastes the gain family back
    /// onto it (no change, the note still names it) with no error; `key:Ctrl+Alt+1` is the copy chord, no error.
    #[test]
    fn striaattrsclipkeys_do_paste_family() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,attrs-copy,attrs-paste:gain");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("attrs-paste: gain onto 1 clip"));
        let errors = drive(&mut face, "key:Ctrl+Alt+1");
        assert!(errors.is_empty(), "{errors:?}");
        println!("striaattrsclipkeys: --do attrs-paste:gain and key:Ctrl+Alt+1 -> {errors:?}");
    }
}
// ---- STRIAMARKERMOVE (LEDGER SR9385): the `marker-move:<tick>` token (named tail block) ----

#[cfg(test)]
mod striamarkermove_tests {
    use super::*;

    /// STRIAMARKERMOVE M3: `marker-move:20` is the face's `marker-move 20`; driven, it moves the playhead's marker and the
    /// playhead; no button carries it (VERBS untouched).
    #[test]
    fn striamarkermove_token_moves_the_marker() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, "marker-move:20").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-move 20"));
        assert!(!nle_face::VERBS.contains(&"marker-move"));
        face.state.seek(12);
        assert!(face.verb("mark"));
        let _ = face.notes.error.take();
        let errors = drive(&mut face, "marker-move:20");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.playhead, face.state.timeline.marker_at(20).map(|m| m.name.clone())), (20, Some("M1".to_string())));
        println!("striamarkermove witness: {}", markers_json(&face));
    }
}
// ---- STRIATRACKCLEARMARKS (LEDGER SR9380): `--do track-clear-marks[:<row>]` and its button (named tail block) ----
#[cfg(test)]
mod striatrackclearmarks_tests {
    use super::*;

    /// With the marks at 10..35, `--do at:12:0,track-clear-marks` drops V1's clips wholly inside (B and the clip at 25; A at 0
    /// kept) with no error; with the marks at 0..10 `track-clear-marks:1` drops A1's clip ending at 10; the transport's last
    /// two buttons are Clear Marks Span and help.
    #[test]
    fn striatrackclearmarks_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        face.state.set_marks((Some(10), Some(35))).unwrap();
        let errors = drive(&mut face, "at:12:0,track-clear-marks");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[0].clips, tl.tracks[0].clips[..1].to_vec());
        assert_eq!(face.state.timeline.tracks[1], tl.tracks[1]);
        face.state.set_marks((Some(0), Some(10))).unwrap();
        let errors = drive(&mut face, "track-clear-marks:1");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[1].clips, tl.tracks[1].clips[1..].to_vec());
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert_eq!(&ids[n - 3..n - 1], &["track-clear-marks".to_string(), "track-cut-marks".to_string()]); // STRIATRACKCUTMARKS (SR9407): `track-cut-marks` sits between it and help
        println!("striatrackclearmarks: buttons {:?}", &ids[n - 2..]);
    }
}
// ---- STRIASOURCEUSEDNEXT (LEDGER SR9387): `--do used-next` / `used-prev` and the Used < / Used > buttons (named tail block) ----
#[cfg(test)]
mod striasourceusednext_tests {
    use super::*;

    /// `--do at:5:0,used-next` steps from V's first A clip to its A-track twin at tick 0 with no error and the note names
    /// it; `used-next` then lands on V's second A clip at 25; the transport's last three buttons are `used-prev`,
    /// `used-next`, `help`.
    #[test]
    fn striasourceusednext_do_step() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:5:0,used-next");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("used-next: A at 0"));
        assert_eq!((face.state.selection, face.state.playhead), (Some((1, 0)), 0));
        let errors = drive(&mut face, "used-next");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("used-next: A at 25"));
        assert_eq!((face.state.selection, face.state.playhead), (Some((0, 2)), 25));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w = ["used-prev", "used-next", "sources-info"]; let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): relative order (seat ruling 9), a later arc's button sits between on the fold; assert_eq!(ids[n - 1], "help"); // STRIASOURCELIST (SR9486): anchored on its own first word, so a later word before help does not flip it; STRIASOURCESINFO (SR9441): `sources-info` sits before help
        println!("striasourceusednext: used-next twice -> {:?} at {}", face.state.selection, face.state.playhead);
    }
}
// ---- STRIACLIPSBUTT (LEDGER SR9386): the `butt` button and `--do butt` (named tail block) ----
#[cfg(test)]
mod striaclipsbutt_tests {
    use super::*;

    /// The transport's last three buttons are `align-end-here`, `butt`, `help`; `--do butt` with nothing selected is
    /// refused by name on the message row (one error naming the word and `EditError::AlignNone`'s widened text).
    #[test]
    fn striaclipsbutt_button_and_do() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["align-end-here", "butt"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "butt");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("butt two on one track"), "{errors:?}");
        println!("striaclipsbutt: buttons {:?}; butt -> {errors:?}", &ids[n - 3..]);
    }
}
// ---- STRIACLIPCENTERMARKS (LEDGER SR9390): the `Center Marks` button and `--do clip-center-marks` (named tail block) ----
#[cfg(test)]
mod striaclipcentermarks_tests {
    use super::*;

    /// The transport's second-last button is `clip-center-marks` / `Center Marks` firing the VERBS word; `--do
    /// clip-center-marks` on a fresh face (no marks) is the one named refusal and moves nothing.
    #[test]
    fn striaclipcentermarks_do_and_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let n = row.len();
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "clip-center-marks")) else { panic!("not a button") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold
        assert_eq!((id.as_str(), label.as_str()), ("clip-center-marks", "Center Marks"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "clip-center-marks"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "clip-center-marks");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("clip-center-marks needs the in and out marks"), "{errors:?}");
        assert_eq!(face.state.timeline, tl);
        println!("striaclipcentermarks: button {id}/{label}; no marks -> {:?}", errors[0]);
    }
}
// ---- STRIAUNDOSAVEDREDO (LEDGER SR9392): the Redo Saved button and its `--do` token (named tail block) ----
#[cfg(test)]
mod striaundosavedredo_tests {
    use super::*;

    /// The transport's last four buttons are `redo-all`, `undo-saved`, `redo-saved`, `help`; `--do redo-saved` on a
    /// fresh face is refused (nothing changed); after a split the opened timeline is behind, not ahead, so it is refused
    /// by name and nothing moves.
    #[test]
    fn striaundosavedredo_button_and_token() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["redo-all", "undo-saved", "redo-saved", "undo-info"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIADOCINFO (SR9455): Doc ? between Undo ? and help; STRIAUNDOINFO (SR9434): Undo ? before help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "redo-saved"), vec!["redo-saved: nothing changed since the save".to_string()]);
        assert_eq!(drive(&mut face, "at:12:0,split,redo-saved"), vec!["redo-saved: the saved state is not in the redo history".to_string()]);
        assert_eq!((face.state.undo_depth(), face.state.redo_depth()), (1, 0));
        assert!(face.dirty());
        println!("striaundosavedredo: buttons {:?}", &ids[n - 4..]);
    }
}
// ---- STRIAPLAYAROUNDLEN (LEDGER SR9395): `--do play-around:<seconds>` (named tail block) ----
#[cfg(test)]
mod striaplayaroundlen_tests {
    use super::*;

    /// `--do ruler:30,play-around:1` plays one second either side (5 .. 35) and comes back to 30; `play-around:31` is
    /// refused by name and starts nothing.
    #[test]
    fn striaplayaroundlen_do_token_carries_the_seconds() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "ruler:30,play-around:1");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("play-around: 00:00:00:05 .. 00:00:01:10"));
        assert_eq!((face.playing, face.around()), (true, Some((35, 30))));
        assert!(drive(&mut face, "tick:100").is_empty());
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 30, None));
        let errors = drive(&mut face, "play-around:31");
        assert_eq!(errors, vec!["play-around: 31 is not 0.1 to 30 seconds (tenths at most), 1f to 750f or a timecode 00:00:00:01 to 00:00:30:00 at 25 fps, or a pre-roll and post-roll of 0 to 30 (not both 0)".to_string()]); // STRIAPLAYAROUNDFRAMES (SR9445): the frames refusal; STRIAPLAYAROUNDFRAC (SR9426): the tenths refusal; STRIAPLAYAROUNDASYM (SR9414): the widened refusal
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 30, None));
        println!("striaplayaroundlen: play-around:1 played 5..35 and came back to 30; play-around:31 refused");
    }
}

// ---- STRIAMARKERMOVETC (LEDGER SR9401): the `marker-move:HH:MM:SS:FF` token (named tail block) ----

#[cfg(test)]
mod striamarkermovetc_tests {
    use super::*;

    /// STRIAMARKERMOVETC M3: `marker-move:00:00:00:20` (the `:` split gives four more parts, joined back) is the face's
    /// `marker-move 00:00:00:20`; driven, it moves the playhead's marker; `kind` / `ease` still take one argument only.
    #[test]
    fn striamarkermovetc_token_spells_a_timecode() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, "marker-move:00:00:00:20").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-move 00:00:00:20"));
        assert!(token(&mut face, "kind:a:b").is_none());
        assert!(token(&mut face, "marker-move:00:20").is_none());
        face.state.seek(12);
        assert!(face.verb("mark"));
        let _ = face.notes.error.take();
        let errors = drive(&mut face, "marker-move:00:00:00:20");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.playhead, face.state.timeline.marker_at(20).map(|m| m.name.clone())), (20, Some("M1".to_string())));
        println!("striamarkermovetc witness: {}", markers_json(&face));
    }
}
// ---- STRIAWITNESSGTKKEYS (LEDGER SR9405): key:<name> as the GTK surface sends it (named tail block) ----

/// The surface message GTK sends INSTEAD of a key name for `name` (GTK's own spelling: `Ctrl+` `Alt+` `Shift+` `Meta+`
/// in that order, then the keysym), or `None` when GTK sends the `BrowserKey`. Mirrors
/// libs/quartzite/src/platforms/gtk/image_view.rs:80-104 (`connect_key_pressed`): Ctrl or Meta with c / C is
/// `BrowserCopy`, with a / A `BrowserSelectAll`, with v / V `BrowserPaste` (the witness has no OS clipboard: an empty
/// text, which the face ignores); Alt and Shift do not change it.
fn striawitnessgtkkeys_chord(name: &str) -> Option<SMessage> {
    let mut rest = name;
    let mut held = [false; 4];
    for (i, p) in ["Ctrl+", "Alt+", "Shift+", "Meta+"].into_iter().enumerate() {
        if let Some(r) = rest.strip_prefix(p) {
            held[i] = true;
            rest = r;
        }
    }
    if !(held[0] || held[3]) {
        return None;
    }
    match rest {
        "c" | "C" => Some(SMessage::BrowserCopy),
        "a" | "A" => Some(SMessage::BrowserSelectAll),
        "v" | "V" => Some(SMessage::BrowserPaste(String::new())),
        _ => None,
    }
}

#[cfg(test)]
mod striawitnessgtkkeys_tests {
    use super::*;

    /// `key:<name>` sends what GTK sends: `key:Ctrl+Shift+V` is a plain `BrowserPaste` (refused: B sits under the
    /// playhead), `rawkey:Ctrl+Shift+V` is the `BrowserKey` alone, and `key:Ctrl+Alt+3` (SR9389) reaches paste-insert.
    #[test]
    fn striawitnessgtkkeys_witness_gtk_chords() {
        for n in ["Ctrl+Shift+V", "Meta+V", "Ctrl+Alt+v"] {
            assert!(matches!(striawitnessgtkkeys_chord(n), Some(SMessage::BrowserPaste(t)) if t.is_empty()), "{n}");
        }
        for n in ["Meta+A", "Ctrl+Shift+a"] {
            assert!(matches!(striawitnessgtkkeys_chord(n), Some(SMessage::BrowserSelectAll)), "{n}");
        }
        assert!(matches!(striawitnessgtkkeys_chord("Ctrl+C"), Some(SMessage::BrowserCopy)));
        for n in ["Ctrl+x", "Shift+V", "Alt+v", "v", "Ctrl+Alt+3", "Shift+Insert"] {
            assert!(striawitnessgtkkeys_chord(n).is_none(), "{n}");
        }
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, "rawkey:Ctrl+Shift+V").as_deref(), Some([SMessage::BrowserKey(k)]) if k == "Ctrl+Shift+V"));
        assert!(matches!(token(&mut face, "rawkey:Ctrl+a").as_deref(), Some([SMessage::BrowserKey(k)]) if k == "Ctrl+a"));
        assert!(matches!(token(&mut face, "key:Ctrl+Shift+V").as_deref(), Some([SMessage::BrowserPaste(t)]) if t.is_empty()));
        let errors = drive(&mut face, "at:12:0,key:Ctrl+c,ruler:12,key:Ctrl+Shift+V");
        assert!(errors.len() == 1 && errors[0].contains("overlap"), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[0], tl0.tracks[0]);
        assert_eq!(face.state.undo_depth(), 0);
        let mut face = Face::new(EditorState::new(tl0.clone()), nle_face::synth_fixture().1, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,key:Ctrl+c,ruler:12,key:Ctrl+Alt+3");
        assert!(errors.is_empty(), "{errors:?}");
        let v1: Vec<(i64, i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.src_in, c.src_out, c.at)).collect();
        assert!(v1.contains(&(0, 10, 12)) && v1.contains(&(2, 10, 22)), "{v1:?}");
        assert_eq!(face.state.undo_depth(), 1);
        println!("striawitnessgtkkeys witness: key:Ctrl+Shift+V -> paste; key:Ctrl+Alt+3 -> paste-insert");
    }
}
// ---- STRIAPLAYAROUNDASYM (LEDGER SR9414): `--do play-around:<pre> <post>` (named tail block) ----
#[cfg(test)]
mod striaplayaroundasym_tests {
    use super::*;

    /// `--do ruler:30,play-around:1 0` (a space inside the argument; the token splits on `:` only) plays one second before
    /// the playhead and none after (5 .. 30) and comes back to 30.
    #[test]
    fn striaplayaroundasym_do_token_carries_the_pair() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "ruler:30,play-around:1 0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("play-around: 00:00:00:05 .. 00:00:01:05"));
        assert_eq!((face.playing, face.around()), (true, Some((30, 30))));
        assert!(drive(&mut face, "tick:100").is_empty());
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 30, None));
        println!("striaplayaroundasym: play-around:1 0 played 5..30 and came back to 30");
    }
}
// ---- STRIAATTRSSHOW (LEDGER SR9403): `--do attrs` and the `Attrs ?` button (named tail block) ----
#[cfg(test)]
mod striaattrsshow_tests {
    use super::*;

    /// `--do at:12:0,attrs` selects the clicked clip and shows its values as the message with no error; after
    /// `attrs-copy` the slot follows.
    #[test]
    fn striaattrsshow_do_attrs() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,attrs");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("attrs: gain 0.0 dB, fades 0/0, opacity 100%"));
        let errors = drive(&mut face, "attrs-copy,attrs");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("attrs: gain 0.0 dB, fades 0/0, opacity 100% · slot: gain 0.0 dB, fades 0/0, opacity 100%"));
        println!("striaattrsshow: --do attrs -> {:?}", face.message_text());
    }
}
// ---- STRIASCROLLFOLLOWAT (LEDGER SR9415): `--do at:<tick>:<track>` reaches a row scrolled out of view (named tail block) ----
#[cfg(test)]
mod striascrollfollowat_tests {
    use super::*;

    /// 320x100 at 64 px shows one row: scrolled to row 1, `at:12:0` shows row 0 through `Face::show_row` and its click
    /// selects row 0's clip under tick 12 (index 1; before this arc the click landed on row 1).
    #[test]
    fn striascrollfollowat_at_reaches_scrolled_row() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "rows+,rows-down,at:12:0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.selection, face.row0()), (Some((0, 1)), 0));
        assert_eq!((face.state.undo_depth(), face.dirty()), (0, false));
        println!("striascrollfollowat: rows+,rows-down,at:12:0 -> selection {:?}, row0 {}", face.state.selection, face.row0());
    }

    /// On a face whose rows fit, `at:12:1` is the same click it was (at the point read before the token) and row0 stays 0.
    #[test]
    fn striascrollfollowat_at_on_fitting_rows_is_unchanged() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let (x, y) = face.layout().point(1, 12);
        let out = token(&mut face, "at:12:1");
        assert!(matches!(out.as_deref(), Some([SMessage::BrowserClick(cx, cy, 0)]) if *cx == x && *cy == y), "{out:?}");
        assert_eq!(face.row0(), 0);
    }
}
// ---- STRIATRACKCUTMARKS (LEDGER SR9407): `--do track-cut-marks[:<row>]` and its button (named tail block) ----
#[cfg(test)]
mod striatrackcutmarks_tests {
    use super::*;

    /// With the marks at 10..20, `--do at:12:0,track-cut-marks` drops V1's B and moves its clip at 25 to 15 with no error;
    /// with the marks at 0..10 `track-cut-marks:1` drops A1's clip at 0 and moves the rest 10 earlier; the transport's last
    /// two buttons are Cut Marks Span and help.
    #[test]
    fn striatrackcutmarks_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        face.state.set_marks((Some(10), Some(20))).unwrap();
        let errors = drive(&mut face, "at:12:0,track-cut-marks");
        assert!(errors.is_empty(), "{errors:?}");
        let (v, a) = (&tl.tracks[0].clips, &tl.tracks[1].clips);
        assert_eq!(face.state.timeline.tracks[0].clips, vec![v[0], timeline_core::Clip { at: 15, ..v[2] }]);
        assert_eq!(face.state.timeline.tracks[1], tl.tracks[1]);
        face.state.set_marks((Some(0), Some(10))).unwrap();
        let errors = drive(&mut face, "track-cut-marks:1");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[1].clips, vec![timeline_core::Clip { at: 0, ..a[1] }, timeline_core::Clip { at: 15, ..a[2] }]);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert_eq!(&ids[n - 2..], &["track-cut-marks".to_string(), "help".to_string()]);
        println!("striatrackcutmarks: buttons {:?}", &ids[n - 2..]);
    }
}
// ---- STRIAGAPSNOTE (LEDGER SR9416): the Gaps ? button (named tail block) ----
#[cfg(test)]
mod striagapsnote_tests {
    use super::*;

    /// The transport's last two buttons are `Gaps ?` and help; the button's message on the synth fixture (V1 and A1 each
    /// empty 20..25) notes V1's gap and the common span, with no undo step and the timeline unchanged.
    #[test]
    fn striagapsnote_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert!(ids.windows(1).any(|w| w == ["gaps"]) && ids.last().map(String::as_str) == Some("help")); // STRIAGAPLONGEST (SR9476): position-based, survives later words before help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.on(&SMessage::Input { target: SURFACE.into(), text: "gaps".into() }));
        assert_eq!((face.notes.error.take(), face.state.undo_depth()), (None, 0));
        assert_eq!(face.state.timeline, tl);
        assert_eq!(face.message_text().as_deref(), Some("gaps: 1 gap on V1, 00:00:00:05; 1 common, 00:00:00:05")); // STRIAGAPSNOTEALL (SR9437): lengths as timecode at fps 25
        println!("striagapsnote: buttons {:?}", &ids[n - 2..]);
    }
}

// ---- STRIAPLAYAROUNDTOKEN (LEDGER SR9427): `--do play-around:<pre>:<post>` (named tail block) ----
#[cfg(test)]
mod striaplayaroundtoken_tests {
    use super::*;

    /// `--do ruler:30,play-around:1:0` plays one second before the playhead and none after (5 .. 30) and comes back to 30,
    /// exactly as the spaced form `play-around:1 0` does (which keeps working).
    #[test]
    fn striaplayaroundtoken_colon_pair_plays_like_the_spaced_form() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "ruler:30,play-around:1:0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("play-around: 00:00:00:05 .. 00:00:01:05"));
        assert_eq!((face.playing, face.around()), (true, Some((30, 30))));
        assert!(drive(&mut face, "tick:100").is_empty());
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 30, None));
        let (tl, src) = nle_face::synth_fixture();
        let mut spaced = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut spaced, "ruler:30,play-around:1 0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(spaced.message_text().as_deref(), Some("play-around: 00:00:00:05 .. 00:00:01:05"));
        assert_eq!((spaced.playing, spaced.around()), (true, Some((30, 30))));
        println!("striaplayaroundtoken: play-around:1:0 played 5..30 like play-around:1 0 and came back to 30");
    }

    /// An empty part or a third number is a bad token; a pair out of range reaches the face and is refused there by name;
    /// none of them starts anything.
    #[test]
    fn striaplayaroundtoken_bad_colon_pairs() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "ruler:30").is_empty());
        for tok in ["play-around:1:", "play-around:1:2:3"] {
            { let e = drive(&mut face, tok); assert!(e.len() == 1 && e[0].starts_with("play-around: ") && e[0].contains("is not 0.1 to 30 seconds"), "{e:?}"); } // SR9837 (b): SR9465 STRIAPLAYAROUNDTC joins every part back, so the face refuses it by name; was: assert_eq!(drive(&mut face, tok), vec![format!("bad token {tok}")]);
            assert_eq!((face.playing, face.around()), (false, None));
        }
        let errors = drive(&mut face, "play-around:31:0");
        assert_eq!(errors, vec!["play-around: 31 0 is not 0.1 to 30 seconds (tenths at most), 1f to 750f or a timecode 00:00:00:01 to 00:00:30:00 at 25 fps, or a pre-roll and post-roll of 0 to 30 (not both 0)".to_string()]); // SR9837 (b): the refusal text SR9426 / SR9445 / SR9465 rewrote; was: "play-around: 31 0 is not 1 to 30 seconds, or a pre-roll and post-roll of 0 to 30 (not both 0)"
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 30, None));
        println!("striaplayaroundtoken: play-around:1: and play-around:1:2:3 bad tokens; play-around:31:0 refused by the face");
    }
}

// ---- STRIAWITNESSEMPTYPASTE (LEDGER SR9428): emptykey:<name>, GTK on an empty OS clipboard (named tail block) ----

/// `emptykey:<name>`: what GTK sends for `name` when the OS clipboard holds no text. Mirrors
/// libs/quartzite/src/platforms/gtk/image_view.rs:95-102 (a Ctrl / Meta chord on v fires `BrowserPaste` only when
/// `read_text_async` yields text, and returns Stop either way): a paste chord is NO message at all; copy and
/// select-all (fired regardless, :87-94) are the chord fn's message; any other name goes on as `key:` would.
/// `None` for a token that is not `emptykey:`.
fn striawitnessemptypaste_token(face: &mut Face, tok: &str) -> Option<Vec<SMessage>> {
    let name = tok.strip_prefix("emptykey:")?;
    match striawitnessgtkkeys_chord(name) {
        Some(SMessage::BrowserPaste(_)) => Some(Vec::new()),
        Some(m) => Some(vec![m]),
        None => token(face, &format!("key:{name}")),
    }
}

#[cfg(test)]
mod striawitnessemptypaste_tests {
    use super::*;

    /// `--do at:12:0,key:Ctrl+c,ruler:35,emptykey:Ctrl+v` pastes nothing (no error, undo depth 0, tracks unchanged);
    /// `emptykey:Ctrl+c` still copies (a later `key:Ctrl+v` lays B at 35, one undo step).
    #[test]
    fn striawitnessemptypaste_witness_empty_paste() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        for t in ["emptykey:Ctrl+v", "emptykey:Shift+Meta+V"] { // SR9837 round seven (d1): was `Meta+Shift+V`; GTK spells a chord Ctrl+ Alt+ Shift+ Meta+ in that order (SR9405, SR9270), so it never sends that name
            assert!(matches!(token(&mut face, t).as_deref(), Some([])), "{t}");
        }
        assert!(matches!(token(&mut face, "emptykey:Ctrl+a").as_deref(), Some([SMessage::BrowserSelectAll])));
        assert!(matches!(token(&mut face, "emptykey:x").as_deref(), Some([SMessage::BrowserKey(k), SMessage::BrowserText(t)]) if k == "x" && t == "x"));
        let errors = drive(&mut face, "at:12:0,key:Ctrl+c,ruler:35,emptykey:Ctrl+v");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.notes.error, None);
        assert_eq!(face.state.timeline.tracks, tl0.tracks);
        assert_eq!(face.state.undo_depth(), 0);
        let mut face = Face::new(EditorState::new(tl0.clone()), nle_face::synth_fixture().1, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,emptykey:Ctrl+c,ruler:35,key:Ctrl+v");
        assert!(errors.is_empty(), "{errors:?}");
        let v1 = &face.state.timeline.tracks[0].clips;
        assert_eq!(v1.last().map(|c| (c.src_in, c.src_out, c.at)), Some((0, 10, 35)));
        assert_eq!(face.state.undo_depth(), 1);
        println!("striawitnessemptypaste witness: emptykey:Ctrl+v -> nothing; emptykey:Ctrl+c copies");
    }
}

// ---- STRIAPLAYAROUNDFRAC (LEDGER SR9426): `--do play-around:<tenths>` (named tail block) ----
#[cfg(test)]
mod striaplayaroundfrac_tests {
    use super::*;

    /// `--do ruler:30,play-around:0.4` (a dot inside the argument; the token splits on `:` only) plays 0.4 s (10 ticks)
    /// before the playhead and after it (20 .. 35, clamped at the end) and comes back to 30.
    #[test]
    fn striaplayaroundfrac_do_token_carries_tenths() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "ruler:30,play-around:0.4");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("play-around: 00:00:00:20 .. 00:00:01:10"));
        assert_eq!((face.playing, face.around()), (true, Some((35, 30))));
        assert!(drive(&mut face, "tick:100").is_empty());
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 30, None));
        println!("striaplayaroundfrac: play-around:0.4 played 20..35 and came back to 30");
    }
}
// ---- STRIAFILLGAPSALL (LEDGER SR9420): `--do fill-gaps` and the Fill Gaps button (named tail block) ----
#[cfg(test)]
mod striafillgapsall_tests {
    use super::*;

    /// `--do at:12:0,fill-gaps` fills the one gap on V1 (B's end to 25) with no error and the note `fill-gaps: 1 gap
    /// filled`; the Fill Gaps button sits right before the help button and fires THE `fill-gaps` verb.
    #[test]
    fn striafillgapsall_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,fill-gaps");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[0].clips[1].end(), 25);
        assert_eq!(face.message_text().as_deref(), Some("fill-gaps: 1 gap filled"));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let n = row.len();
        let Some(TetraNode::Button { id, label, action }) = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == "fill-gaps")) else { panic!("not a button") }; assert!(matches!(row.last(), Some(TetraNode::Button { id, .. }) if id == "help")); // SR9837 (b): found by its own id, later arcs' buttons sit before help on the fold;  STRIAFILLGAPSBEFORE (SR9446): Fill Gaps < now sits between it and help
        assert_eq!((id.as_str(), label.as_str()), ("fill-gaps", "Fill Gaps"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "fill-gaps"));
        println!("striafillgapsall: --do fill-gaps -> end 25; button {id:?} {label:?}");
    }
}

// ---- STRIASCROLLFOLLOWATTRANS (LEDGER SR9431): `--do transition:<t>:<i>` reaches a row scrolled out of view (named tail block) ----
#[cfg(test)]
mod striascrollfollowattrans_tests {
    use super::*;

    /// 320x100 at 64 px shows one row. A face with a dissolve on track 0 at tick 10, scrolled to row 1.
    fn scrolled() -> Face {
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "rows+,rows-down");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.row0(), 1);
        face
    }

    /// Scrolled to row 1, `transition:0:0` shows row 0 through `Face::show_row` and its click selects the dissolve
    /// (before this arc the click landed above the band and selected nothing).
    #[test]
    fn striascrollfollowattrans_transition_reaches_scrolled_row() {
        let mut face = scrolled();
        let errors = drive(&mut face, "transition:0:0");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.transition, face.row0()), (Some((0, 0)), 0));
        assert_eq!((face.state.undo_depth(), face.dirty()), (0, false));
        println!("striascrollfollowattrans: rows+,rows-down,transition:0:0 -> transition {:?}, row0 {}", face.state.transition, face.row0());
    }

    /// A token naming no transition is refused before the band moves.
    #[test]
    fn striascrollfollowattrans_bad_transition_moves_nothing() {
        let mut face = scrolled();
        assert_eq!(drive(&mut face, "transition:0:5"), vec!["bad token transition:0:5".to_string()]);
        assert_eq!(face.row0(), 1);
    }

    /// On a face whose rows fit, `transition:0:0` is the same click it was (the centre read before the token).
    #[test]
    fn striascrollfollowattrans_transition_on_fitting_rows_is_unchanged() {
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let (x0, y0, x1, y1) = face.layout().transition_rect(0, &face.state.timeline.tracks[0].transitions[0]);
        let (x, y) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
        let out = token(&mut face, "transition:0:0");
        assert!(matches!(out.as_deref(), Some([SMessage::BrowserClick(cx, cy, 0)]) if *cx == x && *cy == y), "{out:?}");
        assert_eq!(face.row0(), 0);
    }
}
// ---- STRIAGAPSNOTEALL (LEDGER SR9437): the gaps:all token (named tail block) ----
#[cfg(test)]
mod striagapsnoteall_tests {
    use super::*;

    /// `gaps:all` rides the arg arm to `gaps all`: the message names both gapped tracks of the synth fixture and the
    /// common span as a timecode, with no undo step and the timeline unchanged.
    #[test]
    fn striagapsnoteall_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "gaps:all");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("gaps: V1 1 gap 00:00:00:05, A1 1 gap 00:00:00:05; 1 common, 00:00:00:05")); // STRIAGAPSNOTELEN (SR9454): each track's length
        assert_eq!((face.state.undo_depth(), face.state.timeline == tl), (0, true));
        println!("striagapsnoteall: {:?}", face.message_text());
    }
}
// ---- STRIAUNDOINFO (LEDGER SR9434): the Undo ? button and its `--do` token (named tail block) ----
#[cfg(test)]
mod striaundoinfo_tests {
    use super::*;

    /// The transport's last three buttons are `redo-saved`, `undo-info`, `help`; `--do undo-info` on a fresh face notes a
    /// clean history, after a split the save is one step back; nothing moves.
    #[test]
    fn striaundoinfo_button_and_token() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["redo-saved", "undo-info"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold;  STRIADOCINFO (SR9455): Doc ? sits between Undo ? and help
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "undo-info").is_empty());
        assert_eq!(face.message_text().as_deref(), Some("undo-info: 0 steps back, 0 forward, saved"));
        assert!(drive(&mut face, "at:12:0,split,undo-info").is_empty());
        assert_eq!(face.message_text().as_deref(), Some("undo-info: 1 step back, 0 forward, the save is 1 step back"));
        assert_eq!((face.state.undo_depth(), face.state.redo_depth()), (1, 0));
        println!("striaundoinfo: buttons {:?}", &ids[n - 3..]);
    }
}
// ---- STRIAWITNESSCLIPTEXT (LEDGER SR9444): clip:empty / clip:text, the witness's OS clipboard (named tail block) ----

/// The witness's OS clipboard for the tokens after it: `clip:empty` sets `empty` and `clip:text` (the default each
/// script run starts at) clears it, each sending nothing; while `empty` is set every `key:<name>` is the parent's
/// `emptykey:<name>` (`striawitnessemptypaste_token`: a paste chord sends nothing, the rest as `key:`). `rawkey:` and
/// `emptykey:` are unchanged; `shift:key:..` / `alt:key:..` are not intercepted (those prefixes only stamp button
/// mods). `None` for any other token, which goes on to `tick_token` / `token`.
fn striawitnesscliptext_token(face: &mut Face, tok: &str, empty: &mut bool) -> Option<Vec<SMessage>> {
    match tok {
        "clip:empty" => {
            *empty = true;
            Some(Vec::new())
        }
        "clip:text" => {
            *empty = false;
            Some(Vec::new())
        }
        _ if *empty => tok.strip_prefix("key:").and_then(|n| striawitnessemptypaste_token(face, &format!("emptykey:{n}"))),
        _ => None,
    }
}

#[cfg(test)]
mod striawitnesscliptext_tests {
    use super::*;

    /// `--do at:12:0,key:Ctrl+c,ruler:35,clip:empty,key:Ctrl+v` pastes nothing (no error, undo depth 0, tracks
    /// unchanged); `clip:empty,key:Ctrl+v,clip:text,key:Ctrl+v` pastes once (B at 35, one undo step).
    #[test]
    fn striawitnesscliptext_witness_clip_state() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let mut empty = true;
        for t in ["key:Ctrl+v", "key:Shift+Meta+V"] { // SR9837 round seven (d1): was `Meta+Shift+V`; GTK spells a chord Ctrl+ Alt+ Shift+ Meta+ in that order (SR9405, SR9270), so it never sends that name
            assert!(matches!(striawitnesscliptext_token(&mut face, t, &mut empty).as_deref(), Some([])), "{t}");
        }
        assert!(matches!(striawitnesscliptext_token(&mut face, "key:Ctrl+a", &mut empty).as_deref(), Some([SMessage::BrowserSelectAll])));
        assert!(matches!(striawitnesscliptext_token(&mut face, "key:x", &mut empty).as_deref(), Some([SMessage::BrowserKey(k), SMessage::BrowserText(t)]) if k == "x" && t == "x"));
        assert!(matches!(striawitnesscliptext_token(&mut face, "clip:text", &mut empty).as_deref(), Some([])));
        assert!(!empty);
        assert!(striawitnesscliptext_token(&mut face, "key:Ctrl+v", &mut empty).is_none());
        assert!(matches!(striawitnesscliptext_token(&mut face, "clip:empty", &mut empty).as_deref(), Some([])));
        assert!(empty);
        let errors = drive(&mut face, "at:12:0,key:Ctrl+c,ruler:35,clip:empty,key:Ctrl+v");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks, tl0.tracks);
        assert_eq!(face.state.undo_depth(), 0);
        let errors = drive(&mut face, "clip:empty,key:Ctrl+v,clip:text,key:Ctrl+v");
        assert!(errors.is_empty(), "{errors:?}");
        let v1 = &face.state.timeline.tracks[0].clips;
        assert_eq!(v1.last().map(|c| (c.src_in, c.src_out, c.at)), Some((0, 10, 35)));
        assert_eq!(face.state.undo_depth(), 1);
        assert_eq!(drive(&mut face, "clip:bogus"), vec!["bad token clip:bogus".to_string()]);
        println!("striawitnesscliptext witness: clip:empty key:Ctrl+v -> nothing; clip:text -> paste");
    }
}

// ---- STRIATRACKCUTSPLIT (LEDGER SR9435): `--do track-cut-marks:split` through the existing arg arm (named tail block) ----
#[cfg(test)]
mod striatrackcutsplit_tests {
    use super::*;

    /// With the marks at 5..20, `--do at:12:0,track-cut-marks:split` cuts V1's A at 5, drops its tail and B, and moves the
    /// clip at 25 to 10 with no error; A1 untouched.
    #[test]
    fn striatrackcutsplit_do_split() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        face.state.set_marks((Some(5), Some(20))).unwrap();
        let errors = drive(&mut face, "at:12:0,track-cut-marks:split");
        assert!(errors.is_empty(), "{errors:?}");
        let v = &tl.tracks[0].clips;
        assert_eq!(face.state.timeline.tracks[0].clips, vec![timeline_core::Clip { src_out: 18, ..v[0] }, timeline_core::Clip { at: 10, ..v[2] }]);
        assert_eq!(face.state.timeline.tracks[1], tl.tracks[1]);
        println!("striatrackcutsplit: --do track-cut-marks:split closes 5..20 on V1");
    }
}
// ---- STRIAMARKERINFO (LEDGER SR9440): the Marker ? button and the `marker-info` token (named tail block) ----

#[cfg(test)]
mod striamarkerinfo_tests {
    use super::*;

    /// STRIAMARKERINFO M3: the row carries `marker-info` labelled `Marker ?` before the help button; the token is the face's
    /// word; driven, the message row is the note and nothing is committed.
    #[test]
    fn striamarkerinfo_button_and_token() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (info, help) = (pos("marker-info").expect("a marker-info button"), pos("help").expect("a help button"));
        assert!(info < help);
        assert!(matches!(&row[info], TetraNode::Button { label, .. } if label == "Marker ?"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, "marker-info").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-info"));
        assert!(face.verb("mark"));
        let _ = face.notes.error.take();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "marker-info");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("marker-info: M1 at 00:00:00:00, 1 of 1"));
        assert_eq!(face.state.undo_depth(), depth);
        println!("striamarkerinfo witness: {}", face.message_text().unwrap_or_default());
    }
}
// ---- STRIAPLAYHEADINFO (LEDGER SR9438): the `playhead-info` button through `--do` (named tail block) ----
#[cfg(test)]
mod striaplayheadinfo_tests {
    use super::*;
    /// `--do playhead-info` names no error, adds no undo step, leaves the playhead, the selection and the document as
    /// they were, and words the clips under the playhead on the face note; the `Playhead ?` button sits before `help`.
    #[test]
    fn striaplayheadinfo_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 1).unwrap();
        f.state.seek(12);
        let errors = drive(&mut f, "playhead-info");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("playhead-info: 00:00:00:12, 2 clips: B on V1, B on A1"));
        assert_eq!((f.state.playhead, f.state.selection, f.state.undo_depth(), f.dirty()), (12, Some((0, 1)), 0, false), "a view word");
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pairs: Vec<(&str, &str)> = row.iter().map(|b| match b { TetraNode::Button { id, label, .. } => (id.as_str(), label.as_str()), _ => ("", "") }).collect();
        assert!(pairs.contains(&("playhead-info", "Playhead ?")) && pairs.last() == Some(&("help", "?")), "{pairs:?}");
    }
}
// ---- STRIASOURCESINFO (LEDGER SR9441): `--do sources-info` and the Sources ? button (named tail block) ----
#[cfg(test)]
mod striasourcesinfo_tests {
    use super::*;

    /// `--do sources-info` on the synthetic cut (A and B, 50 ticks each, both played, 25 fps) leaves the note
    /// `sources-info: 2 sources, 00:00:04:00` with no error, no undo step and the timeline unchanged; the transport's last
    /// two buttons are `sources-info`, `help`.
    #[test]
    fn striasourcesinfo_do_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "sources-info");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("sources-info: 2 sources, 00:00:04:00"));
        assert_eq!((face.state.undo_depth(), &face.state.timeline), (0, &tl));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        assert!(ids.iter().position(|x| x == "sources-info").is_some_and(|i| i < n - 1) && ids[n - 1] == "help"); // STRIASOURCELIST (SR9486): anchored on its own first word, so a later word before help does not flip it
        println!("striasourcesinfo: --do sources-info -> {:?}", face.message_text());
    }
}
// ---- STRIAPLAYAROUNDFRAMES (LEDGER SR9445): `--do play-around:<n>f` (named tail block) ----
#[cfg(test)]
mod striaplayaroundframes_tests {
    use super::*;

    /// `--do ruler:30,play-around:12f` plays 12 frames (12 ticks) before the playhead and after it (18 .. 35, clamped at
    /// the end) and comes back to 30.
    #[test]
    fn striaplayaroundframes_do_token_carries_frames() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "ruler:30,play-around:12f");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("play-around: 00:00:00:18 .. 00:00:01:10"));
        assert_eq!((face.playing, face.around()), (true, Some((35, 30))));
        assert!(drive(&mut face, "tick:100").is_empty());
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 30, None));
        println!("striaplayaroundframes: play-around:12f played 18..35 and came back to 30");
    }
}
// ---- STRIACLIPINFOHOVER (LEDGER SR9448): `move:<x>:<y>,clip-info` names the hovered clip (named tail block) ----
#[cfg(test)]
mod striaclipinfohover_tests {
    use super::*;

    /// With nothing selected, `--do move:<x>:<y>,clip-info` over B's body leaves B's `clip-info (hover)` note with no error
    /// and no undo step.
    #[test]
    fn striaclipinfohover_move_then_word() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let l = f.layout();
        let (x, y) = (l.x_of(15) as f64 + 0.5, l.tracks_y as f64 + 10.0);
        let errors = drive(&mut f, &format!("move:{x}:{y},clip-info"));
        assert!(errors.is_empty(), "{errors:?}");
        assert!(f.notes.note.as_deref().is_some_and(|n| n.starts_with("clip-info (hover): B on V1")), "{:?}", f.notes.note);
        assert_eq!((f.state.undo_depth(), f.dirty(), f.state.selection), (0, false, None), "a view word");
    }
}
// ---- STRIAMARKSINFOMORE (LEDGER SR9453): `--do marks-info` says where the playhead stands against the marks (named tail block) ----
#[cfg(test)]
mod striamarksinfomore_tests {
    use super::*;

    /// `--do marks-info` with marks (5,15) and the playhead on the out mark (15) leaves the note ending
    /// `, playhead at the out mark` (out exclusive), no error, no undo step, the playhead kept.
    #[test]
    fn striamarksinfomore_do_playhead() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.state.set_marks((Some(5), Some(15))).unwrap();
        face.state.seek(15);
        let (d0, ph0) = (face.state.undo_depth(), face.state.playhead);
        let errors = drive(&mut face, "marks-info");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.undo_depth(), face.state.playhead), (d0, ph0));
        assert_eq!(face.message_text().as_deref(), Some("marks-info: 00:00:00:05 .. 00:00:00:15, 00:00:00:10, playhead at the out mark"));
        println!("striamarksinfomore: marks-info at 15 -> {:?}", face.message_text());
    }
}
// ---- STRIAFILLGAPSBEFORE (LEDGER SR9446): `--do fill-gaps-before` and the Fill Gaps < button (named tail block) ----
#[cfg(test)]
mod striafillgapsbefore_tests {
    use super::*;

    /// `--do at:12:0,fill-gaps-before` fills the one in-edge gap on V1 (the third clip's start back to 20) with no error
    /// and the note `fill-gaps-before: 1 gap filled`; the Fill Gaps < button sits right after Fill Gaps and fires THE
    /// `fill-gaps-before` verb.
    #[test]
    fn striafillgapsbefore_do_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,fill-gaps-before");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[0].clips[2].at, 20);
        assert_eq!(face.message_text().as_deref(), Some("fill-gaps-before: 1 gap filled"));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let at = ids.iter().position(|i| i == "fill-gaps-before").expect("the Fill Gaps < button");
        assert!(ids.iter().position(|i| i == "fill-gaps").is_some_and(|f| f < at)); // SR9837 (b): after Fill Gaps, the info arcs' buttons (SR9422..SR9441) between them on the fold (round 5's relative-order precedent)
        let TetraNode::Button { id, label, action } = &row[at] else { panic!("not a button") };
        assert_eq!((id.as_str(), label.as_str()), ("fill-gaps-before", "Fill Gaps <"));
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "fill-gaps-before"));
        println!("striafillgapsbefore: --do fill-gaps-before -> at 20; button {id:?} {label:?}");
    }
}
// ---- STRIAKEYFOR (LEDGER SR9450): the Key ? button and `key-for:<word>` on the witness (named tail block) ----
#[cfg(test)]
mod striakeyfor_tests {
    use super::*;

    /// STRIAKEYFOR M3: the `key-for` button sits before `?` and sends the bare word (taken, refused true); `--do
    /// key-for:marker-clips` notes the chord through the arg arm.
    #[test]
    fn striakeyfor_button_and_arg_arm() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let pos = |w: &str| row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == w)).unwrap_or_else(|| panic!("{w} button"));
        assert!(pos("key-for") < pos("help"));
        let TetraNode::Button { label, action, .. } = &row[pos("key-for")] else { panic!("not a button") };
        assert_eq!(label, "Key ?");
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "key-for"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        drive(&mut face, "key-for:marker-clips");
        assert_eq!(face.notes.note.as_deref(), Some("key-for marker-clips: Ctrl+Alt+Shift+I"));
        assert_eq!(drive(&mut face, "key-for"), ["key-for: name a word (key-for <word>)"]); // SR9837 round seven (d1): `drive_on` takes `last_error` into its returned errors after every token, so the refusal is read there (was `face.last_error.take()` after the drive)
        assert!(!face.dirty());
        println!("striakeyfor witness: key-for:marker-clips -> {:?}", face.notes.note);
    }
}

// ---- STRIATRACKCUTSPLITDO (LEDGER SR9456): `--do track-cut-marks:split:<row>` / `:<row>:split` (named tail block) ----
#[cfg(test)]
mod striatrackcutsplitdo_tests {
    use super::*;

    /// With the marks at 5..20, `--do track-cut-marks:split:1` and `--do track-cut-marks:1:split` each cut A1's A at 5,
    /// drop its tail and B, and move the clip at 25 to 10 with no error, V1 untouched; an empty part is a bad token.
    #[test]
    fn striatrackcutsplitdo_split_and_row() {
        let (tl, src) = nle_face::synth_fixture();
        let a = &tl.tracks[1].clips;
        let want = vec![timeline_core::Clip { src_out: 18, ..a[0] }, timeline_core::Clip { at: 10, ..a[2] }];
        for script in ["track-cut-marks:split:1", "track-cut-marks:1:split"] {
            let (tl2, src2) = nle_face::synth_fixture();
            let mut face = Face::new(EditorState::new(tl2), src2, (320, 160), PixelOrder::Rgba, false);
            face.state.set_marks((Some(5), Some(20))).unwrap();
            let errors = drive(&mut face, script);
            assert!(errors.is_empty(), "{script}: {errors:?}");
            assert_eq!(face.state.timeline.tracks[1].clips, want, "{script}");
            assert_eq!(face.state.timeline.tracks[0], tl.tracks[0], "{script}");
        }
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        face.state.set_marks((Some(5), Some(20))).unwrap();
        let errors = drive(&mut face, "track-cut-marks::1,track-cut-marks:split:");
        assert_eq!(errors, vec!["bad token track-cut-marks::1".to_string(), "bad token track-cut-marks:split:".to_string()]);
        assert_eq!(face.state.timeline.tracks, tl.tracks);
        println!("striatrackcutsplitdo: --do track-cut-marks:split:1 and :1:split close 5..20 on A1");
    }
}
// ---- STRIAVIEWINFO (LEDGER SR9449): the `View ?` button (named tail block) ----

#[cfg(test)]
mod striaviewinfo_tests {
    use super::*;

    /// `View ?` sits before help and fires `view-info`: no error, and the note names the shown span and rows.
    #[test]
    fn striaviewinfo_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let pos = |w: &str| ids.iter().position(|i| i == w);
        assert!(pos("view-info").is_some_and(|i| Some(i) < pos("help")));
        let errors = drive(&mut face, "view-info");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.notes.note.as_deref(), Some("view-info: 00:00:00:00 .. 00:00:01:14, all rows, 100% of the timeline, playhead in view"));
        assert_eq!((face.state.undo_depth(), face.dirty()), (0, false));
        println!("striaviewinfo: button -> {:?}", face.notes.note);
    }
}
// ---- STRIADOCINFO (LEDGER SR9455): the Doc ? button and its `--do` token (named tail block) ----
#[cfg(test)]
mod striadocinfo_tests {
    use super::*;

    /// The transport's last three buttons are `undo-info`, `doc-info`, `help`; `--do doc-info` on a pathless face notes an
    /// untitled, never-saved document, before and after a split; nothing moves.
    #[test]
    fn striadocinfo_button_and_token() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let n = ids.len();
        { let w: Vec<String> = ["undo-info", "doc-info"].map(String::from).to_vec(); let p: Vec<usize> = w.iter().map(|x| ids.iter().position(|i| *i == *x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(ids[ids.len() - 1], "help"); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' buttons sit between them on the fold
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "doc-info").is_empty());
        assert_eq!(face.message_text().as_deref(), Some("doc-info: untitled, never saved, 6 clips on 2 tracks, ends at 00:00:01:10"));
        assert!(drive(&mut face, "at:12:0,split,doc-info").is_empty());
        assert_eq!(face.message_text().as_deref(), Some("doc-info: untitled, never saved, 7 clips on 2 tracks, ends at 00:00:01:10"));
        assert_eq!((face.state.undo_depth(), face.state.redo_depth()), (1, 0));
        println!("striadocinfo: buttons {:?}", &ids[n - 3..]);
    }
}
// ---- STRIAGAPSNOTELEN (LEDGER SR9454): the gaps:longest token (named tail block) ----
#[cfg(test)]
mod striagapsnotelen_tests {
    use super::*;

    /// `gaps:longest` rides the arg arm to `gaps longest`: the message names V1's gap of the synth fixture by length and
    /// start, with no undo step and the timeline unchanged.
    #[test]
    fn striagapsnotelen_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "gaps:longest");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("gaps: longest on V1 is 00:00:00:05 at 00:00:00:20"));
        assert_eq!((face.state.undo_depth(), face.state.timeline == tl), (0, true));
        println!("striagapsnotelen: {:?}", face.message_text());
    }
}

// ---- STRIASELECTMARKERCLIPS (LEDGER SR9463): the Select At Markers button and the `select-at-markers` token (named tail block) ----

#[cfg(test)]
mod striaselectmarkerclips_tests {
    use super::*;

    /// STRIASELECTMARKERCLIPS M3: the row carries `select-at-markers` labelled `Select At Markers` before the help button;
    /// the token is the face's word; driven after `mark` (M1 at 0), the message row counts the clips and nothing is committed.
    #[test]
    fn striaselectmarkerclips_button_and_token() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (sel, help) = (pos("select-at-markers").expect("a select-at-markers button"), pos("help").expect("a help button"));
        assert!(sel < help);
        assert!(matches!(&row[sel], TetraNode::Button { label, .. } if label == "Select At Markers"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, "select-at-markers").as_deref(), Some([SMessage::Input { text, .. }]) if text == "select-at-markers"));
        assert!(face.verb("select-at-markers"));
        assert_eq!(face.notes.error.take().as_deref(), Some("select-at-markers: no marker"));
        assert!(face.verb("mark"));
        let _ = face.notes.error.take();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "select-at-markers");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("select-at-markers: 2 clips selected"));
        assert_eq!(face.state.set, vec![(0, 0), (1, 0)]);
        assert_eq!(face.state.undo_depth(), depth);
        println!("striaselectmarkerclips witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIASELECTHERE (LEDGER SR9461): the `select-here` button through `--do` (named tail block) ----
#[cfg(test)]
mod striaselecthere_tests {
    use super::*;

    /// `--do select-here` names no error, adds no undo step, selects the clip under the playhead on both tracks (the
    /// video clip primary) and words the count on the face note; the `Sel Here` button sits before `help`.
    #[test]
    fn striaselecthere_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "select-here");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("select-here: 2 clips selected"));
        assert_eq!((f.state.selection, f.state.set.clone()), (Some((0, 0)), vec![(0, 0), (1, 0)]));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, false), "a view word");
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pairs: Vec<(&str, &str)> = row.iter().map(|b| match b { TetraNode::Button { id, label, .. } => (id.as_str(), label.as_str()), _ => ("", "") }).collect();
        assert!(pairs.contains(&("select-here", "Sel Here")) && pairs.last() == Some(&("help", "?")), "{pairs:?}");
    }
}

// ---- STRIAMARKERLIST (LEDGER SR9468): the Markers ? button and the `marker-list` token (named tail block) ----

#[cfg(test)]
mod striamarkerlist_tests {
    use super::*;

    /// STRIAMARKERLIST M3: the row carries `marker-list` labelled `Markers ?` before the help button; the token is the
    /// face's word; driven, the message row is the note and nothing is committed.
    #[test]
    fn striamarkerlist_button_and_token() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (list, help) = (pos("marker-list").expect("a marker-list button"), pos("help").expect("a help button"));
        assert!(list < help);
        assert!(matches!(&row[list], TetraNode::Button { label, .. } if label == "Markers ?"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, "marker-list").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-list"));
        assert!(face.verb("mark"));
        let _ = face.notes.error.take();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "marker-list");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("marker-list: [M1 00:00:00:00]"));
        assert_eq!(face.state.undo_depth(), depth);
        println!("striamarkerlist witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIAPLAYAROUNDTC (LEDGER SR9465): `--do play-around:HH:MM:SS:FF` (named tail block) ----
#[cfg(test)]
mod striaplayaroundtc_tests {
    use super::*;

    /// `--do ruler:30,play-around:00:00:00:12` (the token splits on `:`; the guarded arm joins the parts back) plays 12
    /// ticks before the playhead and after it (18 .. 35, clamped at the end) and comes back to 30.
    #[test]
    fn striaplayaroundtc_do_token_carries_a_timecode() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "ruler:30,play-around:00:00:00:12");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("play-around: 00:00:00:18 .. 00:00:01:10"));
        assert_eq!((face.playing, face.around()), (true, Some((35, 30))));
        assert!(drive(&mut face, "tick:100").is_empty());
        assert_eq!((face.playing, face.state.playhead, face.around()), (false, 30, None));
        println!("striaplayaroundtc: play-around:00:00:00:12 played 18..35 and came back to 30");
    }
}
// ---- STRIATRACKINFOHOVER (LEDGER SR9467): `track-info` on the row under the pointer through `--do` (named tail block) ----
#[cfg(test)]
mod striatrackinfohover_tests {
    use super::*;
    /// `--do move:<x>:<y>,track-info` with nothing selected and the pointer on an A1 clip notes A1 under the hover head.
    #[test]
    fn striatrackinfohover_move_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let (x, y) = f.layout().point(1, 5);
        let errors = drive(&mut f, &format!("move:{x}:{y},track-info"));
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("track-info (hover): A1, 3 clips, 00:00:00:00 .. 00:00:01:10, 1 gap")); // SR9837 (b): the track-info gap count legitimately changed it on the fold; was: Some("track-info (hover): A1, 3 clips, 00:00:00:00 .. 00:00:01:10")
        assert_eq!(f.state.undo_depth(), 0, "a view word");
    }
}
// ---- STRIAWORDS (LEDGER SR9471): the Words ? button and `words:<text>` on the witness (named tail block) ----
#[cfg(test)]
mod striawords_tests {
    use super::*;

    /// STRIAWORDS M3: the `words` button sits before `?` and sends the bare word (the count note); `--do words:zoom`
    /// lists the zoom words with their first keys through the arg arm.
    #[test]
    fn striawords_button_and_arg_arm() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let pos = |w: &str| row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == w)).unwrap_or_else(|| panic!("{w} button"));
        assert!(pos("words") < pos("help"));
        let TetraNode::Button { label, action, .. } = &row[pos("words")] else { panic!("not a button") };
        assert_eq!(label, "Words ?");
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "words"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        drive(&mut face, "words:zoom");
        assert_eq!(face.notes.note.as_deref(), Some("words zoom: zoom- (-), zoom+ (+), zoom-fit (\\), zoom-sel (|), zoom0 (0)")); // STRIAKEYSDEFAULT (SR1312): zoom0's 0 key legitimately changed it; SR9837 (b): SR907 STRIAZOOMFITKEYS' two key rows legitimately changed it on the fold; was: Some("words zoom: zoom- (-), zoom+ (+)")
        drive(&mut face, "words");
        assert_eq!(face.notes.note.as_deref(), Some(format!("words: {} words, {} key actions, try words <text>", nle_face::VERBS.len(), nle_face::KEYS.iter().map(|k| k.1).enumerate().filter(|&(i, a)| !nle_face::VERBS.contains(&a) && !nle_face::KEYS[..i].iter().any(|k| k.1 == a)).count()).as_str()));
        assert!(!face.dirty());
        println!("striawords witness: words:zoom -> zoom- (-), zoom+ (+)");
    }
}
// ---- STRIAMARKEREVERY (LEDGER SR9459): the Mark /10s button and the marker-every:<n> token (named tail block) ----

#[cfg(test)]
mod striamarkerevery_tests {
    use super::*;

    /// STRIAMARKEREVERY M3: the Mark /10s button sits before `?` and fires `marker-every 10`; `marker-every:1` on the
    /// witness marks 0 and 25 (end 35) with no error; the bare word is refused naming the range.
    #[test]
    fn striamarkerevery_button_and_token() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let help = row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "help")).expect("a help button");
        let at = row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "marker-every 10")).expect("a marker-every button");
        assert!(at < help, "Mark /10s before help");
        assert!(matches!(&row[at], TetraNode::Button { label, .. } if label == "Mark /10s"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "marker-every:1"), Vec::<String>::new());
        assert_eq!(markers_json(&face), r#","markers":[{"t":0,"name":"M1"},{"t":25,"name":"M2"}]"#);
        assert_eq!(drive(&mut face, "marker-every"), vec![format!("marker-every: {}", timeline_core::editor::MARKER_EVERY_FORMS)]); // STRIAMARKEREVERYTC (SR9489): the refusal names all three forms
        println!("striamarkerevery witness: {}", markers_json(&face));
    }
}

// ---- STRIASELECTVIEW (LEDGER SR9473): the `Select View` button (named tail block) ----

#[cfg(test)]
mod striaselectview_tests {
    use super::*;

    /// `Select View` sits before help and fires `select-view`: no error, all six clips of the default view selected.
    #[test]
    fn striaselectview_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let pos = |w: &str| ids.iter().position(|i| i == w);
        assert!(pos("select-view").is_some_and(|i| Some(i) < pos("help")));
        let errors = drive(&mut face, "select-view");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.notes.note.as_deref(), Some("select-view: 6 clips selected"));
        assert_eq!((face.state.set.len(), face.state.undo_depth(), face.dirty()), (6, 0, false));
        println!("striaselectview: button -> {:?}", face.notes.note);
    }
}
// ---- STRIADRAGNOTE (LEDGER SR9466): a drag's note survives the `release` token's trailing click (named tail block) ----
#[cfg(test)]
mod striadragnote_tests {
    use super::*;

    /// NLE2B's gesture (`at:12:0,press:81:100,move:105:100,release`: B's in handle 3 ticks right) leaves the note
    /// `trim: B in by +00:00:00:03, duration 00:00:00:07` (SR10228: the length it lands) past `release`'s BrowserClick,
    /// with no error; the next input (`zoom+`) clears it. SR10224: was
    /// `ruler:0`, a bare BrowserClick, which on a face whose surface sends buttons is a release's twin and no taken input
    /// (STRIANOTEONE SR9243; it does not seek there either), so it no longer clears the note.
    #[test]
    fn striadragnote_release_token_keeps_the_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,press:81:100,move:105:100,release");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.notes.note.as_deref(), Some("trim: B in by +00:00:00:03, duration 00:00:00:07"));
        assert!(drive(&mut face, "zoom+").is_empty());
        assert_eq!(face.notes.note, None, "the next input clears it");
        println!("striadragnote: release token -> trim: B in by +00:00:00:03, duration 00:00:00:07 kept; zoom+ clears it");
    }
}
// ---- STRIADOCINFOPATH (LEDGER SR9475): the `doc-info:<arg>` token (named tail block) ----
#[cfg(test)]
mod striadocinfopath_tests {
    use super::*;

    /// `--do doc-info:path` on a pathless face notes `untitled, no path`; `doc-info:x` refuses by name; nothing moves.
    #[test]
    fn striadocinfopath_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "doc-info:path").is_empty());
        assert_eq!(face.message_text().as_deref(), Some("doc-info: untitled, no path"));
        assert_eq!(drive(&mut face, "doc-info:x"), vec!["doc-info: 'x' is not path".to_string()]);
        assert_eq!(face.state.timeline, tl);
        assert_eq!((face.state.undo_depth(), face.state.redo_depth()), (0, 0));
        println!("striadocinfopath: token carried");
    }
}
// ---- STRIAGAPLONGEST (LEDGER SR9476): the Longest Gap button (named tail block) ----
#[cfg(test)]
mod striagaplongest_tests {
    use super::*;

    /// The transport carries a `Longest Gap` button firing `gap-longest`; on the synth fixture (V1 and A1 each empty
    /// 20..25) the message names V1's gap and the playhead lands on its start, with no undo step and the timeline unchanged.
    #[test]
    fn striagaplongest_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let hit = row.iter().find_map(|b| match b { TetraNode::Button { id, label, action: SMessage::Input { target, text } } if id == "gap-longest" => Some((label.as_str(), target.as_str(), text.as_str())), _ => None });
        assert_eq!(hit, Some(("Longest Gap", SURFACE, "gap-longest")));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "gap-longest");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("gap-longest: gap 00:00:00:20 - 00:00:01:00"));
        assert_eq!((face.state.playhead, face.state.undo_depth(), face.state.timeline == tl), (20, 0, true));
        println!("striagaplongest: {:?}", face.message_text());
    }
}
// ---- STRIAFILLGAPSPARTIAL (LEDGER SR9470): `--do fill-gaps:partial` through the arg arm (named tail block) ----
#[cfg(test)]
mod striafillgapspartial_tests {
    use super::*;

    /// `--do at:12:0,fill-gaps:partial` fills V1's one gap (B's end to 25) with no error and the note `fill-gaps: 1 gap
    /// filled`; `fill-gaps:bogus` reports `fill-gaps: 'bogus' is not partial`.
    #[test]
    fn striafillgapspartial_do_partial() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,fill-gaps:bogus");
        assert_eq!(errors, vec!["fill-gaps: 'bogus' is not partial".to_string()]);
        let errors = drive(&mut face, "fill-gaps:partial");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[0].clips[1].end(), 25);
        assert_eq!(face.message_text().as_deref(), Some("fill-gaps: 1 gap filled"));
        println!("striafillgapspartial: --do fill-gaps:partial -> end 25; bogus refused by name");
    }
}
// ---- STRIATRACKLIST (LEDGER SR9487): `track-list` through `--do` (named tail block) ----
#[cfg(test)]
mod striatracklist_tests {
    use super::*;

    /// `--do track-list` notes every track: V1 then A1, three clips each; a view word, no undo step.
    #[test]
    fn striatracklist_do_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "track-list");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("track-list: V1 3 clips, A1 3 clips"));
        assert_eq!(f.state.undo_depth(), 0, "a view word");
    }
}
// ---- STRIASELECTIONLIST (LEDGER SR9488): the `selection-list` button through `--do` (named tail block) ----
#[cfg(test)]
mod striaselectionlist_tests {
    use super::*;
    /// `--do selection-list` names no error and changes nothing; the `Selection List` button sits before `help`.
    #[test]
    fn striaselectionlist_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 0).unwrap();
        let before = f.state.clone();
        let errors = drive(&mut f, "selection-list");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.state, before, "a view word: no edit, no step");
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pairs: Vec<(&str, &str)> = row.iter().map(|b| match b { TetraNode::Button { id, label, .. } => (id.as_str(), label.as_str()), _ => ("", "") }).collect();
        let at = pairs.iter().position(|p| *p == ("selection-list", "Selection List")).expect("the Selection List button");
        assert!(at < pairs.len() - 1 && pairs.last() == Some(&("help", "?")), "{pairs:?}");
    }
}
// ---- STRIASOURCELIST (LEDGER SR9486): `--do source-list` and the Source List button (named tail block) ----
#[cfg(test)]
mod striasourcelist_tests {
    use super::*;

    /// `--do source-list` on the synthetic cut (A on 4 clips, B on 2, over both tracks) leaves the note
    /// `source-list: A 4 clips, B 2 clips` with no error, no undo step and the timeline unchanged; the transport's
    /// `source-list` button sits after `sources-info` and before `help`.
    #[test]
    fn striasourcelist_do_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "source-list");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("source-list: A 4 clips, B 2 clips"));
        assert_eq!((face.state.undo_depth(), &face.state.timeline), (0, &tl));
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let at = |w: &str| ids.iter().position(|x| x == w);
        assert!(at("sources-info") < at("source-list") && at("source-list") < at("help") && at("sources-info").is_some());
        println!("striasourcelist: --do source-list -> {:?}", face.message_text());
    }
}
// ---- STRIAVIEWSELECTION (LEDGER SR9490): the `View Selection` button (named tail block) ----

#[cfg(test)]
mod striaviewselection_tests {
    use super::*;

    /// `View Selection` sits before help and fires `view-selection`: at 32 px per tick with (1,2) [25,35) selected the
    /// page starts at 25, the playhead stays at 0, no error.
    #[test]
    fn striaviewselection_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let pos = |w: &str| ids.iter().position(|i| i == w);
        assert!(pos("view-selection").is_some_and(|i| Some(i) < pos("help")));
        face.state.zoom = 32;
        face.state.select(1, 2).unwrap();
        let errors = drive(&mut face, "view-selection");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.notes.note.as_deref(), Some("view-selection: showing 00:00:01:00 .. 00:00:01:09, row 2"));
        assert_eq!((face.layout().t0, face.state.playhead, face.state.undo_depth(), face.dirty()), (25, 0, 0, false));
        println!("striaviewselection: button -> {:?}", face.notes.note);
    }
}
// ---- STRIACLIPLIST (LEDGER SR9485): the `Clips ?` button through `--do` (named tail block) ----
#[cfg(test)]
mod striacliplist_tests {
    use super::*;

    /// `--do clip-list` lists the clips around the playhead with no error and no undo step; `Clips ?` sits after `Clip ?`
    /// and before `help`.
    #[test]
    fn striacliplist_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "clip-list");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(f.notes.note.as_deref().is_some_and(|n| n.starts_with("clip-list: V1: [A")), "{:?}", f.notes.note);
        assert_eq!((f.state.undo_depth(), f.dirty(), f.state.selection), (0, false, None), "a view word");
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pairs: Vec<(&str, &str)> = row.iter().map(|b| match b { TetraNode::Button { id, label, .. } => (id.as_str(), label.as_str()), _ => ("", "") }).collect();
        let at = |p: (&str, &str)| pairs.iter().position(|q| *q == p);
        assert!(at(("clip-info", "Clip ?")).is_some() && at(("clip-info", "Clip ?")) < at(("clip-list", "Clips ?")) && at(("clip-list", "Clips ?")) < at(("help", "?")), "{pairs:?}");
    }
}
// ---- STRIAMARKEREVERYTC (LEDGER SR9489): the marker-every:<timecode> and marker-every:<n>f tokens (named tail block) ----

#[cfg(test)]
mod striamarkereverytc_tests {
    use super::*;

    /// STRIAMARKEREVERYTC M3: `marker-every:00:00:01:00` (five `:` parts joined back) marks 0 and 25 (end 35) with no
    /// error; `marker-every:12f` (the one-argument arm) adds 12 and 24.
    #[test]
    fn striamarkereverytc_timecode_and_frames_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "marker-every:00:00:01:00"), Vec::<String>::new());
        assert_eq!(markers_json(&face), r#","markers":[{"t":0,"name":"M1"},{"t":25,"name":"M2"}]"#);
        assert_eq!(drive(&mut face, "marker-every:12f"), Vec::<String>::new());
        let ats: Vec<i64> = face.state.timeline.markers.iter().map(|m| m.at).collect();
        assert_eq!(ats, vec![0, 12, 24, 25]);
        println!("striamarkereverytc witness: {}", markers_json(&face));
    }
}
// ---- STRIASELECTHEREKIND (LEDGER SR9496): `select-here:video|audio` through `--do` (named tail block) ----
#[cfg(test)]
mod striaselectherekind_tests {
    use super::*;

    /// `--do select-here:audio` names no error, adds no undo step and selects only the A1 clip under the playhead;
    /// `select-here:up` words the refusal.
    #[test]
    fn striaselectherekind_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "select-here:audio");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("select-here audio: 1 clip selected"));
        assert_eq!((f.state.selection, f.state.set.clone()), (Some((1, 0)), vec![(1, 0)]));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, false), "a view word");
        assert_eq!(drive(&mut f, "select-here:up"), vec![String::from("select-here: 'up' is not video or audio")]);
    }
}
// ---- STRIAMARKERRENUMBER (LEDGER SR9494): the Renumber Markers button and the marker-renumber token (named tail block) ----

#[cfg(test)]
mod striamarkerrenumber_tests {
    use super::*;

    /// STRIAMARKERRENUMBER M3: the Renumber Markers button sits before `?` and fires `marker-renumber`; the bare token on a
    /// fresh witness is refused `no marker`; M4 at 0 and M2 at 12 read M1 and M2 after it with no error; again is refused.
    #[test]
    fn striamarkerrenumber_button_and_token() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let help = row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "help")).expect("a help button");
        let at = row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "marker-renumber")).expect("a marker-renumber button");
        assert!(at < help, "Renumber Markers before help");
        assert!(matches!(&row[at], TetraNode::Button { label, .. } if label == "Renumber Markers"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "marker-renumber"), vec!["marker-renumber: no marker".to_string()]);
        face.state.timeline = face.state.timeline.mark(0, "M4").unwrap().mark(12, "M2").unwrap();
        assert_eq!(drive(&mut face, "marker-renumber"), Vec::<String>::new());
        assert_eq!(markers_json(&face), r#","markers":[{"t":0,"name":"M1"},{"t":12,"name":"M2"}]"#);
        assert_eq!(drive(&mut face, "marker-renumber"), vec!["marker-renumber: the 2 auto-named markers already run M1 to M2 in time order".to_string()]);
        println!("striamarkerrenumber witness: {}", markers_json(&face));
    }
}
// ---- STRIAGAPSHORTEST (LEDGER SR9499): the Shortest Gap button (named tail block) ----
#[cfg(test)]
mod striagapshortest_tests {
    use super::*;

    /// The transport carries a `Shortest Gap` button firing `gap-shortest`; on the synth fixture with V1's gaps 10..15
    /// and 25..32 the message names the shorter one and the playhead lands on its start, with no undo step and the
    /// timeline unchanged.
    #[test]
    fn striagapshortest_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let hit = row.iter().find_map(|b| match b { TetraNode::Button { id, label, action: SMessage::Input { target, text } } if id == "gap-shortest" => Some((label.as_str(), target.as_str(), text.as_str())), _ => None });
        assert_eq!(hit, Some(("Shortest Gap", SURFACE, "gap-shortest")));
        let (mut tl, src) = nle_face::synth_fixture();
        tl.tracks[0].clips[1].at = 15;
        tl.tracks[0].clips[2].at = 32;
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "gap-shortest");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("gap-shortest: gap 00:00:00:10 - 00:00:00:15"));
        assert_eq!((face.state.playhead, face.state.undo_depth(), face.state.timeline == tl), (10, 0, true));
        println!("striagapshortest: {:?}", face.message_text());
    }
}

// ---- STRIAFILLGAPPARTIAL (LEDGER SR9498): `--do fill-gap:partial` through the arg arm (named tail block) ----
#[cfg(test)]
mod striafillgappartial_tests {
    use super::*;

    /// `--do at:12:0,fill-gap:partial` puts the clicked B's out edge on the next clip's start (25) with no error;
    /// `fill-gap:bogus` reports `fill-gap: 'bogus' is not partial`.
    #[test]
    fn striafillgappartial_do_partial() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,fill-gap:bogus");
        assert_eq!(errors, vec!["fill-gap: 'bogus' is not partial".to_string()]);
        let errors = drive(&mut face, "fill-gap:partial");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[0].clips[1].end(), 25);
        println!("striafillgappartial: --do fill-gap:partial -> end 25; bogus refused by name");
    }
}

// ---- STRIADRAGLIVE (LEDGER SR9491): the live drag line through the witness tokens (named tail block) ----
#[cfg(test)]
mod striadraglive_tests {
    use super::*;

    /// NLE2B's gesture held (`at:12:0,press:81:100,move:105:100`: B's in handle 3 ticks right) reads
    /// `trim: B in by +00:00:00:03, duration 00:00:00:07 ..` with no error and nothing committed; `release` leaves the same
    /// line without ` ..` (SR10228: the length it lands).
    #[test]
    fn striadraglive_move_token_shows_the_live_line() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,press:81:100,move:105:100");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.notes.note.as_deref(), face.state.undo_depth()), (Some("trim: B in by +00:00:00:03, duration 00:00:00:07 .."), 0));
        assert!(drive(&mut face, "release").is_empty());
        assert_eq!(face.notes.note.as_deref(), Some("trim: B in by +00:00:00:03, duration 00:00:00:07"));
        println!("striadraglive: press,move -> trim: B in by +00:00:00:03, duration 00:00:00:07 ..; release -> trim: B in by +00:00:00:03, duration 00:00:00:07");
    }
}
// ---- STRIATRANSITIONPICK (LEDGER SR9497): the `transition-pick` word and its button through `--do` (named tail block) ----
#[cfg(test)]
mod striatransitionpick_tests {
    use super::*;
    use timeline_core::TransitionKind;
    /// `--do transition-pick:3` selects the third transition of the listed track; the bare word is one refusal naming the
    /// count; the `Pick Transition` button sends `transition-pick 1` and sits before `help`.
    #[test]
    fn striatransitionpick_button() {
        let (tl, src) = nle_face::synth_fixture();
        let three = tl.add_transition_from_black(0, 0, TransitionKind::Dissolve, 4).unwrap().add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap().add_transition_to_black(0, 35, TransitionKind::Dissolve, 4).unwrap();
        let mut f = Face::new(EditorState::new(three), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "transition-pick");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("V1 has 3 transitions"), "{errors:?}");
        let errors = drive(&mut f, "transition-pick:3");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((f.state.transition, f.state.selection, f.state.undo_depth()), (Some((0, 2)), None, 0));
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let at = row.iter().position(|b| matches!(b, TetraNode::Button { id, label, action: SMessage::Input { text, .. } } if id == "transition-pick" && label == "Pick Transition" && text == "transition-pick 1")).expect("the Pick Transition button");
        let help = row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "help")).expect("the help button");
        assert!(at < help, "before help");
    }
}
// ---- STRIAKEYOF (LEDGER SR9502): the Key Of ? button and `key-of:<key name>` on the witness (named tail block) ----
#[cfg(test)]
mod striakeyof_tests {
    use super::*;

    /// STRIAKEYOF M3: the `key-of` button sits before `?` and sends the bare word (taken, refused true); `--do
    /// key-of:Ctrl+Alt+Shift+I` and `--do key-of:Space` note the action and its phrase through the arg arm.
    #[test]
    fn striakeyof_button_and_arg_arm() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let pos = |w: &str| row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == w)).unwrap_or_else(|| panic!("{w} button"));
        assert!(pos("key-of") < pos("help"));
        let TetraNode::Button { label, action, .. } = &row[pos("key-of")] else { panic!("not a button") };
        assert_eq!(label, "Key Of ?");
        let SMessage::Input { target, text } = action else { panic!("not an Input") };
        assert_eq!((target.as_str(), text.as_str()), (SURFACE, "key-of"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        drive(&mut face, "key-of:Ctrl+Alt+Shift+I");
        assert_eq!(face.notes.note.as_deref(), Some("key-of Ctrl+Alt+Shift+I: marker-clips (drop a marker at every clip start)"));
        drive(&mut face, "key-of:Space");
        assert_eq!(face.notes.note.as_deref(), Some("key-of Space: play (play / pause)"));
        assert_eq!(drive(&mut face, "key-of"), ["key-of: name a key (key-of <key name>)"]); // SR9837 round seven (d1): `drive_on` takes `last_error` into its returned errors after every token, so the refusal is read there (was `face.last_error.take()` after the drive)
        assert!(!face.dirty());
        println!("striakeyof witness: key-of:Space -> {:?}", face.notes.note);
    }
}
// ---- STRIACLIPBOARDNOTE (LEDGER SR9501): the Clipboard ? button and the `clipboard-info` `--do` word (named tail block) ----

#[cfg(test)]
mod striaclipboardnote_tests {
    use super::*;

    /// `--do clipboard-info` on an empty clipboard notes `empty`; `at:12:0,copy,clipboard-info` notes B off V1 (10 ticks);
    /// the word edits nothing and its button sits before the help button.
    #[test]
    fn striaclipboardnote_witness_copy_then_note() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "clipboard-info").is_empty());
        assert_eq!(face.notes.note.as_deref(), Some("clipboard-info: empty"));
        let errors = drive(&mut face, "at:12:0,copy,clipboard-info");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.notes.note.as_deref(), Some("clipboard-info: 1 clip from V1, 00:00:00:10"));
        assert_eq!((face.state.timeline.clone(), face.state.undo_depth(), face.notes.error.clone()), (tl0, 0, None));
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let words: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { action: SMessage::Input { text, .. }, .. } => Some(text.clone()), _ => None }).collect();
        let c = words.iter().position(|w| w == "clipboard-info").expect("clipboard-info");
        assert!(c < words.iter().position(|w| w == "help").expect("help"));
        println!("striaclipboardnote witness: {:?}", face.notes.note);
    }
}
// ---- STRIASELECTSAMEFAMILY (LEDGER SR9503): `--do select-same-attrs:<family>` (named tail block) ----
#[cfg(test)]
mod striaselectsamefamily_tests {
    use super::*;

    /// `--do at:12:0,select-same-attrs:gain` selects the clicked clip and every clip with its gain through the arg arm,
    /// no error, the note naming the family.
    #[test]
    fn striaselectsamefamily_do_family() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,select-same-attrs:gain");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(face.message_text().is_some_and(|m| m.starts_with("select-same-attrs gain: ")), "{:?}", face.message_text());
        println!("striaselectsamefamily: --do select-same-attrs:gain -> {:?}", face.message_text());
    }
}

// ---- STRIADESELECTTRACK (LEDGER SR9506): `deselect-track` through `--do` (named tail block) ----
#[cfg(test)]
mod striadeselecttrack_tests {
    use super::*;

    /// `--do deselect-track` after select-all drops V1's three clips and keeps A1's; a view word, no undo step.
    #[test]
    fn striadeselecttrack_do_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select_all();
        let errors = drive(&mut f, "deselect-track");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("deselect-track: 3 clips on V1 dropped, 3 kept"));
        assert_eq!(f.state.set, vec![(1, 0), (1, 1), (1, 2)]);
        assert_eq!(f.state.undo_depth(), 0, "a view word");
    }
}

// ---- STRIACLIPPICK (LEDGER SR9509): the `Pick Clip` button and `clip-pick:<n>` through `--do` (named tail block) ----
#[cfg(test)]
mod striaclippick_tests {
    use super::*;

    /// `--do clip-pick:2` selects V1's second clip with no error and no undo step; the `Pick Clip` button (id
    /// `clip-pick`, text `clip-pick 1`) sits after `Clips ?` and before `help`, and its text is taken.
    #[test]
    fn striaclippick_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "clip-pick:2");
        assert!(errors.is_empty(), "{errors:?}");
        assert!(f.notes.note.as_deref().is_some_and(|n| n.starts_with("clip-pick: B on V1")), "{:?}", f.notes.note);
        assert_eq!((f.state.selection, f.state.undo_depth(), f.dirty()), (Some((0, 1)), 0, false), "a view word");
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pairs: Vec<(&str, &str)> = row.iter().map(|b| match b { TetraNode::Button { id, label, .. } => (id.as_str(), label.as_str()), _ => ("", "") }).collect();
        let at = |p: (&str, &str)| pairs.iter().position(|q| *q == p);
        assert!(at(("clip-list", "Clips ?")).is_some() && at(("clip-list", "Clips ?")) < at(("clip-pick", "Pick Clip")) && at(("clip-pick", "Pick Clip")) < at(("help", "?")), "{pairs:?}");
        let text = row.iter().find_map(|b| match b { TetraNode::Button { id, action: SMessage::Input { text, .. }, .. } if id == "clip-pick" => Some(text.clone()), _ => None });
        assert_eq!(text.as_deref(), Some("clip-pick 1"));
        assert!(f.verb("clip-pick 1") && f.notes.error.is_none() && f.state.selection == Some((0, 0)));
    }
}

// ---- STRIASOURCESELECT (LEDGER SR9510): `--do source-select:<name>` and the Select Source button (named tail block) ----
#[cfg(test)]
mod striasourceselect_tests {
    use super::*;

    /// `--do source-select:B` on the synthetic cut (B on (0,1) and (1,1)) selects both, primary (0,1), with the note
    /// `source-select B: 2 clips selected`, no error, no undo step and the timeline unchanged; the bare word is the usage
    /// line; the transport's `source-select` button sits after `source-list` and before `help`.
    #[test]
    fn striasourceselect_do_select() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "source-select:B");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("source-select B: 2 clips selected"));
        assert_eq!((face.state.selection, face.state.set.clone()), (Some((0, 1)), vec![(0, 1), (1, 1)]));
        assert_eq!((face.state.undo_depth(), &face.state.timeline), (0, &tl));
        let errors = drive(&mut face, "source-select");
        assert_eq!(errors, vec!["source-select: usage: source-select <name>".to_string()]);
        assert_eq!(face.state.set, vec![(0, 1), (1, 1)]);
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let ids: Vec<String> = row.iter().filter_map(|b| match b { TetraNode::Button { id, .. } => Some(id.clone()), TetraNode::TextField { id, .. } if id == nle_face::HELP_FIELD => None, _ => panic!("not a button") }).collect();
        let at = |w: &str| ids.iter().position(|x| x == w);
        assert!(at("source-list").is_some() && at("source-list") < at("source-select") && at("source-select") < at("help"));
        println!("striasourceselect: --do source-select:B -> {:?}", face.state.set);
    }
}

// ---- STRIAMARKERPICK (LEDGER SR9511): the Pick Marker button and the `marker-pick:<n>` token (named tail block) ----

#[cfg(test)]
mod striamarkerpick_tests {
    use super::*;

    /// STRIAMARKERPICK M3: the row carries id `marker-pick` labelled `Pick Marker`, sending `marker-pick 1`, before the help
    /// button; `marker-pick:2` is the face's `marker-pick 2`; driven, the playhead lands on the marker and the message row
    /// is the marker-info note, nothing committed.
    #[test]
    fn striamarkerpick_button_and_token() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (pick, help) = (pos("marker-pick 1").expect("a marker-pick button"), pos("help").expect("a help button"));
        assert!(pick < help);
        assert!(matches!(&row[pick], TetraNode::Button { id, label, .. } if id == "marker-pick" && label == "Pick Marker"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, "marker-pick:2").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-pick 2"));
        assert!(matches!(token(&mut face, "marker-pick").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-pick"));
        face.state.timeline = face.state.timeline.mark(10, "M1").unwrap().mark(20, "M2").unwrap();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "marker-pick:2");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 20);
        assert_eq!(face.message_text().as_deref(), Some("marker-info: M2 at 00:00:00:20, 2 of 2"));
        assert_eq!(face.state.undo_depth(), depth);
        println!("striamarkerpick witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIASELECTKIND (LEDGER SR9505): `select-video` / `select-audio` through `--do` (named tail block) ----
#[cfg(test)]
mod striaselectkind_tests {
    use super::*;

    /// `--do select-video` selects V1's three clips (the audio track untouched); a view word, no undo step.
    #[test]
    fn striaselectkind_do_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "select-video");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("select-video: 3 clips selected on 1 track"));
        assert_eq!(f.state.set, vec![(0, 0), (0, 1), (0, 2)]);
        assert_eq!(f.state.undo_depth(), 0, "a view word");
        let errors = drive(&mut f, "select-audio");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.state.set, vec![(1, 0), (1, 1), (1, 2)]);
    }
}

// ---- STRIABINDRAG (LEDGER SR9981): a bin row dragged onto the tracks through the existing bin tokens (named tail block) ----
#[cfg(test)]
mod striabindrag_tests {
    use super::*;
    use timeline_core::{Clip, Mode, SourceId};

    /// `binpress` on row B, `binmove` / `binrelease` above the bin (a negative y: the tracks Surface above it) at V1's
    /// tick 10: B 0..50 inserted at 10 on V1 and A1, one undo step; no new token.
    #[test]
    fn striabindrag_bin_tokens_carry_onto_the_tracks() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2);
        let th = face.canvas.1 as f64;
        let (x, yt) = face.layout().point(0, 10);
        let yb = timeline_core::view::bin_point(1).1;
        let script = format!("binpress:{x}:{yb},binmove:{x}:{},binrelease:{x}:{}", yt - th, yt - th);
        let errors = drive(&mut face, &script);
        assert!(errors.is_empty(), "{errors:?}");
        let c = Clip::new(SourceId(1), 0, 50, 10);
        assert_eq!(face.state.timeline, tl0.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c)); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert_eq!(face.state.undo_depth(), 1);
        println!("striabindrag witness: --split --bin --do {script} -> B 0..50 at 10 on V1 and A1");
    }
}

// ---- STRIAFACENOTEUSERS (LEDGER SR9938): the marker words' success line is the witness's note (named tail block) ----
#[cfg(test)]
mod striafacenoteusers_tests {
    use super::*;

    /// `mark` leaves no error and the line carries `"note":"marked M1 at 00:00:00:00"`; `unmark` with no marker is an error.
    #[test]
    fn striafacenoteusers_witness_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "mark"), Vec::<String>::new());
        assert_eq!(note_json(&face), r#","note":"marked M1 at 00:00:00:00""#);
        assert_eq!(drive(&mut face, "unmark,unmark"), vec!["unmark: no marker at 00:00:00:00".to_string()]);
        assert_eq!(note_json(&face), "");
        println!("striafacenoteusers witness: mark -> note; unmark of nothing -> errors");
    }
}

// ---- STRIAFACENOTEJOBS (LEDGER SR10033): a job's success line is the witness's note (named tail block) ----
#[cfg(test)]
mod striafacenotejobs_tests {
    use super::*;

    /// `loudness,wait:loudness` leaves no error (its progress and reading lines are notes) and the line carries
    /// `"note":"loudness: ..."`; `proxy` with no clip selected stays an error.
    #[test]
    fn striafacenotejobs_witness_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "loudness,wait:loudness"), Vec::<String>::new());
        assert!(note_json(&face).starts_with(r#","note":"loudness: "#), "{}", note_json(&face));
        assert_eq!(drive(&mut face, "proxy"), vec!["proxy: no clip selected".to_string()]);
        println!("striafacenotejobs witness: loudness -> {}; proxy of nothing -> errors", note_json(&face));
    }
}

// ---- STRIAFACENOTEUNDO (LEDGER SR10044): the count jump's landing line is the witness's note (named tail block) ----
#[cfg(test)]
mod striafacenoteundo_tests {
    use super::*;

    /// `undo:1` that lands leaves no error and the line on the note; `undo:1` on an empty stack is an error, no note.
    #[test]
    fn striafacenoteundo_witness_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut f, "at:12:0,split,undo:1"), Vec::<String>::new());
        assert_eq!(f.notes.note.as_deref(), Some("undo 1: back to before \"split\" (0 back, 1 forward)")); // SR10044's fold line: SR9934's depths ride the note
        assert_eq!(drive(&mut f, "undo:1"), vec!["undo: nothing to undo".to_string()]);
        assert_eq!(f.notes.note.as_deref(), None);
        println!("striafacenoteundo witness: undo:1 landing -> note; undo:1 of nothing -> errors");
    }
}

// ---- STRIAFACENOTEHISTORY (LEDGER SR10051): the history line is the witness's note (named tail block) ----
#[cfg(test)]
mod striafacenotehistory_tests {
    use super::*;

    /// `history` leaves no error and its line on the note; `history:x` is an error and leaves no note.
    #[test]
    fn striafacenotehistory_witness_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut f, "at:12:0,split,history"), Vec::<String>::new());
        assert_eq!(f.notes.note.as_deref(), Some("history: 1 split"));
        assert_eq!(drive(&mut f, "history:x"), vec!["history: \"x\" is not a count 1..=256".to_string()]);
        assert_eq!(f.notes.note.as_deref(), None);
        println!("striafacenotehistory witness: history -> note; history:x -> errors");
    }
}

// ---- STRIAFACENOTEAUTOSAVE (LEDGER SR10053): the open-time autosave offer is the witness's note (named tail block) ----
#[cfg(test)]
mod striafacenoteautosave_tests {
    use super::*;

    /// A newer `<stem>.autosave.edl` is offered at open on the note (no error); the `recover` token is a taken input, so it
    /// clears the note, applies the autosave in one step and leaves no error.
    #[test]
    fn striafacenoteautosave_witness_note() {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("striafacenoteautosave-witness");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("cut.edl");
        let (tl, src) = nle_face::synth_fixture();
        std::fs::write(&doc, edl::write(&tl, "cut").unwrap()).unwrap();
        std::fs::write(nle_face::autosave_path(&doc), edl::write(&tl.split(0, 15).unwrap(), "cut").unwrap()).unwrap();
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::File::options().write(true).open(&doc).unwrap().set_modified(past).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(doc.as_path()));
        assert_eq!(face.notes.error, None);
        assert_eq!(note_json(&face), r#","note":"autosave: cut.autosave.edl is newer than cut.edl; the word recover loads it""#);
        assert_eq!(drive(&mut face, "recover"), Vec::<String>::new());
        assert_eq!(note_json(&face), "", "the taken input cleared the offer");
        assert_eq!(face.state.undo_depth(), 1, "recover is one step");
        let _ = std::fs::remove_dir_all(&dir);
        println!("striafacenoteautosave witness: the offer on the note at open; recover clears it with no error");
    }
}

// ---- STRIATITLEINKFIELD (LEDGER SR9976): the Ink Field button and `--do title-ink-edit` (named tail block) ----
#[cfg(test)]
mod striatitleinkfield_tests {
    use super::*;

    /// The row carries `title-ink-edit` / `Ink Field` before the help button; `--do title:Hello,title-ink-edit` opens the
    /// entry line holding `title-style ink=FFFFFF ` (the default ink) with nothing committed by the press.
    #[test]
    fn striatitleinkfield_button_opens_entry() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (at, help) = (pos("title-ink-edit").expect("a title-ink-edit button"), pos("help").expect("a help button"));
        assert!(at < help);
        assert!(matches!(&row[at], TetraNode::Button { id, label, .. } if id == "title-ink-edit" && label == "Ink Field"));
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "title:Hello");
        assert!(errors.is_empty(), "{errors:?}");
        let depth = f.state.undo_depth();
        let errors = drive(&mut f, "title-ink-edit");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.entry(), Some("title-style ink=FFFFFF "));
        assert_eq!(f.state.undo_depth(), depth, "the press commits nothing");
    }
}

// ---- STRIATITLESIZEFIELD (LEDGER SR9940): the Size Field button and `--do title-size-edit` (named tail block) ----
#[cfg(test)]
mod striatitlesizefield_tests {
    use super::*;

    /// The row carries `title-size-edit` / `Size Field` before the help button; `--do title:Hello,title-size-edit` opens the
    /// entry line holding `title-style size=10 align=centre ` (the default size and alignment) with nothing committed by the press.
    #[test]
    fn striatitlesizefield_button_opens_entry() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (at, help) = (pos("title-size-edit").expect("a title-size-edit button"), pos("help").expect("a help button"));
        assert!(at < help);
        assert!(matches!(&row[at], TetraNode::Button { id, label, .. } if id == "title-size-edit" && label == "Size Field"));
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "title:Hello");
        assert!(errors.is_empty(), "{errors:?}");
        let depth = f.state.undo_depth();
        let errors = drive(&mut f, "title-size-edit");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.entry(), Some("title-style size=10 align=centre "));
        assert_eq!(f.state.undo_depth(), depth, "the press commits nothing");
    }
}

// ---- STRIATITLEINKFIELDNOTE (LEDGER SR10000): `--do title-style:<pairs>` writes the title style note (named tail block) ----
#[cfg(test)]
mod striatitleinkfieldnote_tests {
    use super::*;

    /// `--do title:Hello,title-style:size=20` leaves the note `title style: 20 centre FFFFFF`, and the witness's note field
    /// carries it.
    #[test]
    fn striatitleinkfieldnote_typed_word_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "title:Hello,title-style:size=20");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("title style: 20 centre FFFFFF"));
        assert_eq!(note_json(&f), ",\"note\":\"title style: 20 centre FFFFFF\"");
    }
}

// ---- STRIASEQFACEDIALOG (LEDGER SR9961): the Seq File button and `--do seq-edit` (named tail block) ----
#[cfg(test)]
mod striaseqfacedialog_tests {
    use super::*;

    /// The row carries `seq-edit` / `Seq File` before the help button; `--do seq-edit` over the synth fixture (no
    /// document) opens the entry line holding `seq SEQ1 ` with nothing committed by the press.
    #[test]
    fn striaseqfacedialog_button_opens_entry() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (at, help) = (pos("seq-edit").expect("a seq-edit button"), pos("help").expect("a help button"));
        assert!(at < help);
        assert!(matches!(&row[at], TetraNode::Button { id, label, .. } if id == "seq-edit" && label == "Seq File"));
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let depth = f.state.undo_depth();
        let errors = drive(&mut f, "seq-edit");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.entry(), Some("seq SEQ1 "));
        assert_eq!(f.state.undo_depth(), depth, "the press commits nothing");
    }
}

// ---- STRIAGRADESLIDER (LEDGER SR9986): the grade slider's `--do` token and button (named tail block) ----
#[cfg(test)]
mod striagradeslider_tests {
    use super::*;

    /// `--do grade-slider:contrast` arms the slider on contrast (the note), `--do grade-slider` steps it to sat; a view
    /// word, no undo step; the `Grade Slider` button fires THE word.
    #[test]
    fn striagradeslider_do_token_and_button() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "grade-slider:contrast");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("grade-slider: contrast"));
        let errors = drive(&mut f, "grade-slider");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((f.notes.note.as_deref(), f.state.undo_depth()), (Some("grade-slider: sat"), 0));
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        assert!(row.iter().any(|b| matches!(b, TetraNode::Button { id, label, .. } if id == "grade-slider" && label == "Grade Slider")));
    }
}

// ---- STRIAWITNESSTIMELINESIBLINGS (LEDGER SR9995): the sibling clip fields on the witness timeline (named tail block) ----
// SR9292's `clips_json` printed reel / at / in / out and the NLE4 gain and fades, nothing of the fields the sibling arcs
// added to `Clip`. Each now prints inside the clip object, after `fade_out`, in model order, ONLY off its default as the
// model states it (`OPAQUE`, `Crop::NONE`, `Grade::IDENTITY`, `Xform::NONE`, the key sets' `is_empty`, `ClipName::is_empty`;
// the rate has no const, so its default is read from the one constructor `Clip::new`); a default clip's object is as before.
// Keys reuse the witness's spellings (`color` as `color_json`, `label` as `label_json`, `reverse` as `reverse_json`); the
// name goes through the one escape `json_str`. Owed: NLE-WITNESS-TIMELINE-KEYS-EASE (the key sets print their points, not
// XKeys `ease`, GainEnv `curve` or the OpacityKeys `leave`: BUILT by SR10004, three fns, file tail), NLE-WITNESS-TIMELINE-TRACKFLAGS (Track muted / solo / gain /
// locked: BUILT by SR9998, track_flags_json, file tail), NLE-WITNESS-TIMELINE-SOURCES (Source title / size policy / marks: BUILT by SR10023, timeline_sources_json, file tail), NLE-WITNESS-JSON-ESCAPE-VOCAB (carried).

/// The sibling arcs' fields of clip `c` that are off their default, as `,"key":value` pairs in model order ("" for none).
fn clip_siblings_json(c: &timeline_core::Clip) -> String {
    let mut o = String::new();
    if c.rate_q16 != timeline_core::Clip::new(c.src, 0, 0, 0).rate_q16 {
        o.push_str(&format!(",\"rate_q16\":{}", c.rate_q16));
    }
    if c.crop != timeline_core::Crop::NONE {
        o.push_str(&format!(",\"crop\":[{},{},{},{}]", c.crop.l, c.crop.t, c.crop.r, c.crop.b));
    }
    if c.opacity != timeline_core::OPAQUE {
        o.push_str(&format!(",\"opacity\":{}", c.opacity));
    }
    if c.group != 0 {
        o.push_str(&format!(",\"group\":{}", c.group));
    }
    if c.grade != timeline_core::Grade::IDENTITY {
        o.push_str(&format!(",\"color\":[{},{},{}]", c.grade.brightness, c.grade.contrast, c.grade.saturation));
    }
    if c.pan_cq8 != 0 {
        o.push_str(&format!(",\"pan\":{}", c.pan_cq8));
    }
    if c.xform != timeline_core::Xform::NONE {
        o.push_str(&format!(",\"xform\":[{},{},{}]", c.xform.x, c.xform.y, c.xform.s));
    }
    if !c.xkeys.is_empty() {
        let p: Vec<String> = c.xkeys.iter().map(|(t, x)| format!("[{t},{},{},{}]", x.x, x.y, x.s)).collect();
        o.push_str(&format!(",\"xkeys\":[{}]", p.join(",")));
        o.push_str(&xkeys_ease_json(&c.xkeys)); // STRIAWITNESSTIMELINEKEYSEASE (SR10004): the ease off linear (file tail)
    }
    if !c.opacity_keys.is_empty() {
        let p: Vec<String> = c.opacity_keys.iter().map(|(t, pct)| format!("[{t},{pct}{}]", opacity_leave_json(&c.opacity_keys, t))).collect(); // STRIAWITNESSTIMELINEKEYSEASE (SR10004): a third element, the leave, off linear (file tail)
        o.push_str(&format!(",\"opacity_keys\":[{}]", p.join(",")));
    }
    if !c.pan_keys.points().is_empty() {
        let p: Vec<String> = c.pan_keys.points().iter().map(|&(t, pan)| format!("[{t},{pan}]")).collect();
        o.push_str(&format!(",\"pan_keys\":[{}]", p.join(",")));
    }
    if !c.gain_env.is_empty() {
        let p: Vec<String> = c.gain_env.points().iter().map(|&(t, cdb)| format!("[{t},{cdb}]")).collect();
        o.push_str(&format!(",\"gain_env\":[{}]", p.join(",")));
        o.push_str(&gain_curve_json(&c.gain_env)); // STRIAWITNESSTIMELINEKEYSEASE (SR10004): the curve off linear (file tail)
    }
    if c.reverse {
        o.push_str(",\"reverse\":true");
    }
    if c.off {
        o.push_str(",\"off\":true");
    }
    if c.label != 0 {
        o.push_str(&format!(",\"label\":\"{}\"", timeline_core::clip_label_name(c.label)));
    }
    if !c.name.is_empty() {
        o.push_str(&format!(",\"name\":\"{}\"", json_str(c.name.as_str())));
    }
    o
}

#[cfg(test)]
mod striawitnesstimelinesiblings_tests {
    use super::*;
    use timeline_core::{Clip, ClipName, Crop, GainEnv, Grade, OpacityKeys, PanKeys, XKeys, Xform};

    /// STRIAWITNESSTIMELINESIBLINGS M3: a default clip has no sibling field, so the untouched fixture's timeline object
    /// is SR9292's line as it was (three clips per track, four fields each).
    #[test]
    fn striawitnesstimelinesiblings_default() {
        let (tl, src) = nle_face::synth_fixture();
        for c in tl.tracks.iter().flat_map(|t| t.clips.iter()) {
            assert_eq!(clip_siblings_json(c), "");
        }
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let t = r#"[{"reel":"A","at":0,"in":13,"out":23},{"reel":"B","at":10,"in":0,"out":10},{"reel":"A","at":25,"in":23,"out":33}]"#;
        assert_eq!(clips_json(true, &f), format!(r#","timeline":[{{"kind":"V","clips":{t}}},{{"kind":"A","clips":{t}}}]"#));
    }

    /// STRIAWITNESSTIMELINESIBLINGS M3: the scalar fields, each off its default, print in model order.
    #[test]
    fn striawitnesstimelinesiblings_scalars() {
        let (tl, _src) = nle_face::synth_fixture();
        let base = tl.tracks[0].clips[0];
        let c = Clip { rate_q16: 0x8000, opacity: 40, group: 3, pan_cq8: -20, reverse: true, off: true, label: 1, name: ClipName::new("take 2").expect("a name"), ..base };
        let want = format!(r#","rate_q16":32768,"opacity":40,"group":3,"pan":-20,"reverse":true,"off":true,"label":"{}","name":"take 2""#, timeline_core::clip_label_name(1));
        assert_eq!(clip_siblings_json(&c), want);
    }

    /// STRIAWITNESSTIMELINESIBLINGS M3: crop, grade, placement and one point in each key set print in model order.
    #[test]
    fn striawitnesstimelinesiblings_structs() {
        let (tl, _src) = nle_face::synth_fixture();
        let base = tl.tracks[0].clips[0];
        let c = Clip {
            crop: Crop { l: 10, t: 20, r: 30, b: 40 },
            grade: Grade { brightness: 100, contrast: -50, saturation: 0 },
            xform: Xform { x: 100, y: 200, s: 500 },
            xkeys: XKeys::NONE.with(3, Xform { x: 0, y: 0, s: 500 }).expect("a placement point"),
            opacity_keys: OpacityKeys::NONE.with(2, 50).expect("an opacity point"),
            pan_keys: PanKeys::EMPTY.with(4, -60).expect("a pan point"),
            gain_env: GainEnv::EMPTY.with(5, -300).expect("a gain point"),
            ..base
        };
        let want = r#","crop":[10,20,30,40],"color":[100,-50,0],"xform":[100,200,500],"xkeys":[[3,0,0,500]],"opacity_keys":[[2,50]],"pan_keys":[[4,-60]],"gain_env":[[5,-300]]"#;
        assert_eq!(clip_siblings_json(&c), want);
    }

    /// STRIAWITNESSTIMELINESIBLINGS M3: inside the timeline object a sibling field follows the NLE4 extras, before `}`.
    #[test]
    fn striawitnesstimelinesiblings_in_object() {
        let (mut tl, src) = nle_face::synth_fixture();
        tl.tracks[1].clips[0] = Clip { opacity: 40, ..tl.tracks[1].clips[0].gained(-600) };
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let j = clips_json(true, &f);
        assert!(j.contains(r#"{"kind":"A","clips":[{"reel":"A","at":0,"in":13,"out":23,"gain":-600,"opacity":40},{"reel":"B""#), "{j}");
    }
}
// ---- STRIAWITNESSTIMELINETRACKFLAGS (LEDGER SR9998): the track flags on the witness timeline (named tail block) ----
// SR9292's track object printed kind and clips, SR9304 its joins, and nothing of the Track fields the sibling arcs
// added (SR837 muted / solo, SR864 gain_cdb, SR9200 locked). Each now prints inside the track object, after the joins, in
// model order, ONLY off the default `Timeline::add_track` sets (false, false, 0, false); a default track's object is as
// before. `"gain"` is the clip object's spelling and unit (centi-dB). Owed: NLE-WITNESS-TIMELINE-KEYS-EASE (BUILT by SR10004, file tail),
// NLE-WITNESS-TIMELINE-SOURCES (BUILT by SR10023, timeline_sources_json, file tail), NLE-WITNESS-JSON-ESCAPE-VOCAB (carried from SR9995).

/// The flags of track `t` that are off their default, as `,"key":value` pairs in model order ("" for none).
fn track_flags_json(t: &timeline_core::Track) -> String {
    let mut o = String::new();
    if t.muted {
        o.push_str(",\"muted\":true");
    }
    if t.solo {
        o.push_str(",\"solo\":true");
    }
    if t.gain_cdb != 0 {
        o.push_str(&format!(",\"gain\":{}", t.gain_cdb));
    }
    if t.locked {
        o.push_str(",\"locked\":true");
    }
    o
}

#[cfg(test)]
mod striawitnesstimelinetrackflags_tests {
    use super::*;

    const TRACK: &str = r#"[{"reel":"A","at":0,"in":13,"out":23},{"reel":"B","at":10,"in":0,"out":10},{"reel":"A","at":25,"in":23,"out":33}]"#;

    fn fixture_line() -> String {
        let t = TRACK;
        format!(r#","timeline":[{{"kind":"V","clips":{t}}},{{"kind":"A","clips":{t}}}]"#)
    }

    /// STRIAWITNESSTIMELINETRACKFLAGS M3: default tracks have no flag, so the untouched fixture's timeline object is
    /// SR9292's line as it was.
    #[test]
    fn striawitnesstimelinetrackflags_default() {
        let (tl, src) = nle_face::synth_fixture();
        for t in &tl.tracks {
            assert_eq!(track_flags_json(t), "");
        }
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(clips_json(true, &f), fixture_line());
    }

    /// STRIAWITNESSTIMELINETRACKFLAGS M3: all four flags off their default print in model order.
    #[test]
    fn striawitnesstimelinetrackflags_each() {
        let (mut tl, _src) = nle_face::synth_fixture();
        let a = &mut tl.tracks[1];
        a.muted = true;
        a.solo = true;
        a.gain_cdb = -600;
        a.locked = true;
        assert_eq!(track_flags_json(&tl.tracks[1]), r#","muted":true,"solo":true,"gain":-600,"locked":true"#);
    }

    /// STRIAWITNESSTIMELINETRACKFLAGS M3: a locked V1 carries `"locked"` after its clips, before `}`; A1's object is unchanged.
    #[test]
    fn striawitnesstimelinetrackflags_in_object() {
        let (mut tl, src) = nle_face::synth_fixture();
        tl.tracks[0].locked = true;
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let t = TRACK;
        let want = format!(r#","timeline":[{{"kind":"V","clips":{t},"locked":true}},{{"kind":"A","clips":{t}}}]"#);
        assert_eq!(clips_json(true, &f), want);
    }

    /// STRIAWITNESSTIMELINETRACKFLAGS M3: `--do mute:A1` gives A1's object `"muted":true`; an undo restores the fixture line.
    #[test]
    fn striawitnesstimelinetrackflags_do_mute() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "mute:A1");
        assert!(errors.is_empty(), "{errors:?}");
        let t = TRACK;
        let want = format!(r#","timeline":[{{"kind":"V","clips":{t}}},{{"kind":"A","clips":{t},"muted":true}}]"#);
        assert_eq!(clips_json(true, &f), want);
        let errors = drive(&mut f, "undo");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(clips_json(true, &f), fixture_line());
    }
}
// ---- STRIAWITNESSTIMELINEKEYSEASE (LEDGER SR10004): the key sets' ease, curve and leave on the witness timeline (named tail block) ----
// SR9995's `clip_siblings_json` printed each key set's points and nothing of how they are joined. Each now prints ONLY off
// its default as the model states it: the XKeys ease (`XKeys::NONE.ease()`) as `"xkeys_ease"` after the xkeys array, in
// `Ease::name`'s word (the transitions' `"ease"` spelling); an opacity point's leave (`OpacityKeys::NONE.leave_of`, the
// leave of a point-less tick) as the point's optional THIRD element, `timeline_core::leave_name`'s word (the shape of the EDL's
// `* UNA ALPHAKEYS <tick>:<pct>[:<leave>]` token), so a reader of the point array takes a point of two or three elements;
// the GainEnv curve (`GainEnv::EMPTY.curve()`) as `"gain_env_curve"` after the gain_env array, in the xfades object's
// word (`"equal"`). Every word goes through the one escape `json_str`. A default set's text is as before.

/// The XKeys ease of a keyed clip, as `,"xkeys_ease":"<word>"` ("" at the model's default).
fn xkeys_ease_json(k: &timeline_core::XKeys) -> String {
    if k.ease() == timeline_core::XKeys::NONE.ease() {
        return String::new();
    }
    format!(",\"xkeys_ease\":\"{}\"", json_str(k.ease().name()))
}

/// The leave of the opacity point at source tick `t`, as `,"<word>"` ("" at the model's default).
fn opacity_leave_json(k: &timeline_core::OpacityKeys, t: i64) -> String {
    let leave = k.leave_of(t);
    if leave == timeline_core::OpacityKeys::NONE.leave_of(t) {
        return String::new();
    }
    format!(",\"{}\"", json_str(timeline_core::leave_name(leave)))
}

/// The GainEnv curve, as `,"gain_env_curve":"equal"` ("" at the model's default).
fn gain_curve_json(e: &timeline_core::GainEnv) -> String {
    if e.curve() == timeline_core::GainEnv::EMPTY.curve() {
        return String::new();
    }
    let word = if e.curve() == timeline_core::Curve::EqualPower { "equal" } else { "linear" };
    format!(",\"gain_env_curve\":\"{}\"", json_str(word))
}

#[cfg(test)]
mod striawitnesstimelinekeysease_tests {
    use super::*;
    use timeline_core::{Clip, Curve, Ease, GainEnv, OpacityKeys, XKeys, Xform};

    /// STRIAWITNESSTIMELINEKEYSEASE M3: the fixture's clips and SR9995's keyed clip carry the defaults, so each fn gives ""
    /// and SR9995's sibling text is as it was.
    #[test]
    fn striawitnesstimelinekeysease_default() {
        let (tl, _src) = nle_face::synth_fixture();
        for c in tl.tracks.iter().flat_map(|t| t.clips.iter()) {
            assert_eq!(xkeys_ease_json(&c.xkeys), "");
            assert_eq!(gain_curve_json(&c.gain_env), "");
            assert_eq!(clip_siblings_json(c), "");
        }
        let base = tl.tracks[0].clips[0];
        let c = Clip {
            xkeys: XKeys::NONE.with(3, Xform { x: 0, y: 0, s: 500 }).expect("a placement point"),
            opacity_keys: OpacityKeys::NONE.with(2, 50).expect("an opacity point"),
            gain_env: GainEnv::EMPTY.with(5, -300).expect("a gain point"),
            ..base
        };
        assert_eq!(opacity_leave_json(&c.opacity_keys, 2), "");
        assert_eq!(clip_siblings_json(&c), r#","xkeys":[[3,0,0,500]],"opacity_keys":[[2,50]],"gain_env":[[5,-300]]"#);
    }

    /// STRIAWITNESSTIMELINEKEYSEASE M3: an eased placement set, a held opacity point beside a linear one, and an
    /// equal-power envelope print in model order; the linear point keeps two elements.
    #[test]
    fn striawitnesstimelinekeysease_each() {
        let (tl, _src) = nle_face::synth_fixture();
        let base = tl.tracks[0].clips[0];
        let xk = XKeys::NONE.with(3, Xform { x: 0, y: 0, s: 500 }).expect("a placement point");
        let ok = OpacityKeys::NONE.with(2, 50).expect("an opacity point");
        let ok = ok.with(6, 90).expect("a second opacity point");
        let c = Clip {
            xkeys: xk.eased(Ease::InOut).expect("an eased set"),
            opacity_keys: ok.with_leave(2, None).expect("a held point"),
            gain_env: GainEnv::EMPTY.with(5, -300).expect("a gain point").curved(Curve::EqualPower),
            ..base
        };
        let want = r#","xkeys":[[3,0,0,500]],"xkeys_ease":"inout","opacity_keys":[[2,50,"hold"],[6,90]],"gain_env":[[5,-300]],"gain_env_curve":"equal""#;
        assert_eq!(clip_siblings_json(&c), want);
    }

    /// STRIAWITNESSTIMELINEKEYSEASE M3: each eased leave prints its own word as the third element; a linear point and a
    /// tick with no point print nothing.
    #[test]
    fn striawitnesstimelinekeysease_leaves() {
        let ok = OpacityKeys::NONE.with(2, 50).expect("an opacity point");
        let ok = ok.with(6, 90).expect("a second opacity point");
        for e in [Ease::In, Ease::Out, Ease::InOut] {
            let k = ok.with_leave(2, Some(e)).expect("an eased point");
            assert_eq!(opacity_leave_json(&k, 2), format!(",\"{}\"", e.name()));
            assert_eq!(opacity_leave_json(&k, 6), "");
            assert_eq!(opacity_leave_json(&k, 4), "");
        }
    }

    /// STRIAWITNESSTIMELINEKEYSEASE M3: `--do at:12:1,env:-6,env-curve` gives the selected clip's object
    /// `"gain_env_curve":"equal"`; an undo takes it away.
    #[test]
    fn striawitnesstimelinekeysease_do_env_curve() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "at:12:1,env:-6,env-curve");
        assert!(errors.is_empty(), "{errors:?}");
        let j = clips_json(true, &f);
        assert!(j.contains(r#""gain_env_curve":"equal""#), "{j}");
        let errors = drive(&mut f, "undo");
        assert!(errors.is_empty(), "{errors:?}");
        let j = clips_json(true, &f);
        assert!(!j.contains("gain_env_curve"), "{j}");
    }
}
// ---- STRIAWITNESSTIMELINESOURCES (LEDGER SR10023): the Source fields on the witness timeline (named tail block) ----
// SR9292's timeline object named a source only by the clips' `"reel"`, nothing of the Source fields the sibling arcs added
// (SR394 size policy, SR828 title, SR9180 the reel's own marks). Each now prints ONLY off the default the model states
// (`SizePolicy::default()`, `None`, `(None, None)`), in a top-level `"sources"` array after the timeline's marks: a source
// is not one clip's, an unused reel has no clip, and the reel is already each clip's key. One object per source off its
// default, in `Timeline::sources` order, `"reel"` first, then model order: `"size"` (`SizePolicy::name`, the EDL's
// `* UNA SIZE` word), `"title"`, `"marks"` (the shape `xfades_marks_json` gives the timeline's marks: each side only when
// set). Every word goes through the one escape `json_str`. No source off its default: no key, the line as before. Owed:
// NLE-WITNESS-TIMELINE-SOURCES-MORE (title_style, seq_rate, seq_holes, seq_path, seq_size: BUILT by SR10031, source_more_json, file tail), NLE-WITNESS-JSON-ESCAPE-VOCAB.

/// The fields of source `s` that are off the model's default, as `,"key":value` pairs in model order ("" for none).
fn source_fields_json(s: &timeline_core::Source) -> String {
    let mut o = String::new();
    if s.size_policy != timeline_core::SizePolicy::default() {
        o.push_str(&format!(",\"size\":\"{}\"", json_str(s.size_policy.name())));
    }
    if let Some(t) = s.title.as_deref() {
        o.push_str(&format!(",\"title\":\"{}\"", json_str(t)));
    }
    o.push_str(&source_more_json(s)); // STRIAWITNESSTIMELINESOURCESMORE (SR10031): the five other fields, struct order (file tail)
    if s.marks != (None, None) {
        let sides: Vec<String> = [("in", s.marks.0), ("out", s.marks.1)].into_iter().filter_map(|(k, v)| v.map(|v| format!("\"{k}\":{v}"))).collect();
        o.push_str(&format!(",\"marks\":{{{}}}", sides.join(",")));
    }
    o
}

/// The witness timeline's `,"sources":[...]`: each source off its default as `{"reel":..<fields>}` ("" when none is).
fn timeline_sources_json(tl: &timeline_core::Timeline) -> String {
    let rows: Vec<String> = tl
        .sources
        .iter()
        .filter_map(|s| {
            let fields = source_fields_json(s);
            (!fields.is_empty()).then(|| format!("{{\"reel\":\"{}\"{fields}}}", json_str(&s.reel)))
        })
        .collect();
    if rows.is_empty() {
        return String::new();
    }
    format!(",\"sources\":[{}]", rows.join(","))
}

#[cfg(test)]
mod striawitnesstimelinesources_tests {
    use super::*;
    use timeline_core::SizePolicy;

    /// STRIAWITNESSTIMELINESOURCES M3: the fixture's sources carry the defaults, so both fns give "" and the timeline
    /// object is SR9292's line as it was.
    #[test]
    fn striawitnesstimelinesources_default() {
        let (tl, src) = nle_face::synth_fixture();
        for s in &tl.sources {
            assert_eq!(source_fields_json(s), "");
        }
        assert_eq!(timeline_sources_json(&tl), "");
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let t = r#"[{"reel":"A","at":0,"in":13,"out":23},{"reel":"B","at":10,"in":0,"out":10},{"reel":"A","at":25,"in":23,"out":33}]"#;
        assert_eq!(clips_json(true, &f), format!(r#","timeline":[{{"kind":"V","clips":{t}}},{{"kind":"A","clips":{t}}}]"#));
    }

    /// STRIAWITNESSTIMELINESOURCES M3: a size policy and a reel's own marks print in source order, a default source not
    /// at all; one set mark prints its one side.
    #[test]
    fn striawitnesstimelinesources_each() {
        let (tl, src) = nle_face::synth_fixture();
        let a = tl.source_by_reel("A").expect("reel A").id;
        let b = tl.source_by_reel("B").expect("reel B").id;
        let tl = tl.set_size_policy(b, SizePolicy::Fill).expect("a policy");
        let both = tl.set_source_marks(a, (Some(3), Some(9))).expect("both marks");
        assert_eq!(timeline_sources_json(&both), r#","sources":[{"reel":"A","marks":{"in":3,"out":9}},{"reel":"B","size":"fill"}]"#);
        let out = tl.set_source_marks(a, (None, Some(9))).expect("an out mark");
        assert_eq!(timeline_sources_json(&out), r#","sources":[{"reel":"A","marks":{"out":9}},{"reel":"B","size":"fill"}]"#);
        let f = Face::new(EditorState::new(both), src, (320, 160), PixelOrder::Rgba, false);
        let j = clips_json(true, &f);
        assert!(j.ends_with(r#"]}],"sources":[{"reel":"A","marks":{"in":3,"out":9}},{"reel":"B","size":"fill"}]"#), "{j}");
    }

    /// STRIAWITNESSTIMELINESOURCES M3: a title reel prints its text through the one escape.
    #[test]
    fn striawitnesstimelinesources_title() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "ruler:12,title:Say \"hi\"");
        assert!(errors.is_empty(), "{errors:?}");
        let j = clips_json(true, &f);
        assert!(j.ends_with(r#","sources":[{"reel":"T1","title":"Say \"hi\""}]"#), "{j}");
    }

    /// STRIAWITNESSTIMELINESOURCES M3: `--do at:12:1,size` gives the selected clip's reel `"size":"fill"`; an undo takes
    /// the array away.
    #[test]
    fn striawitnesstimelinesources_do_size() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "at:12:1,size");
        assert!(errors.is_empty(), "{errors:?}");
        let c = f.state.selected().expect("a selected clip");
        let reel = f.state.timeline.source(c.src).expect("its source").reel.clone();
        let j = clips_json(true, &f);
        assert!(j.ends_with(&format!(r#","sources":[{{"reel":"{reel}","size":"fill"}}]"#)), "{j}");
        let errors = drive(&mut f, "undo");
        assert!(errors.is_empty(), "{errors:?}");
        let j = clips_json(true, &f);
        assert!(!j.contains("\"sources\""), "{j}");
    }
}
// ---- STRIAWITNESSTIMELINESOURCESMORE (LEDGER SR10031): the other Source fields on the witness timeline (named tail block) ----
// SR10023's `"sources"` objects printed a source's size policy, title and own marks, nothing of the five fields the
// sibling arcs added after them (SR9029 title_style, SR9053 seq_rate, SR9137 seq_holes, SR9144 seq_path, SR9196
// seq_size). Each now prints inside the same object, in struct order between `"title"` and `"marks"`, ONLY off the
// default the model states (`TitleStyle::default()`, `None`, `false`): `"title_style"` as the model's own
// `TitleStyle::words` (the EDL's `* UNA TITLESTYLE` words), `"seq_rate"` / `"seq_size"` as the reduced `[n,d]` / `[w,h]`
// pair (the `"range":[a,b]` shape), `"seq_holes":true`, `"seq_path"` through the one escape `json_str` (the line already
// prints file paths in its `"recent"` and bin `"facts"` fields). The fields are the LIVE model's, as the parent prints:
// `Sources::seq_rated` fills seq_path and seq_size (and seq_rate, when the `seq` word's pattern gave none) only on the copy
// a save writes, so a sequence added in this session prints them only once the document is reopened. Owed:
// NLE-WITNESS-TIMELINE-SOURCES-SEQ-OPEN, NLE-WITNESS-JSON-ESCAPE-VOCAB (carried).

/// The five later fields of source `s` that are off the model's default, as `,"key":value` pairs in struct order ("" for none).
fn source_more_json(s: &timeline_core::Source) -> String {
    let mut o = String::new();
    if s.title_style != timeline_core::TitleStyle::default() {
        o.push_str(&format!(",\"title_style\":\"{}\"", json_str(&s.title_style.words())));
    }
    if let Some((n, d)) = s.seq_rate {
        o.push_str(&format!(",\"seq_rate\":[{n},{d}]"));
    }
    if s.seq_holes {
        o.push_str(",\"seq_holes\":true");
    }
    if let Some(p) = s.seq_path.as_deref() {
        o.push_str(&format!(",\"seq_path\":\"{}\"", json_str(p)));
    }
    if let Some((w, h)) = s.seq_size {
        o.push_str(&format!(",\"seq_size\":[{w},{h}]"));
    }
    o
}

#[cfg(test)]
mod striawitnesstimelinesourcesmore_tests {
    use super::*;
    use timeline_core::{SizePolicy, TitleAlign, TitleStyle};

    /// The look the tests set: `15 left FFCC00`.
    const STYLE: TitleStyle = TitleStyle { size: 15, align: TitleAlign::Left, ink: [255, 204, 0] };

    /// STRIAWITNESSTIMELINESOURCESMORE M3: the fixture's sources carry the defaults, so the fn gives "" and no
    /// `"sources"` array is printed.
    #[test]
    fn striawitnesstimelinesourcesmore_default() {
        let (tl, _src) = nle_face::synth_fixture();
        for s in &tl.sources {
            assert_eq!(source_more_json(s), "");
        }
        assert_eq!(timeline_sources_json(&tl), "");
    }

    /// STRIAWITNESSTIMELINESOURCESMORE M3: all five set on reel A print in struct order, the path through the one escape;
    /// reel B, at its defaults, prints nothing.
    #[test]
    fn striawitnesstimelinesourcesmore_each() {
        let (mut tl, _src) = nle_face::synth_fixture();
        let i = tl.sources.iter().position(|s| s.reel == "A").expect("reel A");
        tl.sources[i].title_style = STYLE;
        tl.sources[i].seq_rate = Some((24000, 1001));
        tl.sources[i].seq_holes = true;
        tl.sources[i].seq_path = Some(String::from("d/f \"q\"_%04d.png"));
        tl.sources[i].seq_size = Some((64, 48));
        assert_eq!(
            timeline_sources_json(&tl),
            r#","sources":[{"reel":"A","title_style":"15 left FFCC00","seq_rate":[24000,1001],"seq_holes":true,"seq_path":"d/f \"q\"_%04d.png","seq_size":[64,48]}]"#
        );
    }

    /// STRIAWITNESSTIMELINESOURCESMORE M3: the new fields sit between the parent's `"size"` and `"marks"`.
    #[test]
    fn striawitnesstimelinesourcesmore_order() {
        let (tl, _src) = nle_face::synth_fixture();
        let a = tl.source_by_reel("A").expect("reel A").id;
        let tl = tl.set_size_policy(a, SizePolicy::Fill).expect("a policy");
        let mut tl = tl.set_source_marks(a, (Some(3), Some(9))).expect("both marks");
        let i = tl.sources.iter().position(|s| s.reel == "A").expect("reel A");
        tl.sources[i].seq_rate = Some((25, 1));
        assert_eq!(timeline_sources_json(&tl), r#","sources":[{"reel":"A","size":"fill","seq_rate":[25,1],"marks":{"in":3,"out":9}}]"#);
    }

    /// STRIAWITNESSTIMELINESOURCESMORE M3: a styled title reel prints its style words after its title; an undo takes the
    /// style key away and leaves the title.
    #[test]
    fn striawitnesstimelinesourcesmore_title_style() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "ruler:12,title:Hi");
        assert!(errors.is_empty(), "{errors:?}");
        f.state.title_style(STYLE).expect("the new title clip is selected");
        let j = clips_json(true, &f);
        assert!(j.ends_with(r#","sources":[{"reel":"T1","title":"Hi","title_style":"15 left FFCC00"}]"#), "{j}");
        let errors = drive(&mut f, "undo");
        assert!(errors.is_empty(), "{errors:?}");
        let j = clips_json(true, &f);
        assert!(j.ends_with(r#","sources":[{"reel":"T1","title":"Hi"}]"#), "{j}");
    }
}

// ---- STRIAWITNESSJSONESCAPEVOCAB (LEDGER SR9978): the fixed-vocabulary fields through the one escape fn (named tail block) ----
// SR9283 owed NLE-WITNESS-JSON-ESCAPE-VOCAB: the transition kind word and ease (`transition_json`, `transitions_json`),
// the export's audio word (`export_json`), the scan kind (`scan_json`), and, at the seat's ruling, the `"tc"` unit word
// (`tc_json`) and the crossfade `"curve"` (`xfades_marks_json`) now go through SR9234's one `json_str` (one line each).
// Every value these fields take today is a plain ASCII word, so the witness line is unchanged; the arc closes the rule
// that every string the line prints is escaped one way. Owed: NLE-WITNESS-JSON-ESCAPE-VOCAB-REST (the bin row
// `"kind"` in `bin_json`, on SR9974's line).
#[cfg(test)]
mod striawitnessjsonescapevocab_tests {
    use super::*;
    use timeline_core::{Ease, TransitionKind, WipeDir};

    /// Every word the six fields can print escapes to itself, so the witness line stays byte-identical.
    #[test]
    fn striawitnessjsonescapevocab_words_plain() {
        let mut words: Vec<String> = Ease::ALL.iter().map(|e| e.name().to_string()).collect();
        words.push(transition_kind_word(TransitionKind::Dissolve));
        words.push(transition_kind_word(TransitionKind::Wipe(WipeDir::LeftToRight)));
        words.extend(stria::nle_export::AUDIO_NAMES.iter().map(|w| w.to_string()));
        words.extend(nle_face::TcUnit::ALL.iter().map(|u| u.word().to_string()));
        words.extend([timeline_core::Curve::Linear, timeline_core::Curve::EqualPower].iter().map(|c| c.word().to_string()));
        words.extend(["normalize", "loudness", "aac:192"].iter().map(|w| w.to_string()));
        for w in &words {
            assert_eq!(&json_str(w), w);
        }
    }

    /// An eased wipe's join prints its kind word and ease as before, now through the escape fn.
    #[test]
    fn striawitnessjsonescapevocab_join() {
        let (tl, _src) = nle_face::synth_fixture();
        let mut tl = tl.add_transition(0, 10, TransitionKind::Wipe(WipeDir::LeftToRight), 4).expect("wipe");
        tl.tracks[0].transitions[0].ease = Ease::In;
        assert_eq!(transitions_json(&tl.tracks[0]), r#","transitions":[{"at":10,"kind":"W001","dur":4,"ease":"in"}]"#);
    }
}

// ---- STRIAWITNESSJSONESCREST (LEDGER SR9974): the rest of the witness's text fields through json_str (named tail block) ----
// SR9234 owed NLE-WITNESS-JSONESC-REST for `"errors"` and `reel_json`; SR9283 had already routed both. Eleven later text
// fields still swapped `"` for `'` or escaped by hand: `"frame"`, `"help_query"`, `"info"`, `"recent"`, the `--bin` rows'
// `"reel"`, `"source"`'s reel, the `"watch"` object's reels / note / stale_reels, `"lost"`, `"facts"`, `"binview"` and
// `"snapshots"`. Each now calls `json_str` on its own line; `"facts"` and `"binview"` print a backslash as an escaped
// backslash where they printed `/`. Owed: NLE-WITNESS-JSONESC-FACE (the face's and timeline_core's JSON writers).
#[cfg(test)]
mod striawitnessjsonescrest_tests {
    use super::*;

    /// A stored recent path with a backslash and a quote prints as one valid JSON string.
    #[test]
    fn striawitnessjsonescrest_recent() {
        assert_eq!(recent_json_of(Some("C:\\p\\say \"hi\".edl")), r#","recent":["C:\\p\\say \"hi\".edl"]"#);
        assert_eq!(recent_json_of(Some("/p/a.edl")), r#","recent":["/p/a.edl"]"#, "plain text unchanged");
    }

    /// A snapshot name holding a tab prints `\t`, not the raw control character.
    #[test]
    fn striawitnessjsonescrest_snapshots_control() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.state.snapshot("a\tb").expect("a name with a tab");
        assert_eq!(snapshots_json(&face), r#","snapshots":["a\tb"]"#);
    }

    /// No inline quote swap is left in the witness: every text field goes through `json_str`.
    #[test]
    fn striawitnessjsonescrest_no_swap_left() {
        let swap = ["replace('", "\"', \"'\")"].concat();
        assert!(!include_str!("main.rs").contains(&swap), "an inline quote swap is left");
    }
}

// ---- STRIAWITNESSWAITWATCH (LEDGER SR9979): the served wait loop's 1 s watch pass (named tail block) ----
// `serve` runs `Face::watch_wake` every second on its own arm; the witness's `wait` loop drove the clock and never ran it.
// Now a served face (`scan.thread`, the field only `serve_threads` writes) runs SR9255's ONE watch fn, `watch_token`, once
// every fps ticks of the wait loop (one second of frames at the timeline rate); its `watch:` verdict lands in errors. A face
// that is not served, or a wait shorter than fps ticks, is byte-identical. Owed: NLE-WITNESS-WAIT-WATCH-WALL (ticks, not
// `serve`'s wall interval; a wait with nothing busy returns at once with no pass).

/// One served watch pass on tick `n` (0-based) of a `wait` loop: on every fps-th tick of a served face, `watch` once.
fn striawitnesswaitwatch_pass(face: &mut Face, n: u32, errors: &mut Vec<String>) {
    let fps = face.state.timeline.fps().unwrap_or(25).max(1);
    if face.scan.thread && (n + 1) % fps == 0 {
        let _ = watch_token(face, "watch", errors);
    }
}

#[cfg(test)]
mod striawitnesswaitwatch_tests {
    use super::*;

    /// A face over reel A's file with a held export, served or not; A's file is rewritten after the face opens.
    /// Returns the dir, the face and its fps.
    fn held_face(case: &str, served: bool) -> (std::path::PathBuf, Face, u32) {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join(case);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pa = dir.join("A.mp4");
        std::fs::write(&pa, stria::nle::synth_source(0, 50, 25)).unwrap();
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_reel_paths(vec![("A".into(), pa.clone())]);
        if served {
            f.serve_threads();
        }
        f.export_paused_at(&dir.join("out"), "png", 3).unwrap();
        std::fs::write(&pa, stria::nle::synth_source(5000, 60, 25)).unwrap();
        let fps = f.state.timeline.fps().unwrap_or(25).max(1);
        (dir, f, fps)
    }

    /// STRIAWITNESSWAITWATCH M3: a served face's `wait:export:<fps>` runs one watch pass on its fps-th tick: a `watch: A: `
    /// line (the reload, or the note that it reloads after the running job) beside the timeout line.
    #[test]
    fn striawitnesswaitwatch_served_reloads() {
        let (dir, mut f, fps) = held_face("striawitnesswaitwatch-served", true);
        let errors = drive(&mut f, &format!("wait:export:{fps}"));
        assert!(errors.iter().any(|e| e.starts_with("watch: A: ")), "{errors:?}");
        assert!(errors.contains(&format!("wait:export:{fps}: still running after {fps} ticks")), "{errors:?}");
        assert!(f.cancel_export());
        let _ = std::fs::remove_dir_all(&dir);
        println!("striawitnesswaitwatch served: {errors:?}");
    }

    /// STRIAWITNESSWAITWATCH M3: a served wait one tick short of fps runs no watch pass.
    #[test]
    fn striawitnesswaitwatch_short_wait_quiet() {
        let (dir, mut f, fps) = held_face("striawitnesswaitwatch-short", true);
        let errors = drive(&mut f, &format!("wait:export:{}", fps - 1));
        assert!(!errors.iter().any(|e| e.starts_with("watch:")), "{errors:?}");
        assert!(f.cancel_export());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// STRIAWITNESSWAITWATCH M3: a face that is not served runs no watch pass in its wait: only the timeout line.
    #[test]
    fn striawitnesswaitwatch_unserved_quiet() {
        let (dir, mut f, fps) = held_face("striawitnesswaitwatch-unserved", false);
        let errors = drive(&mut f, &format!("wait:export:{fps}"));
        assert!(!errors.iter().any(|e| e.starts_with("watch:")), "{errors:?}");
        assert!(errors.contains(&format!("wait:export:{fps}: still running after {fps} ticks")), "{errors:?}");
        assert!(f.cancel_export());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- STRIACLIPSWAPSYNCBUTTON (LEDGER SR9968): the Swap < Sync / Swap > Sync buttons (named tail block) ----
#[cfg(test)]
mod striaclipswapsyncbutton_tests {
    use super::*;

    /// The two sync swap buttons sit right after `Select Audio`, each firing its own VERBS word (the row still one button
    /// per VERBS word plus the help field, `help` still last); `--do at:12:0,swap-next-sync` on the fixture (V1 and A1 hold
    /// the same clips) swaps the clicked B past the A after it on BOTH tracks with no error, as `swap-next:sync` does.
    #[test]
    fn striaclipswapsyncbutton_row_buttons() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        assert_eq!(row.len(), nle_face::VERBS.len() + 1);
        let ids: Vec<&str> = row.iter().filter_map(|b| if let TetraNode::Button { id, .. } = b { Some(id.as_str()) } else { None }).collect();
        assert!(ids.windows(3).any(|w| w == ["select-audio", "swap-prev-sync", "swap-next-sync"]), "after Select Audio");
        assert_eq!(ids.last(), Some(&"help"));
        for (want, want_label) in [("swap-prev-sync", "Swap < Sync"), ("swap-next-sync", "Swap > Sync")] {
            assert!(nle_face::VERBS.contains(&want), "{want} is a VERBS word");
            let b = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == want)).expect("the button");
            let TetraNode::Button { label, action: SMessage::Input { target, text }, .. } = b else { panic!("not an Input button") };
            assert_eq!((label.as_str(), target.as_str(), text.as_str()), (want_label, SURFACE, want));
        }
        let (tl, src) = nle_face::synth_fixture();
        let b = tl.tracks[0].clips[1].src;
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,swap-next-sync");
        assert!(errors.is_empty(), "{errors:?}");
        let tracks = &face.state.timeline.tracks;
        assert_eq!(tracks[0].clips, tracks[1].clips, "the audio mirror swapped with the video");
        assert_eq!((tracks[0].clips[2].src, tracks[0].clips[2].at), (b, 25));
        println!("striaclipswapsyncbutton: swap-next-sync moved B to 25 on V1 and A1");
    }
}

// ---- STRIAGAPSKEEPALL (LEDGER SR9829): the witness's `close-gaps:keep:all` / `close-gaps:keep:sync` tokens (named tail block) ----
#[cfg(test)]
mod striagapskeepall_tests {
    use super::*;

    /// `close-gaps:keep:all` and `close-gaps:keep:sync` are the words `close-gaps keep all` / `close-gaps keep sync`; on the
    /// synth fixture (no fades) each is its plain close, the timeline_core ops by hand; neither leaves an error.
    #[test]
    fn striagapskeepall_keep_tokens() {
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "close-gaps:keep:all").is_empty());
        assert_eq!(face.state.timeline, tl0.close_gaps_all().unwrap());
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "close-gaps:keep:sync").is_empty());
        assert_eq!(face.state.timeline, tl0.close_gaps_sync().unwrap());
        println!("striagapskeepall witness: close-gaps:keep:sync -> {:?}", face.state.timeline.tracks[0].clips);
    }
}

// ---- STRIAGAPTRACKSLINK (LEDGER SR9813): the Close All Gaps button names the linked clip it would part (named tail block) ----
#[cfg(test)]
mod striagaptrackslink_tests {
    use super::*;

    /// The `Close All Gaps` button's word on the synth fixture with clip 3 of V1 and A1 linked and A1's at 27: the one
    /// error names A1 clip 3 around the Display text, nothing committed.
    #[test]
    fn striagaptrackslink_button() {
        let (mut tl, src) = nle_face::synth_fixture();
        tl.tracks[0].clips[2].group = 1;
        tl.tracks[1].clips[2].group = 1;
        tl.tracks[1].clips[2].at = 27;
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "gap-close-tracks");
        assert_eq!(errors, vec!["gap-close-tracks: A1 clip 3: a linked clip would come apart: the tracks close by different amounts; use gap-close-sync".to_string()]);
        assert_eq!(face.state.undo_depth(), 0);
        println!("striagaptrackslink: Close All Gaps refused, A1 clip 3 named");
    }
}

// ---- STRIABINSORTPERSIST (LEDGER SR9868): the bin's order from / to Principia's store (named tail block) ----

/// STRIABINSORTPERSIST (SR9868): a window's face opens with the bin's order from Principia's `stria.binsort` row and
/// writes each later change of the order back through quartzite's host prefs get / set (`chrome_rows::stored_str` /
/// `store_str`, the SR884 road). The witness never calls it (it reads no person's store).
fn window_binsort(face: Face) -> Face {
    use quartzite::widgets::chrome_rows::{store_str, stored_str};
    face.with_binsort(stored_str(nle_face::BINSORT_NS, nle_face::BINSORT_KEY).as_deref(), |row: &str| store_str(nle_face::BINSORT_NS, nle_face::BINSORT_KEY, row.to_string()))
}

// ---- STRIAGAPSKEEPBUTTON (LEDGER SR9857): the Close Keep button (named tail block) ----
#[cfg(test)]
mod striagapskeepbutton_tests {
    use super::*;

    /// The Close Keep button fires the VERBS word `close-gaps keep` and sits before the help button (anchored on its own
    /// position, so a later word before help does not flip it); `--do "close-gaps keep"` on V1 (no fades) is the plain
    /// close, the timeline_core op by hand, and leaves no error.
    #[test]
    fn striagapskeepbutton_close_keep_button() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let pairs: Vec<(String, String)> = row.iter().filter_map(|b| if let TetraNode::Button { id, action: SMessage::Input { text, .. }, .. } = b { Some((id.clone(), text.clone())) } else { None }).collect();
        let i = pairs.iter().position(|(id, _)| id == "close-gaps keep").expect("close-gaps keep button");
        assert_eq!(pairs[i].1, "close-gaps keep");
        assert!(pairs.iter().position(|(id, _)| id == "help").is_some_and(|h| i < h));
        assert!(nle_face::VERBS.contains(&"close-gaps keep"));
        let (tl, src) = nle_face::synth_fixture();
        let tl0 = tl.clone();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0,close-gaps keep").is_empty());
        assert_eq!(face.state.timeline, tl0.close_gaps_keep(0).unwrap());
        println!("striagapskeepbutton witness: Close Keep -> {:?}", face.state.timeline.tracks[0].clips);
    }
}

// ---- STRIARECENTOPEN (LEDGER SR9816): the Open Previous button and the `open-recent:<n>` token (named tail block) ----
#[cfg(test)]
mod striarecentopen_tests {
    use super::*;

    /// The row carries id `open-recent` labelled `Open Previous`, sending `open-recent 2`, before the help button;
    /// `open-recent:2` is the face's `open-recent 2`; the witness never reads the person's store, so its face has no list
    /// and the word is refused by name, the face unchanged.
    #[test]
    fn striarecentopen_button_and_token() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (open, help) = (pos("open-recent 2").expect("an open-recent button"), pos("help").expect("a help button"));
        assert!(open < help);
        assert!(matches!(&row[open], TetraNode::Button { id, label, .. } if id == "open-recent" && label == "Open Previous"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, "open-recent:2").as_deref(), Some([SMessage::Input { text, .. }]) if text == "open-recent 2"));
        let was = face.state.timeline.clone();
        let errors = drive(&mut face, "open-recent:1");
        assert_eq!(errors, vec!["open-recent: no recent document".to_string()]);
        assert_eq!((&face.state.timeline, face.recent().len(), face.doc_path()), (&was, 0, None));
        println!("striarecentopen witness: {errors:?}");
    }
}

// ---- STRIATITLEEDITBUTTON (LEDGER SR9881): the Retitle button and `--do retitle-edit` (named tail block) ----
#[cfg(test)]
mod striatitleeditbutton_tests {
    use super::*;

    /// The row carries `retitle-edit` / `Retitle` before the help button; `--do title:Hello,retitle-edit` opens the entry
    /// line holding `retitle Hello ` with nothing committed by the press.
    #[test]
    fn striatitleeditbutton_button_opens_entry() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (at, help) = (pos("retitle-edit").expect("a retitle-edit button"), pos("help").expect("a help button"));
        assert!(at < help);
        assert!(matches!(&row[at], TetraNode::Button { id, label, .. } if id == "retitle-edit" && label == "Retitle"));
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "title:Hello");
        assert!(errors.is_empty(), "{errors:?}");
        let depth = f.state.undo_depth();
        let errors = drive(&mut f, "retitle-edit");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.entry(), Some("retitle Hello "));
        assert_eq!(f.state.undo_depth(), depth, "the press commits nothing");
    }
}

// ---- STRIAWATCHRELINKBUTTON (LEDGER SR9941): the Relink Reel button and `--do relink-edit` (named tail block) ----
#[cfg(test)]
mod striawatchrelinkbutton_tests {
    use super::*;

    /// The row carries `relink-edit` / `Relink Reel` before the help button; `--do relink-edit` on the synth face (no reel
    /// files) says the refusal on the message row and opens no entry line.
    #[test]
    fn striawatchrelinkbutton_button_before_help() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (at, help) = (pos("relink-edit").expect("a relink-edit button"), pos("help").expect("a help button"));
        assert!(at < help);
        assert!(matches!(&row[at], TetraNode::Button { id, label, .. } if id == "relink-edit" && label == "Relink Reel"));
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut f, "relink-edit"), vec![nle_face::RELINK_EDIT_REFUSAL.to_string()]);
        assert_eq!(f.entry(), None);
    }
}

// ---- STRIACLIPINFOHOVERLEAVE (LEDGER SR9909): `aux:move` clears the editor's pointer, so `clip-info` refuses (named tail block) ----
#[cfg(test)]
mod striaclipinfohoverleave_tests {
    use super::*;

    /// On the two-Surface tree (editor Surface 1, aux 0), `move:<x>:<y>` over B then `aux:move:5:5` leaves no pointer, so
    /// `clip-info` with nothing selected refuses `clip-info: no clip selected`. Written, not run.
    #[test]
    fn striaclipinfohoverleave_aux_move_clears_the_pointer() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surface(1);
        let l = f.layout();
        let (x, y) = (l.x_of(15) as f64 + 0.5, l.tracks_y as f64 + 10.0);
        let mut presses = Vec::new();
        let errors = drive_on(&mut f, &format!("move:{x}:{y},aux:move:5:5,clip-info"), Some((1, 0)), &mut presses);
        assert!(errors.iter().any(|e| e.contains("clip-info: no clip selected")), "{errors:?}");
        assert!(f.pointer().is_none(), "the aux Surface's move cleared the editor's pointer");
        assert_eq!((f.state.undo_depth(), f.dirty(), f.state.selection), (0, false, None), "a view word");
    }
}

// ---- STRIASOURCESELECTBIN (LEDGER SR9903): the `binselect:<row>` token, a Ctrl release on a bin row (named tail block) ----

/// `binselect:<row>`: a Ctrl release on that bin row (`binload`'s shape with `MOD_CONTROL`), stamped with the bin's
/// Surface number into `Face::on`: the face selects every clip of the row's source through its `source-select` word.
/// `None` for any other token, and with no bin (a bad token).
fn striasourceselectbin_token(face: &mut Face, tok: &str) -> Option<Vec<SMessage>> {
    let row = tok.strip_prefix("binselect:")?.parse::<usize>().ok()?;
    let b = face.bin()?;
    let (x, y) = timeline_core::view::bin_point(row);
    face.on(&SMessage::BrowserButton { down: false, x, y, mods: bandy::MOD_CONTROL, surface: b.n });
    Some(Vec::new())
}

#[cfg(test)]
mod striasourceselectbin_tests {
    use super::*;

    /// `binselect:0` on a split face with its bin selects A's four clips with the `source-select` note and no error;
    /// `binselect:1` selects B's two; no undo step; without a bin the token is bad. Written, not run.
    #[test]
    fn striasourceselectbin_binselect_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2);
        assert!(drive(&mut face, "binselect:0").is_empty());
        assert_eq!(face.notes.note.take().as_deref(), Some("source-select A: 4 clips selected"));
        assert_eq!(face.state.set, vec![(0, 0), (0, 2), (1, 0), (1, 2)]);
        assert!(drive(&mut face, "binselect:1").is_empty());
        assert_eq!((face.state.set.clone(), face.state.undo_depth()), (vec![(0, 1), (1, 1)], 0));
        let (tl, src) = nle_face::synth_fixture();
        let mut plain = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut plain, "binselect:0"), vec!["bad token binselect:0".to_string()]);
    }
}
// ---- STRIATRACKINFOHOVERBTN (LEDGER SR9950): the Track ? button fires `track-info button`, which reads no pointer (named tail block) ----
#[cfg(test)]
mod striatrackinfohoverbtn_tests {
    use super::*;

    /// The `Track ?` button sits before `help` and fires `nle_face::TRACK_INFO_BUTTON`; with the pointer left on an A1 clip
    /// and nothing selected, its action notes V1 (the highest video track), not the hovered row. Written, not run.
    #[test]
    fn striatrackinfohoverbtn_button_reads_no_pointer() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        let help = row.iter().position(|b| matches!(b, TetraNode::Button { id, .. } if id == "help")).expect("a help button");
        let at = row.iter().position(|b| matches!(b, TetraNode::Button { label, .. } if label == "Track ?")).expect("a Track ? button");
        assert!(at < help, "Track ? before help");
        let TetraNode::Button { id, action, .. } = &row[at] else { panic!("not a button") };
        assert_eq!(id, nle_face::TRACK_INFO_BUTTON);
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let (x, y) = f.layout().point(1, 5);
        let errors = drive(&mut f, &format!("move:{x}:{y}"));
        assert!(errors.is_empty(), "{errors:?}");
        assert!(f.on(action));
        assert_eq!(f.notes.error, None);
        assert!(f.notes.note.as_deref().is_some_and(|n| n.starts_with("track-info: V1,")), "{:?}", f.notes.note);
        assert_eq!((f.state.undo_depth(), f.dirty(), f.state.selection), (0, false, None), "a view word");
    }
}

// ---- STRIAWATCHRELINKSAVE (LEDGER SR9931): `load` opens a relinked reel from the document's `* UNA MEDIAPATH` (named tail block) ----
#[cfg(test)]
mod striawatchrelinksave_tests {
    use super::*;

    /// An EDL whose reel A names its relinked file (relative, under the EDL's folder) loads with NO `--src` for A, and
    /// the face watches A at that file; B's `--src` wins over B's MEDIAPATH (a missing file the loader never reads).
    #[test]
    fn striawatchrelinksave_load_reads_mediapath() {
        let dir = std::env::current_exe().unwrap().parent().unwrap().join(format!("striawatchrelinksave-{}", std::process::id())); // beside the test binary, inside the target dir
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("moved")).unwrap();
        std::fs::write(dir.join("moved/A2.mp4"), stria::nle::synth_source(0, 50, 25)).unwrap();
        let pb = dir.join("B.mp4");
        std::fs::write(&pb, stria::nle::synth_source(1000, 50, 25)).unwrap();
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(timeline_core::Kind::Video);
        tl.tracks[0].clips = vec![timeline_core::Clip::new(a, 0, 10, 0), timeline_core::Clip::new(b, 0, 10, 10)];
        tl.sources[0].media_path = Some("moved/A2.mp4".into());
        tl.sources[1].media_path = Some(format!("{}/gone/B.mp4", dir.display()));
        let edl_path = dir.join("cut.edl");
        let text = edl::write(&tl, "cut").unwrap();
        assert!(text.contains("* UNA MEDIAPATH A \"moved/A2.mp4\"\n"), "{text}");
        std::fs::write(&edl_path, text).unwrap();
        let srcs = vec![("B".to_string(), pb.display().to_string())];
        let c = Cli { edl: Some(edl_path.display().to_string()), synth: false, fps: 25, srcs: srcs.clone(), size: (320, 160), script: None, out: None, labels: false, two: false, split: false, mute: false, keys: None, served: false, clips: false, keymap: None, bin: false, peak_cache: false };
        let (opened, sources) = load(&c);
        assert_eq!(opened, tl, "the document loaded whole");
        let f = Face::new(EditorState::new(opened), sources, (320, 160), PixelOrder::Rgba, false).with_doc(Some(edl_path.as_path())).with_reel_paths(srcs.iter().map(|(r, p)| (r.clone(), p.into())).collect());
        assert_eq!(f.watch_reels(), vec!["B".to_string(), "A".to_string()], "B by its --src, A by the document");
        assert!(!f.dirty());
        let _ = std::fs::remove_dir_all(&dir);
        println!("striawatchrelinksave witness: A opened from {}/moved/A2.mp4 with no --src", dir.display());
    }
}

// ---- STRIAEXPORTQUEUEREORDER (LEDGER SR9922): the waiting entries in order (named tail block) ----
/// The witness's `"queue"` field, only while export requests wait: every waiting entry front first as
/// `{"name":"<name>","fmt":"<fmt>"}` (`Face::export_queue_entries`; the name through `json_str`). Absent while nothing
/// waits, so the default line is unchanged. The existing `export-up:<n>` / `export-down:<n>` / `export-drop:<n>` tokens
/// reorder what it shows.
fn queue_json(face: &Face) -> String {
    let entries = face.export_queue_entries();
    if entries.is_empty() {
        return String::new();
    }
    let items: Vec<String> = entries.iter().map(|(name, fmt)| format!("{{\"name\":\"{}\",\"fmt\":\"{}\"}}", json_str(name), json_str(fmt))).collect();
    format!(",\"queue\":[{}]", items.join(","))
}

#[cfg(test)]
mod striaexportqueuereorder_tests {
    use super::*;

    /// STRIAEXPORTQUEUEREORDER (SR9922): no field while nothing waits (idle, and a running job alone); three queued entries
    /// read front first; the existing `export-up:3` / `export-down:1` / `export-drop:2` tokens reorder and drop what the
    /// field shows (each token's one message the renumbered export-list line); `export-clear` empties it again.
    #[test]
    fn striaexportqueuereorder_witness_queue_field_follows_tokens() {
        let exe = std::env::current_exe().expect("the test binary");
        let at = |s: &str| exe.parent().expect("its directory").join(format!("striaexportqueuereorder-witness-{s}"));
        let (a, b, c, d) = (at("a"), at("b"), at("c"), at("d"));
        let _ = std::fs::remove_dir_all(&a);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(queue_json(&face), "", "idle: the default line is unchanged");
        face.export_paused_at(&a, "png", 3).unwrap();
        assert_eq!(queue_json(&face), "", "a running job alone: the line is unchanged");
        for x in [&b, &c, &d] {
            assert!(face.verb(&format!("export {} png", x.display())));
        }
        let _ = face.notes.error.take();
        let field = |names: [&str; 3]| format!(",\"queue\":[{}]", names.iter().map(|n| format!("{{\"name\":\"striaexportqueuereorder-witness-{n}\",\"fmt\":\"png\"}}")).collect::<Vec<_>>().join(","));
        let list = |names: [&str; 3]| format!("export: 3 waiting: {}", names.iter().enumerate().map(|(i, n)| format!("#{} striaexportqueuereorder-witness-{n} png", i + 1)).collect::<Vec<_>>().join(", "));
        assert_eq!(queue_json(&face), field(["b", "c", "d"]));
        let ms = token(&mut face, "export-up:2").expect("the existing token");
        assert!(matches!(ms.as_slice(), [SMessage::Input { text, .. }] if text == "export-up 2"), "{ms:?}");
        assert_eq!(drive(&mut face, "export-up:3"), vec![list(["b", "d", "c"])]);
        assert_eq!(queue_json(&face), field(["b", "d", "c"]));
        assert_eq!(drive(&mut face, "export-down:1"), vec![list(["d", "b", "c"])]);
        assert_eq!(queue_json(&face), field(["d", "b", "c"]));
        assert_eq!(drive(&mut face, "export-drop:2"), vec!["export: 2 waiting: #1 striaexportqueuereorder-witness-d png, #2 striaexportqueuereorder-witness-c png".to_string()]);
        assert_eq!(queue_json(&face), r#","queue":[{"name":"striaexportqueuereorder-witness-d","fmt":"png"},{"name":"striaexportqueuereorder-witness-c","fmt":"png"}]"#);
        assert_eq!(queued_json(&face), r#","queued":2"#);
        assert!(face.verb("export-clear"));
        assert_eq!((queue_json(&face), queued_json(&face)), (String::new(), String::new()));
        assert!(face.cancel_export());
        assert!(face.wait_export());
        for x in [&b, &c, &d] {
            assert!(!x.exists(), "a dropped request made nothing");
        }
        let _ = std::fs::remove_dir_all(&a);
        println!("striaexportqueuereorder witness: b,c,d -> b,d,c -> d,b,c -> d,c -> cleared");
    }
}

// ---- STRIACLIPDURSTEPRIPPLE (LEDGER SR9878): `--do duration+:ripple` (named tail block) ----
#[cfg(test)]
mod striaclipdurstepripple_tests {
    use super::*;

    /// `--do at:12:0,duration+:ripple` grows the clicked B[0,10)@10 one tick and A[23,33)@25 follows to 26, no error;
    /// `duration-:ripple` puts A back at 25.
    #[test]
    fn striaclipdurstepripple_do_step_ripple() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,duration+:ripple");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| (c.src_out, c.end())), Some((11, 21))); // B[0,10)@10 grown one tick: src_out 11, end 10 + 11 = 21
        assert_eq!(face.state.timeline.tracks[0].clips[2].at, 26, "the ripple moves A");
        let errors = drive(&mut face, "duration-:ripple");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[0].clips[2].at, 25);
        println!("striaclipdurstepripple: duration+:ripple then duration-:ripple -> {:?}", face.message_text());
    }
}

// ---- STRIACLIPDURSTEPRIPPLEBUTTONS (LEDGER SR9897): the Dur - Ripple / Dur + Ripple buttons (named tail block) ----
#[cfg(test)]
mod striaclipdurstepripplebuttons_tests {
    use super::*;

    /// The two ripple step buttons sit right after the plain step buttons, each firing its own VERBS word (the row still
    /// one button per VERBS word plus the help field, `help` still last); `--do at:12:0,duration+ripple` grows the clicked
    /// B[0,10)@10 one tick and A[23,33)@25 follows to 26, no error; `duration-ripple` puts A back at 25.
    #[test]
    fn striaclipdurstepripplebuttons_row_buttons() {
        let TetraNode::HStack(row) = transport() else { panic!("no transport row") };
        assert_eq!(row.len(), nle_face::VERBS.len() + 1);
        let ids: Vec<&str> = row.iter().filter_map(|b| if let TetraNode::Button { id, .. } = b { Some(id.as_str()) } else { None }).collect();
        assert!(ids.windows(4).any(|w| w == ["duration-", "duration+", "duration-ripple", "duration+ripple"]), "beside the step buttons");
        assert_eq!(ids.last(), Some(&"help"));
        for (want, want_label) in [("duration-ripple", "Dur - Ripple"), ("duration+ripple", "Dur + Ripple")] {
            assert!(nle_face::VERBS.contains(&want), "{want} is a VERBS word");
            let b = row.iter().find(|b| matches!(b, TetraNode::Button { id, .. } if id == want)).expect("the button");
            let TetraNode::Button { label, action: SMessage::Input { target, text }, .. } = b else { panic!("not an Input button") };
            assert_eq!((label.as_str(), target.as_str(), text.as_str()), (want_label, SURFACE, want));
        }
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,duration+ripple");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.selected().map(|c| (c.src_out, c.end())), Some((11, 21))); // B[0,10)@10 grown one tick: src_out 11, end 10 + 11 = 21
        assert_eq!(face.state.timeline.tracks[0].clips[2].at, 26, "the ripple moves A");
        let errors = drive(&mut face, "duration-ripple");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[0].clips[2].at, 25);
        println!("striaclipdurstepripplebuttons: duration+ripple then duration-ripple -> {:?}", face.message_text());
    }
}

// ---- STRIASELECTHEREKINDALONE (LEDGER SR9828): `select-here:video|audio:alone` through `--do` (named tail block) ----
#[cfg(test)]
mod striaselectherekindalone_tests {
    use super::*;

    /// `--do select-here:audio:alone` names no error, adds no undo step and selects only the A1 clip under the playhead;
    /// `select-here:up:alone` words the refusal with both forms.
    #[test]
    fn striaselectherekindalone_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut f, "select-here:audio:alone");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(f.notes.note.as_deref(), Some("select-here audio alone: 1 clip selected"));
        assert_eq!((f.state.selection, f.state.set.clone()), (Some((1, 0)), vec![(1, 0)]));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, false), "a view word");
        assert_eq!(drive(&mut f, "select-here:up:alone"), vec![String::from("select-here: 'up' is not video or audio (select-here video alone | select-here audio alone)")]);
    }
}

// ---- STRIATRACKGAINMSG (LEDGER SR9880): the track gain success line on the witness's note (named tail block) ----
#[cfg(test)]
mod striatrackgainmsg_tests {
    use super::*;

    /// M3: `track-gain:A1:-6` lists no error and the witness line carries `"note":"track-gain: A1 -6.0 dB"`; a refusal is
    /// listed under errors, and its input clears the note (`laid_clear`), so the field goes.
    #[test]
    fn striatrackgainmsg_witness_note_json() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "track-gain:A1:-6").is_empty());
        assert_eq!(note_json(&face), r#","note":"track-gain: A1 -6.0 dB on A1 clip 1""#); // STRIANOSEL (SR1338, R136)
        assert_eq!(drive(&mut face, "track-gain:A9:-6"), vec![format!("track-gain A9 -6: {}", timeline_core::EditError::NoTrack)]);
        assert_eq!(note_json(&face), "");
        println!("striatrackgainmsg witness: track-gain:A1:-6 -> note track-gain: A1 -6.0 dB, no errors");
    }
}

// ---- STRIACLIPGAINMSG (LEDGER SR9893): the clip gain / fade success line on the witness's note (named tail block) ----
#[cfg(test)]
mod striaclipgainmsg_tests {
    use super::*;

    /// M3: `at:12:1,key:v` lists no error and the witness line carries `"note":"gain -1.0 dB"`; with the clip deselected
    /// `key:v` is listed under errors, and its input clears the note (`laid_clear`), so the field goes.
    #[test]
    fn striaclipgainmsg_witness_note_json() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:1,key:v").is_empty());
        assert_eq!(note_json(&face), r#","note":"gain -1.0 dB""#);
        face.state.deselect();
        assert_eq!(drive(&mut face, "key:v"), Vec::<String>::new(), "nothing selected: gain- acts on the clip under the playhead"); // STRIANOSEL (SR1338, R136)
        assert_eq!(note_json(&face), r#","note":"gain -2.0 dB on A1 clip 2""#, "the note names the clip it acted on"); // STRIANOSEL (SR1338, R136)
        println!("striaclipgainmsg witness: key:v -> note gain -1.0 dB, no errors");
    }
}

// ---- STRIACLIPGAINSET (LEDGER SR9815): the `gain:<dB>` witness token (named tail block) ----
#[cfg(test)]
mod striaclipgainset_tests {
    use super::*;

    /// `--do at:12:1,gain:-6` selects A1's clip B and sets its gain through SR838's `gain <dB>` word: the message row reads
    /// `gain -6.0 dB`, one undo step; `gain:-3.5` passes the fraction and the minus through the `:` split verbatim.
    #[test]
    fn striaclipgainset_do_gain_db() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut f, "gain:-6").as_deref(), Some([SMessage::Input { text, .. }]) if text == "gain -6"));
        assert_eq!((drive(&mut f, "at:12:1,gain:-6"), f.notes.note.as_deref()), (Vec::<String>::new(), Some("gain -6.0 dB")));
        assert_eq!((f.state.selected().map(|c| c.gain_cdb), f.state.undo_depth()), (Some(-600), 1));
        assert_eq!((drive(&mut f, "gain:-3.5"), f.notes.note.as_deref()), (Vec::<String>::new(), Some("gain -3.5 dB")));
        assert_eq!((f.state.selected().map(|c| c.gain_cdb), f.state.undo_depth()), (Some(-350), 2));
        println!("striaclipgainset witness: gain:-6 -> -6.0 dB, gain:-3.5 -> -3.5 dB, 2 undo steps");
    }

    /// `gain:30` is past `GAIN_MAX_CDB` (+24 dB): the message row is the refusal `gain: gain out of range`, the clip's gain
    /// and the undo depth stay; `gain:loud` is the same refusal (not a number).
    #[test]
    fn striaclipgainset_do_gain_out_of_range_refused() {
        let (tl, src) = nle_face::synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!((drive(&mut f, "at:12:1,gain:-6"), f.notes.note.as_deref()), (Vec::<String>::new(), Some("gain -6.0 dB")));
        let refusal = format!("gain: {}", timeline_core::EditError::Gain);
        assert_eq!(refusal, "gain: gain out of range");
        assert_eq!(drive(&mut f, "gain:30"), vec![refusal.clone()]);
        assert_eq!(drive(&mut f, "gain:loud"), vec![refusal]);
        assert_eq!((f.state.selected().map(|c| c.gain_cdb), f.state.undo_depth()), (Some(-600), 1));
        println!("striaclipgainset witness: gain:30 -> {}", timeline_core::EditError::Gain);
    }
}

// ---- STRIATCENTRYNUDGE (LEDGER SR9902): `--do nudge:<tc>` through the face's timecode amount (named tail block) ----
#[cfg(test)]
mod striatcentrynudge_tests {
    use super::*;

    /// STRIATCENTRYNUDGE M3: `nudge:00:00:00:02` moves the selected clip two frames (at 27), `nudge:-00:00:00:02` back (at 25),
    /// one commit each with the message line's `at`; `nudge:00:00:00;01` is refused by `tc_entry`'s text with the usage tail,
    /// `nudge:00:00:00:00` reads the usage; neither commits. `nudge:0` / `nudge:x` stay bad tokens.
    #[test]
    fn striatcentrynudge_do_nudge_timecode() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:30:0").is_empty());
        assert_eq!(face.state.selection, Some((0, 2)));
        assert_eq!(drive(&mut face, "nudge:00:00:00:02"), vec!["nudge: at 27 (00:00:01:02)".to_string()]);
        assert_eq!(drive(&mut face, "nudge:-00:00:00:02"), vec!["nudge: at 25 (00:00:01:00)".to_string()]);
        assert_eq!(face.state.undo_depth(), 2);
        let e = drive(&mut face, "nudge:00:00:00;01");
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].starts_with("nudge: 00:00:00;01: `;` is drop-frame timecode"), "{e:?}");
        assert!(e[0].ends_with("; usage: nudge <delta>"), "{e:?}");
        assert_eq!(drive(&mut face, "nudge:00:00:00:00"), vec!["nudge: usage: nudge <delta>".to_string()]);
        assert_eq!((face.state.undo_depth(), face.state.selected().map(|c| c.at)), (2, Some(25)));
        for t in ["nudge:0", "nudge:x"] {
            assert_eq!(drive(&mut face, t), vec![format!("bad token {t}")]);
        }
        println!("stria-view striatcentrynudge witness: nudge:00:00:00:02 -> at 27, nudge:-00:00:00:02 -> at 25, two commits");
    }
}

// ---- STRIATRANSKINDWORDSWAP (LEDGER SR9883): the witness's kind words read edl::kind_code (named tail block) ----
#[cfg(test)]
mod striatranskindwordswap_tests {
    use super::*;
    use timeline_core::{TransitionKind, WipeDir};

    /// Every kind `kind <code>` takes spells the same in the joins field's word as in `edl::kind_code`, and the selected
    /// transition's `"kind"` is that code.
    #[test]
    fn striatranskindwordswap_witness_words() {
        let codes = edl::kind_codes();
        for c in &codes {
            let k = match c.strip_prefix(edl::WIPE_PREFIX) {
                Some(n) => TransitionKind::Wipe(WipeDir::from_code(n.parse().unwrap()).expect("a wipe code")),
                None => TransitionKind::Dissolve,
            };
            assert_eq!(transition_kind_word(k), edl::kind_code(k));
            assert_eq!(&edl::kind_code(k), c);
        }
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.add_transition(0, 10, TransitionKind::Wipe(WipeDir::LeftToRight), 4).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "transition:0:0");
        assert!(errors.is_empty(), "{errors:?}");
        let json = transition_json(&face);
        assert!(json.contains(r#""kind":"W001""#), "{json}");
        println!("striatranskindwordswap: {} codes, selected {json}", codes.len());
    }
}
// ---- STRIACLIPNAMEQUOTEFOLD (LEDGER SR9888): a token's free text keeps its `:` (named tail block) ----
// NLE-CLIP-NAME-TOKEN-QUOTE. `token` splits a `--do` token on `:`, so a free-text tail (a clip name) arrives in parts;
// this ONE fn joins the parts after the word back into the text as typed. `clip-name:<text>` with one part keeps its own
// arm (an empty part clears, as before); two or more parts ride this fn. A `,` still ends the token (`drive` splits the
// script on it): the markers token `mark:<name>` calls this fn too (NLE-MARKERS-TOKEN-QUOTE, BUILT by SR9894).

/// STRIACLIPNAMEQUOTEFOLD: the free text of a token's parts after its word, the `:` the split took put back.
fn token_text(parts: &[&str]) -> String {
    parts.join(":")
}

#[cfg(test)]
mod striaclipnamequotefold_tests {
    use super::*;

    /// `clip-name:a:b "c" \ d` names the selected clip `a:b "c" \ d` (a colon, a quote, a backslash and a space) as one
    /// undo step; the EDL writes it as ONE quoted `* UNA NAME` line, and parsing that text back gives the same name and
    /// writes the same text again.
    #[test]
    fn striaclipnamequotefold_token_name_with_colon_round_trips() {
        let want = r#"a:b "c" \ d"#;
        let tok = format!("clip-name:{want}");
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, &tok).as_deref(), Some([SMessage::Input { text, .. }]) if *text == format!("clip-name {want}")));
        assert!(matches!(token(&mut face, "clip-name:Intro").as_deref(), Some([SMessage::Input { text, .. }]) if text == "clip-name Intro"), "one part: its own arm, unchanged");
        face.state.select(0, 0).unwrap();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, &tok);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.undo_depth(), depth + 1, "one undo step");
        assert_eq!(face.state.timeline.tracks[0].clips[0].name.as_str(), want);
        let text = edl::write(&face.state.timeline, "X").unwrap();
        assert!(text.contains("* UNA NAME \"a:b \\\"c\\\" \\\\ d\"\n"), "{text}");
        let back = edl::parse(&text, face.state.timeline.tb.den as u32).unwrap();
        assert_eq!(back.tracks[0].clips[0].name, face.state.timeline.tracks[0].clips[0].name);
        assert_eq!(edl::write(&back, "X").unwrap(), text, "write(parse(write)) byte-identical");
        println!("striaclipnamequotefold: clip-name token kept the colon: {text:?}");
    }
}
// ---- STRIAMARKERSTOKENQUOTE (LEDGER SR9894): `mark:<name>` keeps a `:` (named tail block) ----
// NLE-MARKERS-TOKEN-QUOTE. `mark:<name>` with two or more `:` parts rides its own arm through SR9888's ONE `token_text`,
// so `mark:a:b` names (or, on a taken tick, renames) the marker `a:b`; one part keeps SR966's arm. A `,` still ends the
// token (NLE-MARKERS-TOKEN-COMMA, owed).

#[cfg(test)]
mod striamarkerstokenquote_tests {
    use super::*;

    /// `mark:a:b "c" \ d` lays the marker `a:b "c" \ d` at the playhead as one undo step; the EDL writes it as ONE quoted
    /// `* UNA MARKER` line, parsing that text back gives the same markers and writes the same text again; `mark:e:f` on the
    /// taken tick renames it to `e:f` as one more undo step.
    #[test]
    fn striamarkerstokenquote_mark_name_with_colon_round_trips() {
        let want = r#"a:b "c" \ d"#;
        let tok = format!("mark:{want}");
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&mut face, &tok).as_deref(), Some([SMessage::Input { text, .. }]) if *text == format!("mark {want}")));
        assert!(matches!(token(&mut face, "mark:Intro").as_deref(), Some([SMessage::Input { text, .. }]) if text == "mark Intro"), "one part: its own arm, unchanged");
        let depth = face.state.undo_depth();
        let msgs = drive(&mut face, &tok);
        assert!(msgs.is_empty() && face.notes.note.as_deref().is_some_and(|n| n.starts_with("marked ")), "{msgs:?} {:?}", face.notes.note); // fold3 r5: SR9938's `(errors, note)` form, the success line is the note
        assert_eq!(face.state.undo_depth(), depth + 1, "one undo step");
        assert_eq!(face.state.timeline.markers.len(), 1);
        assert_eq!(face.state.timeline.markers[0].name.as_str(), want);
        let text = edl::write(&face.state.timeline, "X").unwrap();
        assert!(text.contains("* UNA MARKER 00:00:00:00 \"a:b \\\"c\\\" \\\\ d\"\n"), "{text}");
        let back = edl::parse(&text, face.state.timeline.tb.den as u32).unwrap();
        assert_eq!(back.markers, face.state.timeline.markers);
        assert_eq!(edl::write(&back, "X").unwrap(), text, "write(parse(write)) byte-identical");
        let msgs = drive(&mut face, "mark:e:f");
        assert!(msgs.is_empty() && face.notes.note.as_deref().is_some_and(|n| n.starts_with("renamed ")), "{msgs:?} {:?}", face.notes.note); // fold3 r5: SR9938's `(errors, note)` form
        assert_eq!(face.state.undo_depth(), depth + 2, "the rename is one more undo step");
        assert_eq!(face.state.timeline.markers[0].name.as_str(), "e:f");
        println!("striamarkerstokenquote: mark token kept the colon: {text:?}");
    }
}
// ---- STRIACLIPFINDMARKER (LEDGER SR9805): `--do find-clip:@<marker text>` rides the find-clip arm (named tail block) ----
#[cfg(test)]
mod striaclipfindmarker_tests {
    use super::*;

    /// On the synth fixture with a marker 5 "Intro", `--do find-clip:@intro` selects the two clips under it with no
    /// error, the playhead at 0, and the note names the count.
    #[test]
    fn striaclipfindmarker_do_find_clip_marker() {
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.mark(5, "Intro").unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "find-clip:@intro");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("find-clip: 2 clips of @intro"));
        assert_eq!((face.state.selection, face.state.playhead), (Some((0, 0)), 0));
        println!("striaclipfindmarker: --do find-clip:@intro -> {:?}", face.message_text());
    }
}
// ---- STRIASPLITERRORWORD (LEDGER SR9932): a refused `--do split-count:<n>` words split-count (named tail block) ----
#[cfg(test)]
mod striaspliterrorword_tests {
    use super::*;

    /// `--do at:12:0,split-count:1` is refused with split-count's own text (never split-every's) and changes nothing.
    #[test]
    fn striaspliterrorword_do_split_count_refusal() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "at:12:0,split-count:1");
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("split-count: one whole number n of 2 or more"), "{errors:?}");
        assert!(!errors[0].contains("split-every"), "{errors:?}");
        assert_eq!((&face.state.timeline, face.state.undo_depth()), (&tl, 0));
        println!("striaspliterrorword: {}", errors[0]);
    }
}

// ---- STRIASPLITEVERYTCWITNESS (LEDGER SR9923): `--do split-every:HH:MM:SS:FF` (named tail block) ----
#[cfg(test)]
mod striaspliteverytcwitness_tests {
    use super::*;

    /// `--do at:12:0,split-every:00:00:00:04` (the token splits on `:`; the arm joins the four parts back) cuts the clicked
    /// B[0,10)@10 into 4 + 4 + 2 exactly as `split-every:4` does, the three pieces selected, ONE undo step.
    #[test]
    fn striaspliteverytcwitness_do_split_every_timecode() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "at:12:0,split-every:00:00:00:04");
        assert!(errors.is_empty(), "{errors:?}");
        let ats: Vec<(i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.at, c.len())).collect();
        assert_eq!(ats, vec![(0, 10), (10, 4), (14, 4), (18, 2), (25, 10)]);
        assert_eq!(face.state.set, vec![(0, 1), (0, 2), (0, 3)]);
        assert_eq!(face.state.selection, Some((0, 1)));
        assert_eq!(face.state.undo_depth(), depth + 1);
        println!("striaspliteverytcwitness: track 0 {ats:?}, set {:?}", face.state.set);
    }

    /// `--do at:12:0,split-every:00:00:00:30` (frame 30 at 25 fps is no timecode) is refused by the word's own text;
    /// the clips and the undo depth are unchanged.
    #[test]
    fn striaspliteverytcwitness_bad_timecode_refused() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(drive(&mut face, "at:12:0").is_empty());
        let before: Vec<(i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.at, c.len())).collect();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "split-every:00:00:00:30");
        assert!(errors.iter().any(|e| e.contains("split-every:")), "{errors:?}");
        let after: Vec<(i64, i64)> = face.state.timeline.tracks[0].clips.iter().map(|c| (c.at, c.len())).collect();
        assert_eq!(after, before);
        assert_eq!(face.state.undo_depth(), depth);
    }
}
// ---- STRIABINMONITORUNUSEDLAYWIT (LEDGER SR10107): `bin:<row>` on an unused sequence row lays it (named tail block) ----
#[cfg(test)]
mod striabinmonitorunusedlaywit_tests {
    use super::*;
    use stria::nle_export::VideoEncoder;
    use timeline_core::{Clip, Kind, Mode, SourceId};

    /// `--split --bin --do seq:SHOT:<pat>,delete,bin:0`: the witness's bin row SHOT reads unused (`-`) with its sequence
    /// facts; `bin:0` lays SHOT 0..3 at the playhead (0) on V1 through `bin_unused` / `Sources::feeds` (SR10012), one undo
    /// step, the clip selected, the playhead at 3, the row then `V`; `undo` puts the unused state back. Hand-worked numbers.
    #[test]
    fn striabinmonitorunusedlaywit_bin_token_lays_an_unused_sequence_reel() {
        let dir = std::env::current_exe().unwrap().parent().unwrap().join(format!("striabinmonitorunusedlaywit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (n, c) in [(7u64, [200u8, 10, 10]), (8, [10, 200, 10]), (9, [10, 10, 200])] {
            let px: Vec<u8> = [c[0], c[1], c[2], 255].repeat(16);
            let png = stria::nle_export::PngSequence.encode(4, 4, &px).unwrap().remove(0).data;
            std::fs::write(dir.join(format!("frame_{n:04}.png")), png).unwrap();
        }
        let pat = format!("{}/frame_%04d.png", dir.display());
        let c = Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false };
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        let mut face = route(&c, Face::new(EditorState::new(tl.clone()), Sources::new(&tl), c.size, PixelOrder::Rgba, false));
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, &format!("seq:SHOT:{pat},delete"), Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(face.state.timeline.tracks[0].clips.is_empty(), "SHOT is on no track");
        assert_eq!(bin_json(&c, &face), r#","bin":[{"reel":"SHOT","dur":"00:00:00:03","kind":"-","facts":"seq 7..=9 4x4"}]"#);
        let tl0 = face.state.timeline.clone();
        let depth = face.state.undo_depth();
        let errors = drive_on(&mut face, "bin:0", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        let laid = Clip::new(SourceId(0), 0, 3, 0);
        assert_eq!(face.state.timeline, tl0.place(0, laid, Mode::Insert).unwrap(), "laid on V1 at the playhead");
        assert_eq!(face.state.undo_depth(), depth + 1, "one undo step");
        assert_eq!((face.state.selected(), face.state.playhead), (Some(laid), 3));
        assert_eq!(bin_json(&c, &face), r#","bin":[{"reel":"SHOT","dur":"00:00:00:03","kind":"V","facts":"seq 7..=9 4x4"}]"#);
        assert!(drive(&mut face, "undo").is_empty());
        assert_eq!(face.state.timeline, tl0, "undo puts SHOT back on no track");
        let _ = std::fs::remove_dir_all(&dir);
        println!("striabinmonitorunusedlaywit witness: seq:SHOT,delete,bin:0 -> SHOT 0..3 at 0 on V1, undo 1, playhead 3");
    }
}

// ---- STRIABINLOSTRANGEWIT (LEDGER SR10108): the bin drag tokens on a lost sequence row (named tail block) ----
#[cfg(test)]
mod striabinlostrangewit_tests {
    use super::*;

    /// A document whose sequence reel SHOT (3 ticks on V1) failed to open: `binpress:20:9,binmove:316:9,binrelease:316:9`
    /// drags along row 0 (range 0..3 by hand: strip 20..316, `(296*3*2+296)/592` = 3) and the release is refused with the
    /// click's one text `SHOT: lost: <why>` (SR10019's `bin_lost_row`): no edit, no undo step, not dirty; `bin:0` gives
    /// the same text.
    #[test]
    fn striabinlostrangewit_drag_tokens_on_lost_row_refused() {
        let dir = std::env::current_exe().unwrap().parent().unwrap().join(format!("striabinlostrangewit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let gone = format!("{}/gone/f_%04d.png", dir.display());
        let mut tl = Timeline::new(25);
        let s = tl.add_source("SHOT", 3);
        tl.add_track(timeline_core::Kind::Video);
        tl.tracks[0].clips = vec![timeline_core::Clip::new(s, 0, 3, 0)];
        tl.sources[0].seq_path = Some(gone.clone());
        let edl_path = dir.join("shot.edl");
        std::fs::write(&edl_path, edl::write(&tl, "shot").unwrap()).unwrap();
        let c = Cli { edl: Some(edl_path.display().to_string()), synth: false, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false };
        let (opened, sources) = load(&c);
        let mut face = route(&c, Face::new(EditorState::new(opened.clone()), sources, c.size, PixelOrder::Rgba, false));
        let _ = face.notes.error.take();
        let mut presses = Vec::new();
        let click = drive_on(&mut face, "bin:0", Some((1, 0)), &mut presses); // fold3 r7: the click before the drag: after a `binpress` the bin sends buttons and drops a click as the release's twin (nle_face.rs `SMessage::BrowserClick(x, y, _) if !b.buttons => self.bin_click(x, y)`)
        assert_eq!((&face.state.timeline, face.state.undo_depth()), (&opened, 0));
        let errors = drive_on(&mut face, "binpress:20:9,binmove:316:9,binrelease:316:9", Some((1, 0)), &mut presses);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("SHOT: lost: "), "{errors:?}");
        assert!(errors[0].contains("gone"), "names the pattern: {errors:?}");
        assert_eq!((&face.state.timeline, face.state.undo_depth(), face.dirty()), (&opened, 0, false), "no edit, no undo step, not dirty");
        assert_eq!(click, errors, "the drag and the click refuse with one text");
        let _ = std::fs::remove_dir_all(&dir);
        println!("striabinlostrangewit witness: --split --bin --do binpress:20:9,binmove:316:9,binrelease:316:9 on a lost SEQPATH reel -> {}, no edit", errors[0]);
    }
}

// ---- STRIABINLOSTRANGEPAINTWIT (LEDGER SR10109): a stria-view bin drag on a lost row paints no range bar (named tail block) ----
// SR10030's guard in `Face::bin_range_paint` on the witness's road: `load` + `route`, SR9025's `binpress` / `binmove`
// tokens, and the bin blit of `Face::frames`. Written, not run; the numbers are hand-worked.
#[cfg(test)]
mod striabinlostrangepaintwit_tests {
    use super::*;

    /// The pixels of the bin's blit in `Face::frames` (the witness's one repaint).
    fn striabinlostrangepaintwit_bin_px(face: &mut Face) -> Vec<u8> {
        face.frames()
            .into_iter()
            .find_map(|m| match m {
                SMessage::SurfaceBlit { url, pixels, .. } if url == nle_face::BIN_SURFACE => Some(pixels),
                _ => None,
            })
            .expect("a bin blit")
    }

    /// SR9187's lost SHOT document (3 ticks on V1, SEQPATH a missing folder) under `--split --bin` at 320x160: the bin is
    /// (320, 18), row 0 at y 9; a press at x 20 moved to x 316 picks range (0, 3) on strip (20, 316) (hand-worked). The
    /// bin's pixels during the drag equal its pixels at rest; the release refuses by `SHOT: lost: <why>` (so the press
    /// armed a range), nothing laid, and the bin is still at rest.
    #[test]
    fn striabinlostrangepaintwit_lost_row_drag_paints_nothing() {
        let dir = std::env::current_exe().unwrap().parent().unwrap().join(format!("striabinlostrangepaintwit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let gone = format!("{}/gone/f_%04d.png", dir.display());
        let mut tl = Timeline::new(25);
        let s = tl.add_source("SHOT", 3);
        tl.add_track(timeline_core::Kind::Video);
        tl.tracks[0].clips = vec![timeline_core::Clip::new(s, 0, 3, 0)];
        tl.sources[0].seq_path = Some(gone.clone());
        let edl_path = dir.join("shot.edl");
        std::fs::write(&edl_path, edl::write(&tl, "shot").unwrap()).unwrap();
        let c = Cli { edl: Some(edl_path.display().to_string()), synth: false, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false };
        let (opened, sources) = load(&c);
        let mut face = route(&c, Face::new(EditorState::new(opened.clone()), sources, c.size, PixelOrder::Rgba, false));
        let _ = face.notes.error.take();
        let rest = striabinlostrangepaintwit_bin_px(&mut face);
        let _ = face.notes.error.take(); // fold3 r7: `Face::frames` paints the preview too, and a lost reel's preview leaves `preview: schedule: source 0 has no stream to seek` on the row; taken as after `route`
        let w = face.bin().expect("a bin").canvas.0;
        assert_eq!(timeline_core::view::bin_point(0).1, 9.0);
        assert!(timeline_core::view::bin_range(&face.state.timeline, w, 0, 20.0, 316.0).is_some(), "a range, not the click");
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "binpress:20:9,binmove:316:9", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(striabinlostrangepaintwit_bin_px(&mut face) == rest, "no range bar on a lost row");
        let errors = drive_on(&mut face, "binrelease:316:9", Some((1, 0)), &mut presses);
        assert_eq!(errors.len(), 1, "{errors:?}"); // fold3 r7: `drive_on` moves `last_error` into the errors it returns (`if let Some(e) = face.last_error.take() { errors.push(e); }`); the form of striabinlostrangewit
        assert!(errors[0].starts_with("SHOT: lost: "), "{errors:?}");
        assert_eq!((&face.state.timeline, face.state.undo_depth()), (&opened, 0), "nothing laid, no undo step");
        assert!(striabinlostrangepaintwit_bin_px(&mut face) == rest, "the bin at rest after the refusal");
        let _ = std::fs::remove_dir_all(&dir);
        println!("striabinlostrangepaintwit witness: --split --bin --do binpress:20:9,binmove:316:9 on a lost SHOT row -> bin pixels unchanged; binrelease refused SHOT: lost");
    }

    /// The control: the same drag on synth row B (not lost; y 27, x 20 to 168) paints SR9025's range bar, so the bin's
    /// pixels differ from rest: the lost test's equality is the guard, not a blit that never shows a bar.
    #[test]
    fn striabinlostrangepaintwit_live_row_drag_paints_the_bar() {
        let c = Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false };
        let (tl, src) = nle_face::synth_fixture();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, false));
        let rest = striabinlostrangepaintwit_bin_px(&mut face);
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "binpress:20:27,binmove:168:27", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(striabinlostrangepaintwit_bin_px(&mut face) != rest, "a live row's drag paints the bar");
        println!("striabinlostrangepaintwit witness: --split --bin --do binpress:20:27,binmove:168:27 on live row B -> bin pixels change");
    }
}

// ---- STRIAGAPSNOTEWITNESS (LEDGER SR10114): the close-gaps keep notes ride the witness's `"note"` field (named tail block) ----
#[cfg(test)]
mod striagapsnotewitness_tests {
    use super::*;

    /// On the synth fixture with a to-black at 20 and a from-black at 25 on V1 (V1 and A1 each gapped 20..25, one sync
    /// gap), each keep form's success line is SR990's `"note"` field, not an error: `close-gaps:keep` (V1 selected) and
    /// `close-gaps:keep:sync` keep the faded gap (an equal value: no commit), `close-gaps:keep:all` keeps V1's gap and
    /// closes A1's (one commit). A taken `zoom+` between the forms clears the note, so each line is the form's own.
    /// Numbers hand-worked from `synth_fixture` (clips at 0..10, 10..20, 25..35 on both tracks).
    #[test]
    fn striagapsnotewitness_keep_notes_on_note_field() {
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.add_transition_to_black(0, 20, timeline_core::TransitionKind::Dissolve, 3).unwrap();
        let tl = tl.add_transition_from_black(0, 25, timeline_core::TransitionKind::Dissolve, 3).unwrap();
        let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(note_json(&face), "");
        assert!(drive(&mut face, "at:12:0,close-gaps:keep").is_empty());
        assert_eq!(note_json(&face), r#","note":"close-gaps keep: closed 0 gaps, kept 1""#);
        assert_eq!((face.state.timeline.clone(), face.state.undo_depth()), (tl.clone(), 0));
        assert!(drive(&mut face, "zoom+").is_empty());
        assert_eq!(note_json(&face), "");
        assert!(drive(&mut face, "close-gaps:keep:sync").is_empty());
        assert_eq!(note_json(&face), r#","note":"close-gaps keep sync: closed 0 gaps, kept 1 gap""#);
        assert_eq!((face.state.timeline.clone(), face.state.undo_depth()), (tl.clone(), 0));
        assert!(drive(&mut face, "zoom+").is_empty());
        assert_eq!(note_json(&face), "");
        assert!(drive(&mut face, "close-gaps:keep:all").is_empty());
        assert_eq!(note_json(&face), r#","note":"close-gaps keep all: closed 1 gap, kept 1 gap""#);
        assert_eq!((face.state.timeline.clone(), face.state.undo_depth()), (tl.close_gaps_keep_all().unwrap(), 1));
        assert!(drive(&mut face, "zoom+").is_empty());
        assert_eq!(note_json(&face), "");
        println!("striagapsnotewitness: close-gaps:keep / :keep:sync / :keep:all ride \"note\"; zoom+ clears it between them");
    }
}
// ---- STRIABINMONITORWITNESS (LEDGER SR10116): `binload:` on a sequence row and a lost row (named tail block) ----
// SR9919's witness through the existing `binload:<row>` token (`source_token`) and `"source"` field (`source_json`):
// an open image sequence reel on no track loads into the source monitor as video and its insert lays on V1; a lost
// document sequence row is refused `source: <reel>: lost: <why>` and nothing loads. Test-only. Written, not run.
#[cfg(test)]
mod striabinmonitorwitness_tests {
    use super::*;
    use timeline_core::{Clip, Kind, SourceId};

    /// A folder beside the test binary holding `shot.edl`: reel SHOT (3 ticks) on NO track of one video track, its
    /// `* UNA SEQPATH` = `pattern(dir)`; the `--split --bin` Cli over it, the folder and the document as written.
    fn striabinmonitorwitness_edl(name: &str, pattern: impl Fn(&std::path::Path) -> String) -> (Cli, std::path::PathBuf, Timeline) {
        let dir = std::env::current_exe().unwrap().parent().unwrap().join(format!("striabinmonitorwitness-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut tl = Timeline::new(25);
        tl.add_source("SHOT", 3);
        tl.add_track(Kind::Video);
        tl.sources[0].seq_path = Some(pattern(&dir));
        let edl_path = dir.join("shot.edl");
        std::fs::write(&edl_path, edl::write(&tl, "shot").unwrap()).unwrap();
        let c = Cli { edl: Some(edl_path.display().to_string()), synth: false, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false, keys: None, served: false, clips: false, keymap: None, bin: true, peak_cache: false };
        (c, dir, tl)
    }

    /// `binload:0,src-next` on an unused open sequence reel: loaded with kinds [Video] at source tick 1, no edit; then
    /// `insert` lays SHOT 0..3 at 0 on V1, one undo step. Hand-worked: no marks -> `source_marked` (0, 3); `source_tracks`
    /// -> [0] (the first video track); one video track, so `link_laid` leaves the timeline as placed.
    #[test]
    fn striabinmonitorwitness_binload_plays_a_sequence_row() {
        use stria::nle_export::{AudioOut, Container, export_png};
        let (c, dir, _) = striabinmonitorwitness_edl("seq", |d| format!("{}/frames/%06d.png", d.display()));
        let (synth, synth_src) = nle_face::synth_fixture();
        let (r, _) = export_png(&synth, 0..3, &synth_src, &dir.join("frames"), AudioOut::None, Container::Mp4).unwrap();
        assert_eq!(r.frames, 3);
        let (opened, sources) = load(&c);
        let mut face = route(&c, Face::new(EditorState::new(opened.clone()), sources, c.size, PixelOrder::Rgba, false));
        assert_eq!(face.notes.error.take(), None, "the sequence opened");
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "binload:0,src-next", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        let m = face.state.source.as_ref().expect("the reel loaded");
        assert_eq!((m.src, m.kinds.clone()), (SourceId(0), vec![Kind::Video]), "a sequence reel feeds video");
        assert_eq!(source_json(&face), r#","source":{"reel":"SHOT","at":1,"in":null,"out":null}"#);
        assert!(face.state.source_view().is_some(), "the monitor's one-clip view for the frame road");
        assert_eq!((&face.state.timeline, face.state.undo_depth()), (&opened, 0), "a load pushes nothing");
        let errors = drive_on(&mut face, "insert", Some((1, 0)), &mut presses);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.tracks[0].clips, vec![Clip::new(SourceId(0), 0, 3, 0)], "SHOT 0..3 at 0 on V1");
        assert_eq!(face.state.undo_depth(), 1);
        let _ = std::fs::remove_dir_all(&dir);
        println!("striabinmonitorwitness witness: --split --bin --do binload:0,src-next,insert on an unused sequence reel -> kinds [V], at 1, SHOT 0..3 at 0 on V1, undo 1");
    }

    /// `binload:0` on a lost SEQPATH row: one error `source: SHOT: lost: <why>` naming the pattern; nothing loaded, no
    /// edit, no undo step, not dirty.
    #[test]
    fn striabinmonitorwitness_binload_refuses_a_lost_row() {
        let (c, dir, _) = striabinmonitorwitness_edl("lost", |d| format!("{}/gone/f_%04d.png", d.display()));
        let gone = format!("{}/gone/f_%04d.png", dir.display());
        let (opened, sources) = load(&c);
        let mut face = route(&c, Face::new(EditorState::new(opened.clone()), sources, c.size, PixelOrder::Rgba, false));
        let _ = face.notes.error.take();
        let mut presses = Vec::new();
        let errors = drive_on(&mut face, "binload:0", Some((1, 0)), &mut presses);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].starts_with("source: SHOT: lost: "), "{errors:?}");
        assert!(errors[0].contains(&gone), "names the pattern: {errors:?}");
        assert!(face.state.source.is_none(), "nothing loaded");
        assert_eq!(source_json(&face), "");
        assert_eq!((&face.state.timeline, face.state.undo_depth()), (&opened, 0), "no edit, no undo step");
        assert!(!face.dirty());
        let _ = std::fs::remove_dir_all(&dir);
        println!("striabinmonitorwitness witness: --split --bin --do binload:0 on a lost SEQPATH row -> source: SHOT: lost: ..., nothing loaded");
    }
}

// ---- STRIAWITNESSJSONESCFACE (LEDGER SR10088): the witness's "stats" escaped by the one rule (named tail block) ----
// `json_str` above delegates to `timeline_core::json_str`, which `Timeline::info_json` (the `"stats"` field) now calls too.

#[cfg(test)]
mod striawitnessjsonescface_tests {
    use super::*;

    /// A reel holding U+0001 prints `Z\u0001` inside the witness's `"stats"` (hand-worked), and the delegate gives the
    /// core's bytes.
    #[test]
    fn striawitnessjsonescface_stats_control() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.state.timeline.add_source("Z\u{1}", 10);
        let j = stats_json(&face);
        assert!(j.contains(r#"{"reel":"Z\u0001","clips":0}"#) && j.contains(r#""Z\u0001"]"#), "{j}");
        assert!(!j.bytes().any(|b| b < 0x20), "{j}");
        assert_eq!(json_str("a\\b\"c\n\u{1}"), timeline_core::json_str("a\\b\"c\n\u{1}"));
        println!("striawitnessjsonescface witness: {j}");
    }
}

// ---- STRIAMARKERSNOTEWIT (LEDGER SR10133): the markers note is the witness's note (named tail block) ----
// SR9342's `markers` word places `EditorState::markers_note` on the face note (`Face::markers_verb`), never on
// `last_error`: through `--do markers` the line is the witness's `"note"` field (`note_json`) and `"errors"` stays empty.
#[cfg(test)]
mod striamarkersnotewit_tests {
    use super::*;

    /// synth_fixture (25 fps): `markers` on a fresh face notes `markers: none`; with `mark` at 5 and 20 the playhead at
    /// 12 / 20 / 0 notes the count and the nearest markers (hand-worked through `markers_note`); no error, no undo step.
    #[test]
    fn striamarkersnotewit_witness_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(drive(&mut face, "markers"), Vec::<String>::new());
        assert_eq!(note_json(&face), r#","note":"markers: none""#);
        face.state.seek(5);
        assert_eq!(drive(&mut face, "mark"), Vec::<String>::new());
        face.state.seek(20);
        assert_eq!(drive(&mut face, "mark"), Vec::<String>::new());
        let depth = face.state.undo_depth();
        face.state.seek(12);
        assert_eq!(drive(&mut face, "markers"), Vec::<String>::new());
        assert_eq!(note_json(&face), r#","note":"markers: 2, previous 00:00:00:05, next 00:00:00:20""#);
        face.state.seek(20);
        assert_eq!(drive(&mut face, "markers"), Vec::<String>::new());
        assert_eq!(note_json(&face), r#","note":"markers: 2, previous 00:00:00:05""#);
        face.state.seek(0);
        assert_eq!(drive(&mut face, "markers"), Vec::<String>::new());
        assert_eq!(note_json(&face), r#","note":"markers: 2, next 00:00:00:05""#);
        assert_eq!(face.state.undo_depth(), depth, "the markers word adds no undo step");
        println!("striamarkersnotewit witness: --do markers -> {}", note_json(&face));
    }
}

// ---- STRIAMARKBETWEENWIT (LEDGER SR10134): `--do mark-markers` through the witness (named tail block) ----
#[cfg(test)]
mod striamarkbetweenwit_tests {
    use super::*;

    /// `--do ruler:5,mark,ruler:20,mark` lays M1 at 5 and M2 at 20 on `synth_fixture` (25 fps, end 35); then
    /// `ruler:12,mark-markers` (the VERBS arm of `token`, a plain seek and the word) sets the export marks 5 .. 20 in ONE
    /// undo step, and the witness line carries `"range":[5,20]` and the note; `ruler:25,mark-markers` has no next marker:
    /// 20 .. 35 (the programme end, 00:00:01:10); the word again at 25 changes nothing and adds no step. Hand-worked.
    #[test]
    fn striamarkbetweenwit_do_mark_markers_sets_range_and_note() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let errors = drive(&mut face, "ruler:5,mark,ruler:20,mark");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(markers_json(&face), r#","markers":[{"t":5,"name":"M1"},{"t":20,"name":"M2"}]"#);
        assert_eq!(range_json(&face), "");
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "ruler:12,mark-markers");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(range_json(&face), r#","range":[5,20]"#);
        assert_eq!(note_json(&face), r#","note":"mark-markers: 00:00:00:05 .. 00:00:00:20""#);
        assert_eq!(face.state.undo_depth(), depth + 1, "one undo step");
        assert!(face.dirty(), "the marks are the document's");
        let errors = drive(&mut face, "ruler:25,mark-markers");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(range_json(&face), r#","range":[20,35]"#);
        assert_eq!(note_json(&face), r#","note":"mark-markers: 00:00:00:20 .. 00:00:01:10""#, "no next marker: the programme end");
        assert_eq!(face.state.undo_depth(), depth + 2);
        let errors = drive(&mut face, "mark-markers");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(range_json(&face), r#","range":[20,35]"#);
        assert_eq!(face.state.undo_depth(), depth + 2, "unchanged marks: no step");
        println!("striamarkbetweenwit: 12 -> [5,20], 25 -> [20,35], again -> no step");
    }

    /// `--do ruler:12,mark-markers` with no marker on the timeline: the witness's errors carry the face's refusal, no
    /// range, no undo step.
    #[test]
    fn striamarkbetweenwit_do_mark_markers_refused_without_markers() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let depth = face.state.undo_depth();
        assert_eq!(drive(&mut face, "ruler:12,mark-markers"), vec![String::from("mark-markers: no marker on the timeline")]);
        assert_eq!(range_json(&face), "");
        assert_eq!(face.state.undo_depth(), depth, "a refusal is not an undo step");
    }
}

// ---- STRIAEXPORTDURATIONWIT (LEDGER SR10148): a scripted export's finished line on the witness names its wall time (named tail block) ----
// SR775 owed NLE5D-EXPORT-MESSAGE-DURATION-WITNESS: every stria-view export test paused at frame 3 and cancelled, so no
// test held that the finished line, with its ` in <t>`, reaches the witness. The line rides `last_error` (not the note),
// so `wait:export` lists it under `errors`. No JSON key, no code change.
#[cfg(test)]
mod striaexportdurationwit_tests {
    use super::*;

    /// The test's folder beside the test binary, removed on every exit road (a failed assert included).
    struct Gone(std::path::PathBuf);

    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// `export <dir> png` on the synth fixture, then `wait:export`: the face clock runs the export to its end and the one
    /// error is `export: 35 frames, <bytes> bytes, png + wav in <t> (...) -> <dir>`, t a `nle_face::wall_words` reading at
    /// or under the wall this test measured around it (bounded, not predicted); the `"export"` object is gone.
    #[test]
    fn striaexportdurationwit_wait_export_line_names_its_time() {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("striaexportdurationwit-witness");
        let _ = std::fs::remove_dir_all(&dir);
        let _gone = Gone(dir.clone());
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let t0 = std::time::Instant::now();
        assert!(face.verb(&format!("export {} png", dir.display())));
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        let errors = drive(&mut face, "wait:export");
        let outer = t0.elapsed();
        assert!(!face.busy("export"), "{errors:?}");
        assert_eq!(errors.len(), 1, "{errors:?}");
        let line = &errors[0];
        assert!(line.starts_with("export: 35 frames, "), "{line}");
        let tail = format!(" -> {}", dir.display());
        let head = line.strip_suffix(&tail).unwrap_or_else(|| panic!("no dir tail in {line}"));
        let (_, timed) = head.rsplit_once(" bytes, png + wav in ").unwrap_or_else(|| panic!("no wall time in {line}"));
        let t = timed.split(" (").next().unwrap_or(timed);
        let shown: Vec<String> = (0..=outer.as_millis() as u64 / 100).map(|k| nle_face::wall_words(std::time::Duration::from_millis(k * 100))).collect();
        assert!(shown.iter().any(|w| w == t), "{t:?} is no wall_words reading at or under {outer:?}: {line}");
        assert!(json_str(&errors.join("; ")).contains(&format!(" png + wav in {t}")), "{errors:?}");
        assert_eq!(export_json(&face), "");
        println!("striaexportdurationwit witness: {line}");
    }
}

// ---- NLEFACEEXPORTPASSJSON (LEDGER SR1097): the witness's export object names the pass (named tail block) ----
#[cfg(test)]
mod exportpassjson_tests {
    use super::*;

    /// NLEFACEEXPORTPASSJSON (SR1097): a two-pass export held at 50 of 70 (pass 2 of 2) carries `"pass":2,"passes":2` right
    /// after `"audio"`; once it is cancelled and joined the object is gone. Single-pass heads are pinned byte-exact above.
    #[test]
    fn nlefaceexportpassjson_witness_two_pass_fields() {
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("nlefaceexportpassjson-witness");
        let _ = std::fs::remove_dir_all(&dir);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.export_paused_plan(&dir, "h264", 50, nle_face::export_plan_of("bitrate 400 two-pass").unwrap()).unwrap();
        let t0 = std::time::Instant::now();
        while face.export_progress() != Some((50, 70)) {
            assert!(t0.elapsed() < std::time::Duration::from_secs(120), "reading {:?}", face.export_progress());
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(face.export_pass(), Some((2, 2)));
        let j = export_json(&face);
        let head = j.split_once(",\"eta_secs\":").map_or(j.as_str(), |(h, _)| h);
        assert_eq!(head.trim_end_matches('}'), r#","export":{"done":50,"total":70,"audio":"wav","pass":2,"passes":2"#, "{j}");
        assert!(face.cancel_export());
        assert!(face.wait_export());
        assert_eq!(export_json(&face), "");
        println!("nlefaceexportpassjson witness: {j}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- NLEFACEEXPORTJSONSCHEMA (LEDGER SR1106): the witness's export object keys, listed once (named tail block) ----
/// The keys of the witness's `"export"` object in the order [`export_json`] (the one writer) emits them. `done` / `total` /
/// `audio` are always there while an export runs; `pass` / `passes` together only when the job has more than one pass
/// (`Face::export_pass`); `eta_secs` while the face has an eta (`Face::export_eta`: from the first frame on);
/// `stalled_secs` past the stall rule (`Face::export_stall`). The bench reads the line by these names.
#[cfg_attr(not(test), allow(dead_code))]
pub const EXPORT_JSON_KEYS: [&str; 7] = ["done", "total", "audio", "pass", "passes", "eta_secs", "stalled_secs"];

#[cfg(test)]
mod exportjsonschema_tests {
    use super::*;

    /// The key names of one `export_json` line, in order (every value is a number or a comma-free quoted word).
    fn keys_of(j: &str) -> Vec<String> {
        let body = j.strip_prefix(",\"export\":{").and_then(|b| b.strip_suffix('}')).unwrap_or_else(|| panic!("not an export object: {j}"));
        body.split(',').map(|kv| kv.split_once("\":").and_then(|(k, _)| k.strip_prefix('"')).unwrap_or_else(|| panic!("{kv} in {j}")).to_string()).collect()
    }

    /// NLEFACEEXPORTJSONSCHEMA (SR1106): the two-pass hold at 50 of 70 (SR1097's fixture), read once stalled (SR825's wait
    /// shape: the flat 5 s from the start, the same 20 s ceiling), emits all seven keys in `EXPORT_JSON_KEYS`' order.
    #[test]
    fn nlefaceexportjsonschema_two_pass_stalled_walk() {
        use std::time::{Duration, Instant};
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("nlefaceexportjsonschema-walk");
        let _ = std::fs::remove_dir_all(&dir);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let start = Instant::now();
        face.export_paused_plan(&dir, "h264", 50, nle_face::export_plan_of("bitrate 400 two-pass").unwrap()).unwrap();
        while face.export_progress() != Some((50, 70)) {
            assert!(start.elapsed() < Duration::from_secs(120), "reading {:?}", face.export_progress());
            std::thread::sleep(Duration::from_millis(1));
        }
        let j = loop {
            let j = export_json(&face);
            if j.contains(",\"stalled_secs\":") {
                break j;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "the paused two-pass job never carried stalled_secs: {j}");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(keys_of(&j), EXPORT_JSON_KEYS, "{j}");
        assert!(face.cancel_export());
        assert!(face.wait_export());
        assert_eq!(export_json(&face), "");
        println!("nlefaceexportjsonschema witness: {j}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// NLEFACEEXPORTJSONSCHEMA (SR1106): a fresh single-pass job emits done / total / audio (no pass keys), a stalled_secs only
    /// past the stall rule, each key in `EXPORT_JSON_KEYS`' order. NLEFACEEXPORTJSONZERO (SR1110): read at the k = 0 hold (before
    /// the first frame, done 0, so no eta yet): exactly the three keys, where SR1106 held at 3 and had to accept eta_secs.
    #[test]
    fn nlefaceexportjsonschema_fresh_single_pass_keys() {
        use std::time::{Duration, Instant};
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("nlefaceexportjsonschema-fresh");
        let _ = std::fs::remove_dir_all(&dir);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let start = Instant::now();
        face.export_paused_at(&dir, "png", 0).unwrap();
        while start.elapsed() < Duration::from_millis(250) {
            assert_eq!(face.export_progress(), Some((0, 35)), "the k = 0 hold keeps the reading at 0");
            std::thread::sleep(Duration::from_millis(1));
        }
        let j = export_json(&face);
        let keys = keys_of(&j);
        let fresh = ["done", "total", "audio"];
        if start.elapsed() < Duration::from_secs(4) {
            assert_eq!(keys, fresh, "{j}");
        } else {
            assert!(keys == fresh || keys == ["done", "total", "audio", "stalled_secs"], "{j}");
        }
        let at: Vec<usize> = keys.iter().map(|k| EXPORT_JSON_KEYS.iter().position(|e| e == k).unwrap_or_else(|| panic!("{k} not in EXPORT_JSON_KEYS: {j}"))).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "{j}: out of EXPORT_JSON_KEYS order");
        assert!(face.cancel_export());
        assert!(face.wait_export());
        assert_eq!(export_json(&face), "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// NLEFACEEXPORTJSONSCHEMA (SR1106): seven names, none twice, and `keys_of` reads back a line of all seven.
    #[test]
    fn nlefaceexportjsonschema_keys_const() {
        assert_eq!(EXPORT_JSON_KEYS.len(), 7);
        let mut sorted = EXPORT_JSON_KEYS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 7, "a key listed twice");
        let line = r#","export":{"done":50,"total":70,"audio":"wav","pass":2,"passes":2,"eta_secs":3,"stalled_secs":6}"#;
        assert_eq!(keys_of(line), EXPORT_JSON_KEYS);
    }
}

// ---- NLEFACEEXPORTJSONZERO (LEDGER SR1110): the witness's three-key export line before the first frame (named tail block) ----
// `Face::start_export`'s progress closure is called once with reading 0 before the first frame, so `export_paused_at(.., 0)`
// holds there: the line a page sees for the whole first frame of a real export (done 0, no eta: `eta_of` guards 0) is pinned.

#[cfg(test)]
mod exportjsonzero_tests {
    use super::*;

    /// NLEFACEEXPORTJSONZERO (SR1110): a job held at k = 0 of 35 reads `,"export":{"done":0,"total":35,"audio":"wav"}` byte for
    /// byte (read fresh, under SR825's stall window), has written no frame, and the object is gone once it is cancelled and joined.
    #[test]
    fn nlefaceexportjsonzero_three_key_line_byte_exact() {
        use std::time::{Duration, Instant};
        let exe = std::env::current_exe().expect("the test binary");
        let dir = exe.parent().expect("its directory").join("nlefaceexportjsonzero-witness");
        let _ = std::fs::remove_dir_all(&dir);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let start = Instant::now();
        face.export_paused_at(&dir, "png", 0).unwrap();
        while start.elapsed() < Duration::from_millis(250) {
            assert_eq!(face.export_progress(), Some((0, 35)), "the k = 0 hold keeps the reading at 0");
            std::thread::sleep(Duration::from_millis(1));
        }
        let j = export_json(&face);
        assert!(start.elapsed() < Duration::from_secs(4), "read under the stall window");
        assert_eq!(j, r#","export":{"done":0,"total":35,"audio":"wav"}"#);
        let written = std::fs::read_dir(&dir).map(|d| d.count()).unwrap_or(0);
        assert_eq!(written, 0, "held before the first frame: no frame file in {}", dir.display());
        assert!(face.cancel_export());
        assert!(face.wait_export());
        assert_eq!(export_json(&face), "");
        println!("nlefaceexportjsonzero witness: {j}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- NLEFACEEXPORTJSONDOCOS (LEDGER SR1118): the witness line's top-level keys, listed once (named tail block) ----
/// The keys every witness line carries, in the order [`witness`] (the one writer) emits them. The conditional keys follow
/// them in this order: `meters`, `help`, `presses`, `surfaces`, `fnvs`, `export` (its keys: [`EXPORT_JSON_KEYS`]), `range`,
/// `reel`, `audio`; docs/dev/OS/05_USER_EXPERIENCE/stria-witness.md names each one's type, condition and arc.
#[cfg_attr(not(test), allow(dead_code))]
pub const WITNESS_KEYS: [&str; 18] = ["playhead", "tracks", "clips", "selection", "clip", "playing", "rate", "undo", "redo", "zoom", "w", "h", "fnv", "errors", "set", "transition", "dirty", "stats"]; // keeper fold SR10233: the keeper line's `redo` (STRIAUNDOCOUNT SR9311) and `stats` (STRIASTATSMORE SR9252), both on every line

/// The witness's one print: the line on stdout (a test build also keeps it in `WITNESS_LAST` for the schema walk).
fn witness_out(line: String) {
    #[cfg(test)]
    {
        WITNESS_LAST.with(|l| *l.borrow_mut() = line.clone());
    }
    println!("{line}");
}

#[cfg(test)]
thread_local! {
    static WITNESS_LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

#[cfg(test)]
mod witnessdocs_tests {
    use super::*;

    /// The depth-1 keys of the JSON object `j` starts with, in order, up to its close (strings skipped whole, so a `:` inside a
    /// value is no key).
    pub(super) fn top_keys(j: &str) -> Vec<String> {
        let (b, mut keys, mut depth, mut i) = (j.as_bytes(), Vec::new(), 0usize, 0usize);
        while i < b.len() {
            match b[i] {
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'"' => {
                    let start = i + 1;
                    i += 1;
                    while b[i] != b'"' {
                        i += if b[i] == b'\\' { 2 } else { 1 };
                    }
                    if depth == 1 && b.get(i + 1) == Some(&b':') {
                        keys.push(j[start..i].to_string());
                    }
                }
                _ => {}
            }
            i += 1;
        }
        keys
    }

    /// NLEFACEEXPORTJSONDOCOS (SR1118): the default synth line (the face as `main` builds it) carries exactly `WITNESS_KEYS`,
    /// none twice and no `export`; a job held at k = 0 and cancelled by the script's Esc (still on the face: `export_tick`
    /// runs only in `serve`) adds `export` last, its keys the first three of `EXPORT_JSON_KEYS`.
    #[test]
    fn nlefaceexportjsondocos_witness_keys() {
        let c = Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: false, mute: false, keys: None, served: false, clips: false, keymap: None, bin: false, peak_cache: false };
        let face = |c: &Cli| { let (tl, src) = nle_face::synth_fixture(); route(c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, c.labels).with_doc(None)) };
        assert_eq!(witness(&c, face(&c)), 0);
        let line = WITNESS_LAST.with(|l| l.borrow().clone());
        assert_eq!(top_keys(&line), WITNESS_KEYS, "{line}");
        let mut sorted = WITNESS_KEYS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), WITNESS_KEYS.len(), "a key listed twice");
        println!("nlefaceexportjsondocos witness: {line}");
        let dir = std::env::current_exe().expect("the test binary").parent().expect("its directory").join("nlefaceexportjsondocos-witness");
        let _ = std::fs::remove_dir_all(&dir);
        let c = Cli { script: Some("key:Escape".into()), ..c };
        let mut held = face(&c);
        held.export_paused_at(&dir, "png", 0).unwrap();
        assert_eq!(witness(&c, held), 0);
        let line = WITNESS_LAST.with(|l| l.borrow().clone());
        let keys = top_keys(&line);
        assert_eq!(keys[..WITNESS_KEYS.len()], WITNESS_KEYS, "{line}");
        assert_eq!(keys[WITNESS_KEYS.len()..], ["export"], "{line}: export last");
        let obj = line.split_once(",\"export\":").map(|(_, o)| o).unwrap_or_else(|| panic!("{line}"));
        assert_eq!(top_keys(obj), &EXPORT_JSON_KEYS[..3], "{line}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- NLEFACEWITNESSSCRIPTWORDSONETABLE (LEDGER SR1123): the --do words and the conditional keys, listed once (named tail block) ----
/// The `--do` words besides the transport verbs (`nle_face::VERBS`): a word, or a prefix ending `:` that takes arguments, and
/// its meaning, and its arity (the `:`-separated arguments after the word; [`NEST`]: the rest is a token). The gate, not the
/// parser: [`script_word`] checks a token's word and arity here, the arms of [`token`] parse the values; [`usage`] renders
/// the words, and the test below holds the parser to this table, the usage line and docs/dev/OS/05_USER_EXPERIENCE/stria-witness.md §4 (regenerated from it).
/// keeper fold SR10233: every script word the keeper line's parser takes (drive_on's chain, `token`'s arms, word_token),
/// so the gate refuses nothing the parser reads; the third column is the set of argument counts ([`A0`]..[`A4`], [`REST`], [`NEST`]).
#[cfg_attr(not(test), allow(dead_code))]
pub const SCRIPT_WORDS: [(&str, &str, u8); 161] = [
    ("at:", "at:<tick>:<track>, a click on that track at that tick", A2),
    ("ruler:", "ruler:<tick>, a click on the ruler", A1),
    ("press:", "press:<x>:<y>, a button press at surface pixels", A2),
    ("move:", "move:<x>:<y>, the pointer moves there", A2),
    ("release", "the button up and the click, at the last pointer", A0),
    ("key:", "key:<name>, the key as GTK sends it (key:space; key:Ctrl+a / key:Meta+a select all; key:: the colon key)", KEY),
    ("wheel:", "wheel:<n>, n notches at the last pointer (n > 0 zooms in)", A1),
    ("marquee:", "marquee:<x0>:<y0>:<x1>:<y1>, a press, a move and the release", A4),
    ("shift:", "shift:<token>, the token with MOD_SHIFT on its presses (add to the set)", NEST),
    ("alt:", "alt:<token>, the token with MOD_ALT on its presses (no snapping)", NEST),
    ("transition:", "transition:<track>:<idx>, a click on that transition (selects it)", A2),
    ("kind:", "kind:<code>, the selected transition's kind (D, W007 ...)", A1),
    ("ease:", "ease:<name>, the selected transition's ease (linear, in, out, inout)", A1),
    ("meters", "feeds the meters the tick at the playhead (the line gains meters)", A0),
    ("tick:", "tick:<n>, the face clock n times (playback steps, the hover dwell)", A1),
    ("aux:", "aux:<token>, the token on the other Surface (--two-surfaces: aux; --split: preview)", NEST),
    ("clip:", "clip:empty / clip:text, the clipboard empty or holding text for the paste keys after it", A1),
    ("recent", "a no-op that asks the line for the recent documents (`recent`)", A0),
    ("bin:", "bin:<row>, a click on that bin row (bin:header, the header slot)", A1),
    ("nudge:", "nudge:<frames|timecode>, the face word `nudge <n>` (a timecode keeps its `:`)", REST),
    ("nudge+", "the face word `nudge+` (a KEYS action)", A0),
    ("nudge+10", "the face word `nudge+10` (a KEYS action)", A0),
    ("nudge-", "the face word `nudge-` (a KEYS action)", A0),
    ("nudge-10", "the face word `nudge-10` (a KEYS action)", A0),
    ("binsize:", "binsize:<w>:<h>, the bin Surface resized", A2),
    ("binwheel:", "binwheel:<n>, n wheel notches on the bin", A1),
    ("binpress:", "binpress:<x>:<y>, a button press on the bin", A2),
    ("binmove:", "binmove:<x>:<y>, the pointer moves on the bin", A2),
    ("binrelease:", "binrelease:<x>:<y>, the button up on the bin", A2),
    ("source:", "source:<reel>, the face word `source <reel>` (the source monitor loads it)", A1),
    ("binload:", "binload:<row>, a Shift click on that bin row (its source loads)", A1),
    ("binselect:", "binselect:<row>, a Ctrl click on that bin row (that source's clips selected)", A1),
    ("wait", "the face clock until no job is busy (bounded)", A0),
    ("wait:", "wait:<kind>[:<ticks>], the face clock until that job is idle (export, proxy, normalize, loudness, thumbs)", A1 | A2),
    ("watch", "one media watch pass (its note goes to errors)", A0),
    ("rawkey:", "rawkey:<name>, the key alone, never read as a copy / paste chord", REST),
    ("emptykey:", "emptykey:<name>, the key as a surface sends it with the clipboard empty", REST),
    ("goto=", "goto=<timecode>, the face word `goto <tc>` (its `:` kept)", REST),
    ("top", "the face word `top`", A0),
    ("tail", "the face word `tail`", A0),
    ("top-ripple", "the face word `top-ripple`", A0),
    ("tail-ripple", "the face word `tail-ripple`", A0),
    ("extend-in", "the face word `extend-in`", A0),
    ("extend-out", "the face word `extend-out`", A0),
    ("extend-in-ripple", "the face word `extend-in-ripple`", A0),
    ("extend-out-ripple", "the face word `extend-out-ripple`", A0),
    ("clip-pick:", "clip-pick:<arg>, the face word `clip-pick ...`", A1),
    ("transition-pick:", "transition-pick:<arg>, the face word `transition-pick ...`", A1),
    ("select-here:", "select-here:<kind>[:alone], the face word `select-here ...`", A1 | A2),
    ("marker-every:", "marker-every:<n|HH:MM:SS:FF>, the face word `marker-every ...`", A1 | A4),
    ("key-for:", "key-for:<arg>, the face word `key-for ...`", A1),
    ("words:", "words:<arg>, the face word `words ...`", A1),
    ("key-of:", "key-of:<arg>, the face word `key-of ...`", A1),
    ("dur:", "dur:<frames|SS:FF|MM:SS:FF|HH:MM:SS:FF>, the face word `dur ...`", A1 | A2 | A3 | A4),
    ("gap:", "gap:<arg>, the face word `gap ...`", A1),
    ("track+:", "track+:<arg>, the face word `track+ ...`", A1),
    ("track-:", "track-:<arg>, the face word `track- ...`", A1),
    ("pan:", "pan:<arg>, the face word `pan ...`", A1),
    ("help:", "help:<arg>, the face word `help ...`", A1),
    ("opacity:", "opacity:<arg>, the face word `opacity ...`", A1),
    ("tc:", "tc:<arg>, the face word `tc ...`", A1),
    ("history:", "history:<arg>, the face word `history ...`", A1),
    ("close-gaps:", "close-gaps:<all|sync>, close-gaps:keep:<all|sync>, the face word `close-gaps ...`", A1 | A2),
    ("proxy:", "proxy:<arg>, the face word `proxy ...`", A1),
    ("recover:", "recover:<arg>, the face word `recover ...`", A1),
    ("undo:", "undo:<arg>, the face word `undo ...`", A1),
    ("redo:", "redo:<arg>, the face word `redo ...`", A1),
    ("target:", "target:<arg>, the face word `target ...`", A1),
    ("pan-key:", "pan-key:<arg>, the face word `pan-key ...`", A1),
    ("opacity-key:", "opacity-key:<arg>, the face word `opacity-key ...`", A1),
    ("fill-gaps:", "fill-gaps:<arg>, the face word `fill-gaps ...`", A1),
    ("fill-gaps-before:", "fill-gaps-before:<arg>, the face word `fill-gaps-before ...`", A1),
    ("doc-info:", "doc-info:<arg>, the face word `doc-info ...`", A1),
    ("gaps:", "gaps:<arg>, the face word `gaps ...`", A1),
    ("seqrate:", "seqrate:<arg>, the face word `seqrate ...`", A1),
    ("export-up:", "export-up:<arg>, the face word `export-up ...`", A1),
    ("export-down:", "export-down:<arg>, the face word `export-down ...`", A1),
    ("seq-holes:", "seq-holes:<arg>, the face word `seq-holes ...`", A1),
    ("export-drop:", "export-drop:<arg>, the face word `export-drop ...`", A1),
    ("opacity-ease:", "opacity-ease:<arg>, the face word `opacity-ease ...`", A1),
    ("keys-save:", "keys-save:<arg>, the face word `keys-save ...`", A1),
    ("keys-save!:", "keys-save!:<arg>, the face word `keys-save! ...`", A1),
    ("keys-load:", "keys-load:<arg>, the face word `keys-load ...`", A1),
    ("seq-retry:", "seq-retry:<arg>, the face word `seq-retry ...`", A1),
    ("find-clip:", "find-clip:<arg>, the face word `find-clip ...`", A1),
    ("label:", "label:<arg>, the face word `label ...`", A1),
    ("select-label:", "select-label:<arg>, the face word `select-label ...`", A1),
    ("clip-name:", "clip-name:<name>, the face word `clip-name ...` (a `:` in the name kept)", REST),
    ("stats:", "stats:<arg>, the face word `stats ...`", A1),
    ("fade-both:", "fade-both:<arg>, the face word `fade-both ...`", A1),
    ("snapshot:", "snapshot:<arg>, the face word `snapshot ...`", A1),
    ("snapshot-restore:", "snapshot-restore:<arg>, the face word `snapshot-restore ...`", A1),
    ("snapshot-drop:", "snapshot-drop:<arg>, the face word `snapshot-drop ...`", A1),
    ("split-every:", "split-every:<n|HH:MM:SS:FF>, the face word `split-every ...`", A1 | A4),
    ("split-count:", "split-count:<arg>, the face word `split-count ...`", A1),
    ("swap-next:", "swap-next:<arg>, the face word `swap-next ...`", A1),
    ("swap-prev:", "swap-prev:<arg>, the face word `swap-prev ...`", A1),
    ("move-here:", "move-here:<arg>, the face word `move-here ...`", A1),
    ("duration:", "duration:<n>[:ripple], the face word `duration ...`", A1 | A2),
    ("play-around:", "play-around:<pre>:<post> or a timecode, the face word `play-around ...`", REST),
    ("replace:", "replace:<arg>, the face word `replace ...`", A1),
    ("select-short:", "select-short:<arg>, the face word `select-short ...`", A1),
    ("select-gaps-short:", "select-gaps-short:<arg>, the face word `select-gaps-short ...`", A1),
    ("used:", "used:<arg>, the face word `used ...`", A1),
    ("copy-here:", "copy-here:<arg>, the face word `copy-here ...`", A1),
    ("track-clear:", "track-clear:<arg>, the face word `track-clear ...`", A1),
    ("track-clear-after:", "track-clear-after:<arg>, the face word `track-clear-after ...`", A1),
    ("track-clear-before:", "track-clear-before:<arg>, the face word `track-clear-before ...`", A1),
    ("clips-to:", "clips-to:<arg>, the face word `clips-to ...`", A1),
    ("attrs-paste:", "attrs-paste:<arg>, the face word `attrs-paste ...`", A1),
    ("marker-move:", "marker-move:<n|HH:MM:SS:FF>, the face word `marker-move ...`", A1 | A4),
    ("track-clear-marks:", "track-clear-marks:<arg>, the face word `track-clear-marks ...`", A1),
    ("track-cut-marks:", "track-cut-marks:<row> or :split:<row>, the face word `track-cut-marks ...`", A1 | A2),
    ("fill-gap:", "fill-gap:<arg>, the face word `fill-gap ...`", A1),
    ("fill-gap-before:", "fill-gap-before:<arg>, the face word `fill-gap-before ...`", A1),
    ("select-same-attrs:", "select-same-attrs:<arg>, the face word `select-same-attrs ...`", A1),
    ("source-select:", "source-select:<arg>, the face word `source-select ...`", A1),
    ("marker-pick:", "marker-pick:<arg>, the face word `marker-pick ...`", A1),
    ("grade-slider:", "grade-slider:<arg>, the face word `grade-slider ...`", A1),
    ("open-recent:", "open-recent:<arg>, the face word `open-recent ...`", A1),
    ("export-again:", "export-again:<form>, the face word (as-exported)", A1),
    ("duration-:", "duration-:ripple, the face word", A1),
    ("duration+:", "duration+:ripple, the face word", A1),
    ("insert:", "insert:<reel>:<in>:<out>, the face word", A3),
    ("overwrite:", "overwrite:<reel>:<in>:<out>, the face word", A3),
    ("insert-all:", "insert-all:<reel>:<in>:<out>, the face word", A3),
    ("track-gain:", "track-gain:[<channel>:]<dB>, the face word", A1 | A2),
    ("gain:", "gain:<dB>, the face word (the selection's gain)", A1),
    ("crop:", "crop:<l>:<t>:<r>:<b>, the face word", A4),
    ("pip:", "pip:<x>:<y>, pip:off, pip:<corner|step|key|unkey|prev|next|ease>, the face word", A1 | A2),
    ("scale:", "scale:<n>, the face word", A1),
    ("mark:", "mark:<name>, the face word (a `:` in the name kept)", REST),
    ("mute:", "mute:<channel>, the face word", A1),
    ("solo:", "solo:<channel>, the face word", A1),
    ("track-gain-:", "track-gain-:<channel>, the face word", A1),
    ("track-gain+:", "track-gain+:<channel>, the face word", A1),
    ("env:", "env:<dB>, a gain point at the playhead", A1),
    ("seq:", "seq:<reel>:<pattern>, the face word (a `:` in the path kept)", REST),
    ("seq-relink:", "seq-relink:<reel>:<pattern>, the face word (a `:` in the path kept)", REST),
    ("transition-all:", "transition-all:<args>, the face word", REST),
    ("transition-none:", "transition-none:<args>, the face word", REST),
    ("bin-sort:", "bin-sort:<order>[:desc], the face word", REST),
    ("bin-filter:", "bin-filter:<text>, the face word", REST),
    ("find:", "find:<q>, the help field's Enter", A1),
    ("color:", "color:<brightness>:<contrast>:<saturation>, the selected clip's grade, the face word `color ...`", A3),
    ("export-preset-run:", "export-preset-run:<name>, the face word `export-preset run <name>`", A1),
    ("export-preset-save:", "export-preset-save:<name>, the face word `export-preset save <name>`", A1),
    ("export-preset-drop:", "export-preset-drop:<name>, the face word `export-preset drop <name>`", A1),
    ("crop-l+", "the face word `crop-l+` (one side of the crop by a step)", A0),
    ("crop-l-", "the face word `crop-l-` (one side of the crop by a step)", A0),
    ("crop-t+", "the face word `crop-t+` (one side of the crop by a step)", A0),
    ("crop-t-", "the face word `crop-t-` (one side of the crop by a step)", A0),
    ("crop-r+", "the face word `crop-r+` (one side of the crop by a step)", A0),
    ("crop-r-", "the face word `crop-r-` (one side of the crop by a step)", A0),
    ("crop-b+", "the face word `crop-b+` (one side of the crop by a step)", A0),
    ("crop-b-", "the face word `crop-b-` (one side of the crop by a step)", A0),
    ("freeze:", "freeze:<len>, the face word `freeze ...`", REST),
    ("freeze-all:", "freeze-all:<len>, the face word `freeze-all ...`", REST),
    ("title:", "title:<text>, the face word `title ...`", REST),
    ("retitle:", "retitle:<text>, the face word `retitle ...`", REST),
    ("title-style:", "title-style:<words>, the face word `title-style ...`", REST),
];
/// The witness line's conditional keys in the order they follow [`WITNESS_KEYS`], each with the condition that adds it.
#[cfg_attr(not(test), allow(dead_code))]
pub const WITNESS_OPTIONAL_KEYS: [(&str, &str); 9] = [("meters", "the script has a meters token"), ("help", "the keys help shows"), ("presses", "--two-surfaces or --split"),
    ("surfaces", "--split"), ("fnvs", "--split"), ("export", "an export job is on the face"), ("range", "both range marks set"), ("reel", "a clip selected or a dwelt hover"), ("audio", "--mute (the value none)")];

#[cfg(test)]
mod scriptwords_tests {
    use super::*;

    fn fresh() -> Face {
        let (tl, src) = nle_face::synth_fixture();
        let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// keeper fold SR10233: the rows whose tokens need the bin Surface (`--split --bin`).
    const BIN_WORDS: [&str; 8] = ["bin:", "binsize:", "binwheel:", "binpress:", "binmove:", "binrelease:", "binload:", "binselect:"];

    /// A synthetic `Cli` with nothing armed (the rows' bin face sets `split` / `bin` over it).
    fn cli_none() -> Cli {
        Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: false, mute: false, keys: None, served: false, clips: false, keymap: None, bin: false, peak_cache: false }
    }

    /// keeper fold SR10233: one token per SCRIPT_WORDS row that the parser reads (the face may still refuse the word: a
    /// refusal is not `bad token`). Paths point at no directory, so no example writes a file.
    fn script_example(w: &str) -> String {
        let fixed = match w {
            "at:" => "at:12:0", "ruler:" => "ruler:5", "press:" => "press:81:100", "move:" => "move:105:100", "release" => "release", "key:" => "key:j", "wheel:" => "wheel:1", "marquee:" => "marquee:316:85:1:155",
            "shift:" => "shift:press:228:100", "alt:" => "alt:release", "transition:" => "transition:0:0", "kind:" => "kind:W007", "ease:" => "ease:in", "meters" => "meters", "tick:" => "tick:1", "aux:" => "aux:release",
            "clip:" => "clip:text", "bin:" => "bin:0", "nudge:" => "nudge:00:00:00:01", "binsize:" => "binsize:320:18", "binwheel:" => "binwheel:1", "binpress:" => "binpress:20:27", "binmove:" => "binmove:20:27",
            "binrelease:" => "binrelease:20:27", "source:" => "source:A", "binload:" => "binload:0", "binselect:" => "binselect:0", "wait:" => "wait:export", "goto=" => "goto=00:00:00:05",
            "duration-:" => "duration-:ripple", "duration+:" => "duration+:ripple", "pip:" => "pip:tl", "insert:" => "insert:A:1:2", "overwrite:" => "overwrite:A:1:2", "insert-all:" => "insert-all:A:1:2",
            "crop:" => "crop:1:1:1:1", "seq:" => "seq:S:/nonexistent-keeper/f_%04d.png", "seq-relink:" => "seq-relink:S:/nonexistent-keeper/f_%04d.png", "keys-save:" => "keys-save:/nonexistent-keeper/keys",
            "keys-save!:" => "keys-save!:/nonexistent-keeper/keys", "keys-load:" => "keys-load:/nonexistent-keeper/keys", "mute:" => "mute:A1", "solo:" => "solo:A1", "track-gain-:" => "track-gain-:A1", "track-gain+:" => "track-gain+:A1",
            _ => "",
        };
        if !fixed.is_empty() {
            return fixed.to_string();
        }
        let n = SCRIPT_WORDS.iter().find(|(r, _, _)| *r == w).map_or(0, |r| r.2);
        if !w.ends_with(':') {
            return w.to_string(); // a bare word
        }
        let k = if n == REST || n == NEST || n == KEY { 1 } else { (0..8).find(|c| n & (1u8 << c) != 0).unwrap_or(1) };
        format!("{w}{}", vec!["1"; k].join(":"))
    }

    /// NLEFACEWITNESSSCRIPTWORDSONETABLE (SR1123): every `SCRIPT_WORDS` word drives (a fresh face, its example) with no `bad token`
    /// and is in USAGE; every `VERBS` word is a token; `bogus` is the parser's `_ =>` refusal (the page's §4 is this table).
    #[test]
    fn nlefacewitnessscriptwordsonetable_words_parse() {
        for (w, _, _) in SCRIPT_WORDS {
            let ex = script_example(w); // keeper fold SR10233: an example for every row of the grown table
            let errors = if BIN_WORDS.contains(&w) { let mut f = route(&Cli { split: true, bin: true, ..cli_none() }, fresh()); drive_on(&mut f, &ex, Some((1, 0)), &mut Vec::new()) } else { drive(&mut fresh(), &ex) };
            assert!(!errors.iter().any(|e| e.starts_with("bad token")), "{ex}: {errors:?}");
            assert!(usage().contains(w), "{w} not in USAGE");
        }
        let mut face = fresh();
        for v in nle_face::VERBS { assert!(token(&mut face, v).is_some(), "{v}"); }
        assert!(token(&mut face, "bogus").is_none());
        assert_eq!(drive(&mut fresh(), "bogus"), vec!["bad token bogus".to_string()]);
        let mut words: Vec<&str> = SCRIPT_WORDS.iter().map(|(w, _, _)| *w).collect();
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), SCRIPT_WORDS.len(), "a word listed twice");
    }

    /// NLEFACEWITNESSSCRIPTWORDSONETABLE (SR1123): nine distinct conditional keys, none a `WITNESS_KEYS` key; ONE run arms them
    /// all (--split, --mute, a held export Esc cancels, marks, a selection, meters, help last) and the line is the two lists in order.
    #[test]
    fn nlefacewitnessscriptwordsonetable_optional_keys() {
        let keys: Vec<&str> = WITNESS_OPTIONAL_KEYS.iter().map(|(k, _)| *k).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 9, "a key listed twice");
        assert!(keys.iter().all(|k| !WITNESS_KEYS.contains(k)), "{keys:?}");
        let c = Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: Some("ruler:5,in,ruler:15,out,at:12:0,meters,key:Escape,help".into()), out: None, labels: false, two: false, split: true, mute: true, keys: None, served: false, clips: false, keymap: None, bin: false, peak_cache: false };
        let dir = std::env::current_exe().expect("the test binary").parent().expect("its directory").join("nlefacewitnessscriptwordsonetable-witness");
        let _ = std::fs::remove_dir_all(&dir);
        let (tl, src) = nle_face::synth_fixture();
        let mut face = route(&c, Face::new(EditorState::new(tl), src, c.size, PixelOrder::Rgba, c.labels).with_doc(None));
        face.export_paused_at(&dir, "png", 0).unwrap();
        assert_eq!(witness(&c, face), 0);
        let line = WITNESS_LAST.with(|l| l.borrow().clone());
        let want: Vec<&str> = WITNESS_KEYS.iter().copied().chain(keys).collect();
        assert_eq!(super::witnessdocs_tests::top_keys(&line), want, "{line}");
        println!("nlefacewitnessscriptwordsonetable witness: {line}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- NLEFACEWITNESSTABLEDRIVENPARSER (LEDGER SR1129): the --do table gates the parser and renders the usage line (named tail block) ----
/// A [`SCRIPT_WORDS`] arity: the rest after the word is a whole token (`shift:` / `alt:` / `aux:`).
pub const NEST: u8 = u8::MAX;
/// keeper fold SR10233: a [`SCRIPT_WORDS`] arity is the SET of `:`-separated argument counts a word takes, one bit per count
/// (`dur:` takes 1, 2, 3 or 4: `A1 | A2 | A3 | A4`); [`REST`] a free rest (a name, a path, a timecode: any count, its `:` kept).
pub const A0: u8 = 1;
/// One argument.
pub const A1: u8 = 1 << 1;
/// Two arguments.
pub const A2: u8 = 1 << 2;
/// Three arguments.
pub const A3: u8 = 1 << 3;
/// Four arguments.
pub const A4: u8 = 1 << 4;
/// A free rest after the word: any number of `:`-separated parts (`seq:SHOT:c:/f_%04d.png`, `goto=00:00:01:00`).
pub const REST: u8 = u8::MAX - 1;
/// keeperfix (SR10234): exactly one key name after the word, where the name may itself be the single character `:` (`key::`,
/// the colon key, track-gain- in the face's KEYS); `key:a:b` is refused as trunk's gate refused it (SR1129). Answers 1.
pub const KEY: u8 = u8::MAX - 2;

/// The [`SCRIPT_WORDS`] row whose word heads `tok` (`<word>:` through its first `:` or `=`, else the whole token) and the count of
/// `:`-separated arguments, when the row's set holds that count (a [`NEST`] row takes any rest and answers NEST, a [`REST`] row
/// any count); None otherwise. A token that is no row's word is answered by nle_face::VERBS (the whole token, arity 0; SR1132).
pub fn script_word(tok: &str) -> Option<(&'static str, u8)> {
    let head = tok.find([':', '=']).map_or(tok, |i| &tok[..=i]); // keeper fold SR10233: `goto=` heads at its `=`
    let Some(&(w, _, n)) = SCRIPT_WORDS.iter().find(|(w, _, _)| *w == head) else { return nle_face::VERBS.iter().find(|v| **v == tok).map(|v| (*v, 0)); }; // NLEFACEWITNESSVERBSINTABLE (SR1132): a transport verb, arity 0
    let c = tok.matches(':').count() - head.matches(':').count() + usize::from(head.ends_with(':')); // the `:`-separated arguments after the word
    match n {
        NEST => Some((w, NEST)),
        REST => Some((w, c.min(u8::MAX as usize - 2) as u8)),
        KEY => (c == 1 || tok.strip_prefix(w) == Some(":")).then_some((w, 1)), // keeperfix (SR10234): one name, `:` itself one
        _ => (c < 8 && n & (1u8 << c) != 0).then_some((w, c as u8)), // keeper fold SR10233: the count is one of the row's set
    }
}

/// The usage line: [`USAGE_HEAD`], then `verbs, ` and the table's words.
fn usage() -> String {
    format!("{USAGE_HEAD}verbs, {})", SCRIPT_WORDS.iter().map(|(w, _, _)| *w).collect::<Vec<_>>().join(", "))
}

#[cfg(test)]
mod tabledriven_tests {
    use super::*;

    /// NLEFACEWITNESSTABLEDRIVENPARSER (SR1129): the table gates `token` by word and arity (the VERBS beside it); the arms parse values.
    #[test]
    fn nlefacewitnesstabledrivenparser_gate() {
        assert_eq!(script_word("at:12:0"), Some(("at:", 2)));
        assert!(script_word("at:12").is_none() && script_word("release:1").is_none());
        assert_eq!(script_word("release"), Some(("release", 0)));
        assert_eq!(script_word("shift:at:12:0"), Some(("shift:", NEST)));
        assert_eq!(script_word("key:Ctrl+a"), Some(("key:", 1)));
        assert!(script_word("key:a:b").is_none(), "a key name carries no `:` (the one behaviour change: was BrowserKey(a:b))");
        assert_eq!(script_word("key::"), Some(("key:", 1)), "keeperfix SR10234: `key::` is ONE key name, the colon key (track-gain-, SR926)");
        assert!(script_word("key:::").is_none() && script_word("key::a").is_none() && script_word("key:a:").is_none(), "keeperfix SR10234: only the bare colon is a name with a `:`");
        assert_eq!(script_word("wheel:-2"), Some(("wheel:", 1)));
        assert_eq!(script_word("marquee:1:2:3:4"), Some(("marquee:", 4)));
        assert!(script_word("bogus").is_none() && script_word("help") == Some(("help", 0)), "SR1132: help is a verb, arity 0");
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(token(&mut face, "help").is_some() && token(&mut face, "kind").is_some());
        assert!(token(&mut face, "at:12").is_none() && token(&mut face, "shift:at:12").is_none() && token(&mut face, "bogus").is_none());
        assert!(token(&mut face, "at:12:0").is_some() && token(&mut face, "shift:at:12:0").is_some());
        assert!(token(&mut face, "key:a:b").is_none() && token(&mut face, "key::").is_some(), "keeperfix SR10234: the gate refuses key:a:b and takes the colon key");
    }

    /// NLEFACEWITNESSTABLEDRIVENPARSER (SR1129): the usage line's word list is the table; the head carries no script word.
    #[test]
    fn nlefacewitnesstabledrivenparser_usage() {
        let u = usage();
        assert!(u.starts_with(USAGE_HEAD) && u.contains("(SCRIPT: verbs, ") && u.ends_with(')'), "{u}");
        for (w, _, _) in SCRIPT_WORDS {
            assert!(u.contains(w), "{w} not in usage()");
            assert!(!USAGE_HEAD.contains(w), "{w} in USAGE_HEAD");
        }
    }
}

// ---- NLEFACEWITNESSVERBSINTABLE (LEDGER SR1132): the verbs answered by script_word, the dead help arm gone (named tail block) ----
#[cfg(test)]
mod verbsintable_tests {
    use super::*;

    /// NLEFACEWITNESSVERBSINTABLE (SR1132): `script_word` answers a VERBS token whole at arity 0 (a verb takes no argument); `help`
    /// reaches the VERBS arm with the message the deleted `["help"]` arm built.
    #[test]
    fn nlefacewitnessverbsintable_gate() {
        assert_eq!((script_word("play"), script_word("help"), script_word("kind")), (Some(("play", 0)), Some(("help", 0)), Some(("kind", 0))));
        assert_eq!(script_word("kind:W007"), Some(("kind:", 1)));
        assert!(script_word("play:1").is_none() && script_word("bogus").is_none());
        for v in nle_face::VERBS { assert_eq!(script_word(v), Some((v, 0)), "{v}"); }
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(format!("{:?}", token(&mut face, "help")), format!("{:?}", Some(vec![SMessage::Input { target: SURFACE.into(), text: "help".to_string() }])));
        assert!(token(&mut face, "play:1").is_none());
    }
}
