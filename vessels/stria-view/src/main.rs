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
//! that tick) and `ruler:<tick>` (a click on the ruler). NLE2B (SR208), the gestures as a face sends them:
//! `press:<x>:<y>` / `move:<x>:<y>` (surface pixels), `release` (at the last pointer: `BrowserButton` up + `BrowserClick`),
//! `key:<name>` (as GTK sends it: `BrowserKey`, plus `BrowserText` for a one-character key; `key:space` types a space)
//! and `wheel:<n>` (n notches at the last pointer, n > 0 up = zoom in). The JSON line also carries `playing`, `rate`
//! and the selected clip as `clip: "<at>:<src_in>:<src_out>"`. NLE2c (SR217): `shift:<token>` / `alt:<token>` set
//! `MOD_SHIFT` / `MOD_ALT` in the `mods` of every press the token sends (NLE2-MODS SR306, as both faces send them: add to
//! the set / no snapping), `marquee:<x0>:<y0>:<x1>:<y1>` is a press, a move and the release, `key:Ctrl+a` /
//! `key:Meta+a` is the `BrowserSelectAll` both faces send for it, and the JSON line ends with the set's size `set`.
//! NLE3d (SR302): `transition:<track>:<idx>` clicks that transition's widget (selecting it; `delete`, `[` / `]` then edit
//! it), and the JSON line ends with `transition` (the selected one and its thumbnail's size, or `null`).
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
//! NLEFACEEXPORT (SR694): `export` (the Export button, `--do export`) runs the face's export off its thread; while it runs the JSON line carries `"export":{"done":<n>,"total":<m>}` after the other fields (the default line unchanged).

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
    mute: bool,
}

/// SURFACEID (SR332): the second Surface of `--two-surfaces` (no painter: a press on it must not reach the editor).
const AUX_SURFACE: &str = "stria.nle.aux";

const USAGE: &str = "usage: stria-view <edl> [--fps N] --src REEL=<media> ... | --synth  [--size WxH] [--do SCRIPT] [--out shot.rgba] [--labels] [--two-surfaces | --split] [--mute]  (SCRIPT: verbs, at:T:ROW, ruler:T, press:X:Y, move:X:Y, release, key:NAME, wheel:N, marquee:X0:Y0:X1:Y1, shift:TOKEN, alt:TOKEN, transition:T:I, meters, tick:N, aux:TOKEN)";

fn die(msg: String) -> ! {
    eprintln!("stria-view: {msg}");
    std::process::exit(1)
}

fn cli() -> Cli {
    let mut c = Cli { edl: None, synth: false, fps: 25, srcs: Vec::new(), size: (960, 540), script: None, out: None, labels: false, two: false, split: false, mute: false };
    let mut a = std::env::args().skip(1);
    while let Some(arg) = a.next() {
        match arg.as_str() {
            "--synth" => c.synth = true,
            "--labels" => c.labels = true,
            "--two-surfaces" => c.two = true,
            "--split" => c.split = true,
            "--mute" => c.mute = true, // NLEPLAYAUDIO (SR676): the window plays no sound
            "--fps" => c.fps = a.next().and_then(|s| s.parse().ok()).unwrap_or_else(|| die(USAGE.into())),
            "--size" => {
                let v = a.next().unwrap_or_default();
                let (w, h) = v.split_once('x').unwrap_or_else(|| die(USAGE.into()));
                c.size = (w.parse().unwrap_or(960), h.parse().unwrap_or(540));
            }
            "--src" => {
                let v = a.next().unwrap_or_else(|| die(USAGE.into()));
                let (r, p) = v.split_once('=').unwrap_or_else(|| die(USAGE.into()));
                c.srcs.push((r.to_string(), p.to_string()));
            }
            "--do" => c.script = a.next(),
            "--out" => c.out = a.next(),
            "--help" | "-h" => {
                eprintln!("{USAGE}");
                std::process::exit(0);
            }
            _ if !arg.starts_with('-') => c.edl = Some(arg),
            _ => die(USAGE.into()),
        }
    }
    if (c.edl.is_none() && !c.synth) || (c.two && c.split) {
        die(USAGE.into());
    }
    c
}

/// The timeline and its media: the EDL's reels each from its `--src` (tools/nle's flag), or the synthetic fixture.
fn load(c: &Cli) -> (Timeline, Sources) {
    let Some(path) = c.edl.as_deref() else { return nle_face::synth_fixture() };
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| die(format!("{path}: {e}")));
    let tl = edl::parse(&text, c.fps).unwrap_or_else(|e| die(format!("{path}: {e}")));
    let mut sources = Sources::new(&tl);
    for s in tl.sources.iter().filter(|s| s.title.is_none()) { // STRIATITLECLIP (SR828): a title source has no file
        let Some((_, p)) = c.srcs.iter().find(|(r, _)| *r == s.reel) else { die(format!("no --src for reel {}", s.reel)) };
        let bytes = std::fs::read(p).unwrap_or_else(|e| die(format!("{p}: {e}")));
        sources.add(s.id, bytes).unwrap_or_else(|e| die(format!("{p}: {e}")));
    }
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
fn token(face: &Face, tok: &str) -> Option<Vec<SMessage>> {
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
    }
    if let Some(name) = tok.strip_prefix("key:") {
        let (key, text) = if name == "space" { (name, " ") } else { (name, name) };
        let mut out = vec![SMessage::BrowserKey(key.to_string())];
        if text.chars().count() == 1 {
            out.push(SMessage::BrowserText(text.to_string()));
        }
        return Some(out);
    }
    let parts: Vec<&str> = tok.split(':').collect();
    let one = match parts.as_slice() {
        ["at", t, row] => {
            let (x, y) = l.point(row.parse().ok()?, num(t)?);
            SMessage::BrowserClick(x, y, 0)
        }
        ["transition", t, i] => {
            let (t, i) = (t.parse::<usize>().ok()?, i.parse::<usize>().ok()?);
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
        [w @ ("kind" | "ease" | "marker-move" | "marker-pick" | "marker-find" | "marker-find-prev" | "marker-find-next" | "marker-find-first" | "marker-find-last" | "marker-find-nth" | "marker-find-marks" | "marker-find-colour"), arg @ ..] if arg.len() == 1 || (*w == "marker-move" && arg.len() == 4) || (matches!(*w, "marker-pick" | "marker-find" | "marker-find-prev" | "marker-find-next" | "marker-find-first" | "marker-find-last" | "marker-find-nth" | "marker-find-marks" | "marker-find-colour") && !arg.is_empty()) => SMessage::Input { target: SURFACE.into(), text: format!("{w} {}", arg.join(if matches!(*w, "marker-pick" | "marker-find" | "marker-find-prev" | "marker-find-next" | "marker-find-first" | "marker-find-last" | "marker-find-nth" | "marker-find-marks" | "marker-find-colour") { " " } else { ":" })) }, // STRIAMARKERFINDCOLOUR (SR9683): `marker-find-colour:red:Scene:A` is `marker-find-colour red Scene A` (as the find words ride it); STRIAMARKERFINDMARKS (SR9662): `marker-find-marks:Scene:A` is `marker-find-marks Scene A` (as the find words ride it); STRIAMARKERFINDNTH (SR9633): `marker-find-nth:2:Scene:A` is `marker-find-nth 2 Scene A` (as the find words ride it); STRIAMARKERFINDENDS (SR9606): `marker-find-first:Scene:A` is `marker-find-first Scene A`, `marker-find-last` the same (as marker-find-next rides it); STRIAMARKERFINDNEXT (SR9573): `marker-find-next:Scene:A` is `marker-find-next Scene A` (as marker-find rides it); STRIAMARKERFIND (SR9557): `marker-find:Scene:A` is `marker-find Scene A` (as marker-pick rides it); STRIAMARKERPICKNAME (SR9540): `marker-pick:Scene:A` is `marker-pick Scene A` (the parts joined by a space; a name holding `:` or `,` cannot ride a token); STRIAMARKERPICK (SR9511): `marker-pick:2`; STRIAMARKERMOVETC (SR9401): `marker-move:00:00:00:20`; STRIAMARKERMOVE (SR9385): `marker-move:20`; NLETRANSITIONFACE (SR691): `kind:W007`, `ease:in`
        ["help"] => SMessage::Input { target: SURFACE.into(), text: "help".into() }, // NLE5DKEYSHELP (SR744) / NLE5DKEYSHELPBUTTON (SR765): the keys help word and button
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
    let mut errors = Vec::new();
    for tok in script.split(',').filter(|t| !t.is_empty()) {
        let (tok, aux) = match tok.strip_prefix("aux:") { Some(rest) => (rest, true), None => (tok, false) };
        match if tok == "meters" { face.feed_meters(face.state.playhead, 1); Some(Vec::new()) } else { tick_token(face, tok).or_else(|| token(face, tok)) } { // STRIAINFOREELHOVERDELAY (SR789): `tick:<n>` steps the face clock n times (file tail)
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
        if let Some(e) = face.last_error.take() {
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
    let mut errors = drive_on(&mut face, c.script.as_deref().unwrap_or(""), surfaces, &mut presses);
    let blits = face.frames();
    let fnvs = blits_json(c, &blits);
    let Some(SMessage::SurfaceBlit { width, height, pixels, .. }) = blits.into_iter().last() else { return 1 };
    if let Some(e) = face.last_error.take() {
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
    let clip = st.selected().map(|c| format!("\"{}:{}:{}\"", c.at, c.src_in, c.src_out)).unwrap_or_else(|| "null".into());
    let err = errors.join("; ").replace('"', "'");
    let meters = meters_json(c, &face) + &help_json(&face); // NLE5DKEYSHELP (SR744): `"help":true` while the keys help shows (file tail)
    let presses = presses_json(c, &presses); let export = export_json(&face) + &range_json(&face) + &reel_json(&face) + &markers_json(&face); // NLEFACEEXPORT (SR694): the running export's reading (file tail); NLE5DEXPORTRANGE (SR717): the marks' range (file tail); STRIAINFOREEL (SR743): the selected reel (file tail); STRIAMARKERS (SR835): the markers (file tail)
    println!(
        "{{\"playhead\":{},\"tracks\":{},\"clips\":{},\"selection\":{sel},\"clip\":{clip},\"playing\":{},\"rate\":{},\"undo\":{},\"zoom\":{},\"w\":{width},\"h\":{height},\"fnv\":\"{:016x}\",\"errors\":\"{err}\",\"set\":{},\"transition\":{},\"dirty\":{}{meters}{presses}{fnvs}{export}{}}}",
        st.playhead,
        st.timeline.tracks.len(),
        clips,
        face.playing,
        face.rate,
        st.undo_depth(),
        st.zoom,
        nle_face::fnv1a(&pixels),
        st.set.len(),
        transition_json(&face),
        face.dirty(),
        if c.mute { ",\"audio\":\"none\"" } else { "" } // NLEPLAYAUDIO (SR676): the witness opens no device
    );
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
    let c = cli();
    let (tl, sources) = load(&c);
    let windowed = cfg!(any(target_os = "macos", all(target_os = "linux", feature = "gtk")));
    if c.script.is_some() || c.out.is_some() || c.two || !windowed {
        let face = route(&c, Face::new(EditorState::new(tl), sources, c.size, PixelOrder::Rgba, c.labels).with_doc(c.edl.as_deref().map(std::path::Path::new)));
        std::process::exit(witness(&c, face));
    }

    let title = c.edl.as_deref().and_then(|p| std::path::Path::new(p).file_name()).and_then(|s| s.to_str()).unwrap_or("synthetic").to_string();
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    let synapse = Synapse::new();
    let mut engine: Option<Box<dyn std::any::Any>> = None; // NLEPLAYAUDIO (SR676): the audio engine, held for the process life
    {
        let rx = synapse.subscribe();
        let face = play_audio(&c, &mut engine, route(&c, Face::new(EditorState::new(tl), sources, c.size, PixelOrder::Rgba, true).with_doc(c.edl.as_deref().map(std::path::Path::new))));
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
        assert_eq!(row.len(), nle_face::VERBS.len());
        for b in row {
            let TetraNode::Button { action, .. } = b else { panic!("not a button") };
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
        let c = Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: true, split: false, mute: false };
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
        let face0 = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face0, "save").as_deref(), Some([SMessage::Input { text, .. }]) if text == "save"));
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
    let kind = match x.kind {
        timeline_core::TransitionKind::Dissolve => "D".to_string(),
        timeline_core::TransitionKind::Wipe(d) => format!("W{:03}", d.code()),
    };
    let still = face.transition_still().map(|s| format!("\"{}x{}\"", s.width, s.height)).unwrap_or_else(|| "null".into());
    format!(
        "{{\"track\":{t},\"idx\":{i},\"at\":{},\"dur\":{},\"kind\":\"{kind}\",\"ease\":\"{}\",\"from_black\":{},\"still\":{still}}}",
        x.at, x.dur, x.ease.name(), x.from_black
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
        button("in", "Range In"), button("out", "Range Out"), // NLE5DEXPORTRANGE (SR717): the export range's marks at the playhead
        button("kind", "Kind"), button("ease", "Ease"), // NLETRANSITIONFACE (SR691): the selected transition's kind / ease cycle
        button("slip-", "Slip -"), button("slip+", "Slip +"), button("slide-", "Slide -"), button("slide+", "Slide +"), // NLE3ESLIPFACE (SR737): one-frame slip / slide of the selected clip
        button("mark", "Mark"), button("unmark", "Unmark"), // STRIAMARKERS (SR835): a named marker at the playhead (`M<n>`) / the one there removed
        button("title", "Title"), // STRIATITLECLIP (SR828): a 5 s title card at the playhead (THE `title` verb)
        button("marker-", "Marker <"), button("marker+", "Marker >"), button("cut-", "Cut <"), button("cut+", "Cut >"), // STRIAMARKERJUMP (SR894): the playhead to the previous / next marker / clip edge (view words)
        button("marker colour", "Marker Colour"), button("marker range", "Marker Range"), // STRIAMARKERJUMPKEYSNEXT (SR984): the playhead's marker's next colour / its range to the playhead
        button("marker-left", "Move Marker <"), button("marker-right", "Move Marker >"), // STRIAMARKERSTEP (SR9343): the playhead's marker one tick earlier / later, the playhead with it (ONE commit)
        button("marker-info", "Marker ?"), // STRIAMARKERINFO (SR9440): a note naming the playhead's or the nearest marker (a view word)
        button("marker-list", "Markers ?"), // STRIAMARKERLIST (SR9468): a note listing up to five markers around the playhead (a view word)
        TetraNode::Button { id: "marker-pick".into(), label: "Pick Marker".into(), action: SMessage::Input { target: SURFACE.into(), text: "marker-pick 1".into() } }, // STRIAMARKERPICK (SR9511): the playhead to the first marker, the marker-info note (a view word; a literal: the helper would make the id `marker-pick 1`)
        TetraNode::Button { id: "marker-find".into(), label: "Find Marker".into(), action: SMessage::Input { target: SURFACE.into(), text: "marker-find M".into() } }, // STRIAMARKERFIND (SR9557): a note listing the markers whose name holds `M` (a view word; a literal: the helper would make the id `marker-find M`)
        TetraNode::Button { id: "marker-find-prev".into(), label: "Find Prev Marker".into(), action: SMessage::Input { target: SURFACE.into(), text: "marker-find-prev M".into() } }, // STRIAMARKERFINDNEXT (SR9573): the playhead to the previous marker whose name holds `M` (a view word; a literal)
        TetraNode::Button { id: "marker-find-next".into(), label: "Find Next Marker".into(), action: SMessage::Input { target: SURFACE.into(), text: "marker-find-next M".into() } }, // STRIAMARKERFINDNEXT (SR9573): the playhead to the next marker whose name holds `M` (a view word; a literal)
        TetraNode::Button { id: "marker-find-first".into(), label: "Find First Marker".into(), action: SMessage::Input { target: SURFACE.into(), text: "marker-find-first M".into() } }, // STRIAMARKERFINDENDS (SR9606): the playhead to the first marker whose name holds `M` (a view word; a literal)
        TetraNode::Button { id: "marker-find-last".into(), label: "Find Last Marker".into(), action: SMessage::Input { target: SURFACE.into(), text: "marker-find-last M".into() } }, // STRIAMARKERFINDENDS (SR9606): the playhead to the last marker whose name holds `M` (a view word; a literal)
        TetraNode::Button { id: "marker-find-nth".into(), label: "Find Nth Marker".into(), action: SMessage::Input { target: SURFACE.into(), text: "marker-find-nth 1 M".into() } }, // STRIAMARKERFINDNTH (SR9633): the playhead to the first marker whose name holds `M` by its place (a view word; a literal)
        TetraNode::Button { id: "marker-find-marks".into(), label: "Find Marks".into(), action: SMessage::Input { target: SURFACE.into(), text: "marker-find-marks M".into() } }, // STRIAMARKERFINDMARKS (SR9662): the in / out marks from the first to the last marker whose name holds `M` (one undo step; a literal `M`, as the find buttons send)
        TetraNode::Button { id: "marker-find-colour".into(), label: "Find Colour".into(), action: SMessage::Input { target: SURFACE.into(), text: "marker-find-colour red M".into() } }, // STRIAMARKERFINDCOLOUR (SR9683): every marker whose name holds `M` coloured red (one undo step; a literal `M`, as the find buttons send)
        button("help", "?"), // NLE5DKEYSHELPBUTTON (SR765): the keys help overlay on / off (THE `help` verb, like `?`)
    ])
}

/// NLE2-SPLIT (SR339): the preview Surface (number 0) over the transport row, the tracks Surface (number 1) under it.
fn split_tree() -> TetraNode {
    TetraNode::VStack(vec![TetraNode::Surface { id: PREVIEW_SURFACE.into() }, transport(), TetraNode::Surface { id: TRACKS_SURFACE.into() }])
}

/// The tree this run declares: `--split`'s, else the editor tree (with `--two-surfaces` its aux Surface).
fn tree(c: &Cli) -> TetraNode {
    if c.split { split_tree() } else if c.two { editor_tree_for(true) } else { editor_tree() }
}

/// The face routed by the tree's `SurfaceMap`: split over the preview and tracks Surfaces, else on the editor's.
fn route(c: &Cli, face: Face) -> Face {
    let map = SurfaceMap::of(&tree(c));
    if c.split {
        face.on_surfaces(map.number(PREVIEW_SURFACE).unwrap_or(0), map.number(TRACKS_SURFACE).unwrap_or(1))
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
        let c = Cli { edl: None, synth: true, fps: 25, srcs: Vec::new(), size: (320, 160), script: None, out: None, labels: false, two: false, split: true, mute: false };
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
    face.export_progress().map(|(d, t)| format!(",\"export\":{{\"done\":{d},\"total\":{t},\"audio\":\"{}\"{}}}", face.export_audio().unwrap_or_default(), face.export_eta().map(|e| format!(",\"eta_secs\":{}", nle_face::eta_secs(e))).unwrap_or_default() + &face.export_stall().map(|s| format!(",\"stalled_secs\":{}", nle_face::eta_secs(s))).unwrap_or_default())).unwrap_or_default() // NLE5DEXPORTMESSAGEAUDIO (SR756): the running job's audio word; NLE5DEXPORTMESSAGEETA (SR796): eta_secs while known; NLE5DEXPORTMESSAGEETASTALLWITNESS (SR825): stalled_secs while stalled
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
        assert!(matches!(token(&face, "in").as_deref(), Some([SMessage::Input { text, .. }]) if text == "in"));
        assert!(matches!(token(&face, "out").as_deref(), Some([SMessage::Input { text, .. }]) if text == "out"));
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
    face.reel_line().map(|s| format!(",\"reel\":\"{}\"", s.replace('"', "'"))).unwrap_or_default()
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
        assert_eq!(drive(&mut face, "kind:W008"), vec![format!("kind W008: {}", timeline_core::EditError::Transition)]);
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
    /// absent); `key:?` shows it; a following `key:j` only dismisses it (no shuttle: not playing, rate 1).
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
        let errors = drive(&mut f, "key:j");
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
        face.tick();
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

// ---- STRIAMARKERS (LEDGER SR835): the witness's markers (named tail block) ----
/// The witness's `"markers"` field: every marker as `{"t":<tick>,"name":"<name>"}` in tick order, only when the timeline
/// holds one (a `"` in a name shown `'`, `reel_json`'s rule); the default line is unchanged.
fn markers_json(face: &Face) -> String {
    let m = &face.state.timeline.markers;
    if m.is_empty() {
        return String::new();
    }
    let items: Vec<String> = m.iter().map(|k| format!("{{\"t\":{},\"name\":\"{}\"{}}}", k.at, k.name.replace('"', "'"), marker_style_json(k))).collect(); // STRIAMARKERJUMPKEYSNEXT (SR984): `"colour"` / `"len"` when not the default (file tail)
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
        assert_eq!(drive(&mut face, "mark"), vec!["marked M1 at 00:00:00:00".to_string()]);
        assert_eq!(markers_json(&face), r#","markers":[{"t":0,"name":"M1"}]"#);
        assert_eq!(drive(&mut face, "ruler:12,mark"), vec!["marked M2 at 00:00:00:12".to_string()]);
        assert_eq!(markers_json(&face), r#","markers":[{"t":0,"name":"M1"},{"t":12,"name":"M2"}]"#);
        println!("striamarkers witness: {}", markers_json(&face));
        assert_eq!(drive(&mut face, "unmark,ruler:0,unmark"), vec!["unmarked M2 at 00:00:00:12".to_string(), "unmarked M1 at 00:00:00:00".to_string()]);
        assert_eq!(markers_json(&face), "");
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
        assert!(matches!(&row[n - 3], TetraNode::Button { id, .. } if id == "marker colour"));
        assert!(matches!(&row[n - 2], TetraNode::Button { id, .. } if id == "marker range"));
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
        assert!(matches!(token(&face, "marker-move:20").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-move 20"));
        assert!(!nle_face::VERBS.contains(&"marker-move"));
        face.state.seek(12);
        assert!(face.verb("mark"));
        let _ = face.last_error.take();
        let errors = drive(&mut face, "marker-move:20");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.playhead, face.state.timeline.marker_at(20).map(|m| m.name.clone())), (20, Some("M1".to_string())));
        println!("striamarkermove witness: {}", markers_json(&face));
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
        assert!(matches!(token(&face, "marker-move:00:00:00:20").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-move 00:00:00:20"));
        assert!(token(&face, "kind:a:b").is_none());
        assert!(token(&face, "marker-move:00:20").is_none());
        face.state.seek(12);
        assert!(face.verb("mark"));
        let _ = face.last_error.take();
        let errors = drive(&mut face, "marker-move:00:00:00:20");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((face.state.playhead, face.state.timeline.marker_at(20).map(|m| m.name.clone())), (20, Some("M1".to_string())));
        println!("striamarkermovetc witness: {}", markers_json(&face));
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
        assert!(matches!(token(&face, "marker-info").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-info"));
        assert!(face.verb("mark"));
        let _ = face.last_error.take();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "marker-info");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("marker-info: M1 at 00:00:00:00, 1 of 1"));
        assert_eq!(face.state.undo_depth(), depth);
        println!("striamarkerinfo witness: {}", face.message_text().unwrap_or_default());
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
        assert!(matches!(token(&face, "marker-list").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-list"));
        assert!(face.verb("mark"));
        let _ = face.last_error.take();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "marker-list");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("marker-list: [M1 00:00:00:00]"));
        assert_eq!(face.state.undo_depth(), depth);
        println!("striamarkerlist witness: {}", face.message_text().unwrap_or_default());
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
        assert!(matches!(token(&face, "marker-pick:2").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-pick 2"));
        assert!(matches!(token(&face, "marker-pick").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-pick"));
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

// ---- STRIAMARKERPICKNAME (LEDGER SR9540): the `marker-pick:<name>` token (named tail block) ----

#[cfg(test)]
mod striamarkerpickname_tests {
    use super::*;

    /// STRIAMARKERPICKNAME M3: `marker-pick:Scene A` is the face's `marker-pick Scene A`; `marker-pick:Scene:A` joins its
    /// parts with a space; driven, the playhead lands on the named marker and the message row is the marker-info note.
    #[test]
    fn striamarkerpickname_token_lands() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face, "marker-pick:Scene A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-pick Scene A"));
        assert!(matches!(token(&face, "marker-pick:Scene:A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-pick Scene A"));
        face.state.timeline = face.state.timeline.mark(12, "Scene A").unwrap().mark(20, "M2").unwrap();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "marker-pick:Scene A");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 12);
        assert_eq!(face.message_text().as_deref(), Some("marker-info: Scene A at 00:00:00:12, 1 of 2"));
        assert_eq!(face.state.undo_depth(), depth);
        println!("striamarkerpickname witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIAMARKERFIND (LEDGER SR9557): the Find Marker button and the `marker-find:<text>` token (named tail block) ----

#[cfg(test)]
mod striamarkerfind_tests {
    use super::*;

    /// STRIAMARKERFIND M3: the row carries id `marker-find` labelled `Find Marker`, sending `marker-find M`, before the help
    /// button; `marker-find:Scene:A` is the face's `marker-find Scene A`; driven, the message row is the find note and
    /// nothing moves or is committed.
    #[test]
    fn striamarkerfind_button_and_token() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let (find, help) = (pos("marker-find M").expect("a marker-find button"), pos("help").expect("a help button"));
        assert!(find < help);
        assert!(matches!(&row[find], TetraNode::Button { id, label, .. } if id == "marker-find" && label == "Find Marker"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face, "marker-find:Scene:A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find Scene A"));
        assert!(matches!(token(&face, "marker-find").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find"));
        face.state.timeline = face.state.timeline.mark(12, "Scene A").unwrap().mark(20, "M2").unwrap();
        let (depth, ph) = (face.state.undo_depth(), face.state.playhead);
        let errors = drive(&mut face, "marker-find:scene");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.message_text().as_deref(), Some("marker-find scene: 1 marker: Scene A at 00:00:00:12"));
        assert_eq!((face.state.undo_depth(), face.state.playhead), (depth, ph));
        println!("striamarkerfind witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIAMARKERFINDNEXT (LEDGER SR9573): the Find Prev / Find Next Marker buttons and their tokens (named tail block) ----

#[cfg(test)]
mod striamarkerfindnext_tests {
    use super::*;

    /// STRIAMARKERFINDNEXT M3: the row carries `marker-find-prev` (Find Prev Marker) and `marker-find-next` (Find Next
    /// Marker) before the help button; `marker-find-next:Scene:A` is the face's `marker-find-next Scene A`; driven, the
    /// playhead lands on the match and the message row is the marker-info note, nothing committed.
    #[test]
    fn striamarkerfindnext_buttons_and_tokens() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let help = pos("help").expect("a help button");
        let prev = pos("marker-find-prev M").expect("a marker-find-prev button");
        let next = pos("marker-find-next M").expect("a marker-find-next button");
        assert!(prev < help && next < help);
        assert!(matches!(&row[prev], TetraNode::Button { id, label, .. } if id == "marker-find-prev" && label == "Find Prev Marker"));
        assert!(matches!(&row[next], TetraNode::Button { id, label, .. } if id == "marker-find-next" && label == "Find Next Marker"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face, "marker-find-next:Scene:A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-next Scene A"));
        assert!(matches!(token(&face, "marker-find-prev:x").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-prev x"));
        assert!(matches!(token(&face, "marker-find-next").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-next"));
        face.state.timeline = face.state.timeline.mark(12, "Scene A").unwrap().mark(20, "M2").unwrap();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "marker-find-next:scene");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 12);
        assert_eq!(face.message_text().as_deref(), Some("marker-info: Scene A at 00:00:00:12, 1 of 2, 1 of 1 holding 'scene'"));
        assert_eq!(face.state.undo_depth(), depth);
        println!("striamarkerfindnext witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIAMARKERFINDENDS (LEDGER SR9606): the Find First / Find Last Marker buttons and their tokens (named tail block) ----

#[cfg(test)]
mod striamarkerfindends_tests {
    use super::*;

    /// STRIAMARKERFINDENDS M3: the row carries `marker-find-first` (Find First Marker) and `marker-find-last` (Find Last
    /// Marker) before the help button; `marker-find-first:Scene:A` is the face's `marker-find-first Scene A`; driven, the
    /// playhead lands on the last match and the message row is the marker-info note, nothing committed.
    #[test]
    fn striamarkerfindends_buttons_and_tokens() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let help = pos("help").expect("a help button");
        let first = pos("marker-find-first M").expect("a marker-find-first button");
        let last = pos("marker-find-last M").expect("a marker-find-last button");
        assert!(first < help && last < help);
        assert!(matches!(&row[first], TetraNode::Button { id, label, .. } if id == "marker-find-first" && label == "Find First Marker"));
        assert!(matches!(&row[last], TetraNode::Button { id, label, .. } if id == "marker-find-last" && label == "Find Last Marker"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face, "marker-find-first:Scene:A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-first Scene A"));
        assert!(matches!(token(&face, "marker-find-last:x").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-last x"));
        face.state.timeline = face.state.timeline.mark(5, "Scene A").unwrap().mark(12, "M2").unwrap().mark(20, "scene B").unwrap();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "marker-find-last:scene");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 20);
        assert_eq!(face.message_text().as_deref(), Some("marker-info: scene B at 00:00:00:20, 3 of 3, 2 of 2 holding 'scene'"));
        assert_eq!(face.state.undo_depth(), depth);
        println!("striamarkerfindends witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIAMARKERFINDNTH (LEDGER SR9633): the Find Nth Marker button and its token (named tail block) ----

#[cfg(test)]
mod striamarkerfindnth_tests {
    use super::*;

    /// STRIAMARKERFINDNTH M3: the row carries `marker-find-nth` (Find Nth Marker) before the help button;
    /// `marker-find-nth:2:Scene:A` is the face's `marker-find-nth 2 Scene A`; driven, the playhead lands on the k-th match
    /// and the message row is the marker-info note with its count, nothing committed.
    #[test]
    fn striamarkerfindnth_button_and_token() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let help = pos("help").expect("a help button");
        let nth = pos("marker-find-nth 1 M").expect("a marker-find-nth button");
        assert!(nth < help);
        assert!(matches!(&row[nth], TetraNode::Button { id, label, .. } if id == "marker-find-nth" && label == "Find Nth Marker"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face, "marker-find-nth:2:Scene:A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-nth 2 Scene A"));
        assert!(matches!(token(&face, "marker-find-nth").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-nth"));
        face.state.timeline = face.state.timeline.mark(5, "Scene A").unwrap().mark(12, "Other").unwrap().mark(20, "scene B").unwrap();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "marker-find-nth:2:scene");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 20);
        assert_eq!(face.message_text().as_deref(), Some("marker-info: scene B at 00:00:00:20, 3 of 3, 2 of 2 holding 'scene'"));
        assert_eq!(face.state.undo_depth(), depth);
        println!("striamarkerfindnth witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIAMARKERFINDNTHLAST (LEDGER SR9652): the signed marker-find-nth token rides the parent's arm (named tail block) ----

#[cfg(test)]
mod striamarkerfindnthlast_tests {
    use super::*;

    /// STRIAMARKERFINDNTHLAST M3: `marker-find-nth:-1:scene` is the face's `marker-find-nth -1 scene` (the parent's find
    /// arm, nothing added); driven, the playhead lands on the last match, nothing committed.
    #[test]
    fn striamarkerfindnthlast_token_rides() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face, "marker-find-nth:-1:scene").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-nth -1 scene"));
        face.state.timeline = face.state.timeline.mark(5, "Scene A").unwrap().mark(12, "Other").unwrap().mark(20, "scene B").unwrap();
        let depth = face.state.undo_depth();
        let errors = drive(&mut face, "marker-find-nth:-1:scene");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.playhead, 20);
        assert_eq!(face.message_text().as_deref(), Some("marker-info: scene B at 00:00:00:20, 3 of 3, 2 of 2 holding 'scene'"));
        assert_eq!(face.state.undo_depth(), depth);
        println!("striamarkerfindnthlast witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIAMARKERFINDMARKS (LEDGER SR9662): the Find Marks button and the `marker-find-marks:<text>` token (named tail block) ----

#[cfg(test)]
mod striamarkerfindmarks_tests {
    use super::*;

    /// STRIAMARKERFINDMARKS M3: the row carries `marker-find-marks` (Find Marks) before the help button;
    /// `marker-find-marks:Scene:A` is the face's `marker-find-marks Scene A`; driven, the marks span the first to the last
    /// match in one undo step, the playhead kept, and the message row is the span note.
    #[test]
    fn striamarkerfindmarks_button_and_token() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let help = pos("help").expect("a help button");
        let fm = pos("marker-find-marks M").expect("a marker-find-marks button");
        assert!(fm < help);
        assert!(matches!(&row[fm], TetraNode::Button { id, label, .. } if id == "marker-find-marks" && label == "Find Marks"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face, "marker-find-marks:Scene:A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-marks Scene A"));
        assert!(matches!(token(&face, "marker-find-marks").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-marks"));
        face.state.timeline = face.state.timeline.mark(5, "Scene A").unwrap().mark(12, "Other").unwrap().mark(20, "scene B").unwrap();
        let (depth, ph) = (face.state.undo_depth(), face.state.playhead);
        let errors = drive(&mut face, "marker-find-marks:scene");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.marks(), (Some(5), Some(20)));
        assert_eq!(face.state.playhead, ph);
        assert_eq!(face.message_text().as_deref(), Some("marker-find-marks scene: Scene A .. scene B, marks 00:00:00:05 .. 00:00:00:20, 2 markers"));
        assert_eq!(face.state.undo_depth(), depth + 1);
        println!("striamarkerfindmarks witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIAMARKERFINDCOLOUR (LEDGER SR9683): the Find Colour button and the `marker-find-colour:<colour>:<text>` token (named tail block) ----

#[cfg(test)]
mod striamarkerfindcolour_tests {
    use super::*;

    /// STRIAMARKERFINDCOLOUR M3: the row carries `marker-find-colour` (Find Colour) before the help button;
    /// `marker-find-colour:red:Scene:A` is the face's `marker-find-colour red Scene A`; driven, every match turns red in
    /// one undo step, the playhead kept, and the message row is the count note.
    #[test]
    fn striamarkerfindcolour_button_and_token() {
        let TetraNode::VStack(top) = editor_tree() else { panic!("not a VStack") };
        let TetraNode::HStack(row) = &top[1] else { panic!("no transport row") };
        let pos = |want: &str| row.iter().position(|b| matches!(b, TetraNode::Button { action: SMessage::Input { text, .. }, .. } if text == want));
        let help = pos("help").expect("a help button");
        let fc = pos("marker-find-colour red M").expect("a marker-find-colour button");
        assert!(fc < help);
        assert!(matches!(&row[fc], TetraNode::Button { id, label, .. } if id == "marker-find-colour" && label == "Find Colour"));
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face, "marker-find-colour:red:Scene:A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-colour red Scene A"));
        assert!(matches!(token(&face, "marker-find-colour").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-colour"));
        face.state.timeline = face.state.timeline.mark(5, "Scene A").unwrap().mark(12, "Other").unwrap().mark(20, "scene B").unwrap();
        let (depth, ph) = (face.state.undo_depth(), face.state.playhead);
        let errors = drive(&mut face, "marker-find-colour:red:scene");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.markers.iter().map(|m| m.colour).collect::<Vec<_>>(), vec![1, 0, 1]);
        assert_eq!(face.state.playhead, ph);
        assert_eq!(face.message_text().as_deref(), Some("marker-find-colour red scene: 2 markers to colour red"));
        assert_eq!(face.state.undo_depth(), depth + 1);
        println!("striamarkerfindcolour witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIAMARKERFINDCYCLE (LEDGER SR9699): `marker-find-colour:next:<text>` rides the find token arm (named tail block) ----

#[cfg(test)]
mod striamarkerfindcycle_tests {
    use super::*;

    /// STRIAMARKERFINDCYCLE M3: `marker-find-colour:next:Scene:A` is the face's `marker-find-colour next Scene A` (THE
    /// find token arm, no new line); driven, every match steps to its next colour in one undo step, the playhead kept,
    /// and the message row is the count note.
    #[test]
    fn striamarkerfindcycle_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face, "marker-find-colour:next:Scene:A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-colour next Scene A"));
        face.state.timeline = face.state.timeline.mark(5, "Scene A").unwrap().mark(12, "Other").unwrap().mark(20, "scene B").unwrap();
        face.state.timeline = face.state.timeline.colour_marker(20, 7).unwrap();
        let (depth, ph) = (face.state.undo_depth(), face.state.playhead);
        let errors = drive(&mut face, "marker-find-colour:next:scene");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.markers.iter().map(|m| m.colour).collect::<Vec<_>>(), vec![1, 0, 0]);
        assert_eq!(face.state.playhead, ph);
        assert_eq!(face.message_text().as_deref(), Some("marker-find-colour next scene: 2 markers to the next colour"));
        assert_eq!(face.state.undo_depth(), depth + 1);
        println!("striamarkerfindcycle witness: {}", face.message_text().unwrap_or_default());
    }
}

// ---- STRIAMARKERFINDCOLOURPREV (LEDGER SR9711): `marker-find-colour:prev:<text>` rides the find token arm (named tail block) ----

#[cfg(test)]
mod striamarkerfindcolourprev_tests {
    use super::*;

    /// STRIAMARKERFINDCOLOURPREV M3: `marker-find-colour:prev:Scene:A` is the face's `marker-find-colour prev Scene A`
    /// (THE find token arm, no new line); driven, every match steps to the colour before its own in one undo step
    /// (orange 0 wraps to pink 7, pink 7 to purple 6), the playhead kept, and the message row is the count note.
    #[test]
    fn striamarkerfindcolourprev_token() {
        let (tl, src) = nle_face::synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(matches!(token(&face, "marker-find-colour:prev:Scene:A").as_deref(), Some([SMessage::Input { text, .. }]) if text == "marker-find-colour prev Scene A"));
        face.state.timeline = face.state.timeline.mark(5, "Scene A").unwrap().mark(12, "Other").unwrap().mark(20, "scene B").unwrap();
        face.state.timeline = face.state.timeline.colour_marker(20, 7).unwrap();
        let (depth, ph) = (face.state.undo_depth(), face.state.playhead);
        let errors = drive(&mut face, "marker-find-colour:prev:scene");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(face.state.timeline.markers.iter().map(|m| m.colour).collect::<Vec<_>>(), vec![7, 0, 6]);
        assert_eq!(face.state.timeline.markers.iter().map(|m| timeline_core::MARKER_COLOURS[usize::from(m.colour)]).collect::<Vec<_>>(), vec!["pink", "orange", "purple"]);
        assert_eq!(face.state.playhead, ph);
        assert_eq!(face.message_text().as_deref(), Some("marker-find-colour prev scene: 2 markers to the previous colour"));
        assert_eq!(face.state.undo_depth(), depth + 1);
        println!("striamarkerfindcolourprev witness: {}", face.message_text().unwrap_or_default());
    }
}
