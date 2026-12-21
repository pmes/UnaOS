// SPDX-License-Identifier: LGPL-3.0-or-later
//! DEMUX-READ-SPANS (LEDGER SR1427): the host's Sources read a reel through its open file (`Sources::add_file`,
//! `stria::file_at`), never into memory whole. A reel opened from its file renders the same frames and PCM as the same
//! reel handed over as bytes (progressive MP4, fragmented MP4 + mfra by the lazy index rule, WebM with Cues, WAV); a file
//! that shrinks or is rewritten under an open reel is a named refusal at the read, never a panic and never stale bytes
//! as a frame; a file replaced by a rename keeps reading the file that was opened. Every file lives in a directory this
//! test creates and removes (never a path it did not make).

use std::path::{Path, PathBuf};

use gneiss_pal::dsp::demux::build::{self, MkvOptions, Mp4Extras, Mp4Options};
use stria::nle::{RenderError, RenderSink, Sources, render, synth_source};
use timeline_core::{SourceId, Timeline};

#[derive(Default)]
struct Collect {
    frames: Vec<(i64, u32, u32, Vec<u8>)>,
    pcm: Vec<(i64, u32, u16, Vec<f32>)>,
}
impl RenderSink for Collect {
    fn frame(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        self.frames.push((out_t, w, h, rgba.to_vec()));
    }
    fn pcm(&mut self, out_t: i64, rate: u32, ch: u16, s: &[f32]) {
        self.pcm.push((out_t, rate, ch, s.to_vec()));
    }
}

/// A fresh directory of this test's own (under TMPDIR), removed by [`Dir`]'s drop.
struct Dir(PathBuf);
impl Dir {
    fn new(tag: &str) -> Dir {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let p = std::env::temp_dir().join(format!("spans-host-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir(&p).unwrap();
        Dir(p)
    }
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ticks(tl: &Timeline) -> i64 {
    tl.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.at + (c.src_out - c.src_in))).max().unwrap_or(0)
}

fn rendered(tl: &Timeline, src: &Sources) -> Result<Collect, RenderError> {
    let mut sink = Collect::default();
    render(tl, 0..ticks(tl), src, &mut sink)?;
    Ok(sink)
}

/// The reel's timeline and its bytes-in-hand Sources, and Sources opening the same reel from `path`.
fn both(bytes: &[u8], path: &Path) -> (Timeline, Sources, Sources) {
    let (tl, mem) = Sources::from_media("R", bytes, 25).unwrap().expect("media");
    let mut at = Sources::new(&tl);
    let n = at.add_file(SourceId(0), path).unwrap();
    assert_eq!(n, bytes.len() as u64, "add_file answers the length it opened");
    (tl, mem, at)
}

fn wav(frames: u32) -> Vec<u8> {
    let pcm: Vec<u8> = (0..frames).flat_map(|i| (((i * 97) % 60_000) as i16).to_le_bytes()).collect();
    let mut f = b"RIFF".to_vec();
    f.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    f.extend_from_slice(b"WAVEfmt ");
    f.extend_from_slice(&16u32.to_le_bytes());
    f.extend_from_slice(&[1, 0, 1, 0]);
    f.extend_from_slice(&48_000u32.to_le_bytes());
    f.extend_from_slice(&96_000u32.to_le_bytes());
    f.extend_from_slice(&[2, 0, 16, 0]);
    f.extend_from_slice(b"data");
    f.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    f.extend_from_slice(&pcm);
    f
}

fn reels() -> Vec<(&'static str, Vec<u8>)> {
    let prog = synth_source(13, 50, 25);
    let tracks = gneiss_pal::dsp::demux::build::remux_tracks(&gneiss_pal::dsp::demux::Demuxer::open(prog.clone()).unwrap()).unwrap();
    vec![
        ("prog.mp4", prog),
        ("frag.mp4", build::mp4_with(&tracks, &Mp4Options { fragment: 10, ..Default::default() }, &Mp4Extras { mfra: true, ..Default::default() })),
        ("cues.webm", build::mkv(&tracks, &MkvOptions { cues: true, cluster_blocks: 12, ..Default::default() })),
        ("pcm.wav", wav(96_000)),
    ]
}

#[test]
fn a_reel_opened_from_its_file_renders_as_the_reel_handed_over_as_bytes() {
    let dir = Dir::new("same");
    for (name, bytes) in reels() {
        let path = dir.file(name, &bytes);
        let (tl, mem, at) = both(&bytes, &path);
        assert!(ticks(&tl) > 10, "{name}: {} ticks", ticks(&tl));
        // the open's facts (`applied` is what `from_media` laid on its own Sources, not part of the open)
        let report = |s: &Sources| { let r = format!("{:?}", s.open_report(SourceId(0))); let a = r.find("applied: ").unwrap(); let e = a + r[a..].find(", ").unwrap(); format!("{}{}", &r[..a], &r[e + 2..]) };
        assert_eq!(report(&at), report(&mem), "{name}: the open report");
        assert_eq!(at.byte_len(SourceId(0)), mem.byte_len(SourceId(0)), "{name}: the length");
        let (want, got) = (rendered(&tl, &mem).unwrap(), rendered(&tl, &at).unwrap());
        assert!(!want.frames.is_empty() || !want.pcm.is_empty(), "{name}: nothing rendered");
        assert!(got.frames == want.frames, "{name}: frames differ ({} vs {})", got.frames.len(), want.frames.len());
        assert!(got.pcm == want.pcm, "{name}: PCM differs");
    }
}

#[test]
fn a_file_that_shrinks_or_is_rewritten_under_an_open_reel_is_refused_by_name() {
    let dir = Dir::new("changed");
    let bytes = synth_source(13, 50, 25);
    // shrunk: truncated after the open
    let path = dir.file("shrink.mp4", &bytes);
    let (tl, _, at) = both(&bytes, &path);
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(bytes.len() as u64 / 2).unwrap();
    match rendered(&tl, &at) {
        Err(RenderError::Demux(w)) => assert!(w.contains("the file changed since it was opened"), "{w}"),
        Err(e) => panic!("a shrunk file refused as {e}"),
        Ok(_) => panic!("a shrunk file rendered"),
    }
    // rewritten in place: the same length, other bytes, a new modification time
    let path = dir.file("rewrite.mp4", &bytes);
    let (tl, _, at) = both(&bytes, &path);
    let mut other = bytes.clone();
    let k = other.len() - 1;
    other[k] ^= 0xFF;
    std::fs::write(&path, &other).unwrap();
    let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    f.set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000)).unwrap();
    match rendered(&tl, &at) {
        Err(RenderError::Demux(w)) => assert!(w.contains("the file was rewritten since it was opened"), "{w}"),
        Err(e) => panic!("a rewritten file refused as {e}"),
        Ok(_) => panic!("a rewritten file rendered as if it were the one opened"),
    }
}

/// The seat's condition (c), PINNED for unix hosts (Linux, macOS): a file REPLACED by a rename (a new inode at the path)
/// while its reel is open keeps reading the OLD bytes — the open handle holds the old inode, whole, its length and
/// modification time unchanged, so nothing mixed is ever read; the face's watch then reopens the new file at the path.
/// (On Windows a rename over an open file is refused by the system, so the case cannot arise there.) No panic either way.
#[cfg(unix)]
#[test]
fn a_file_replaced_by_rename_keeps_reading_the_file_that_was_opened() {
    let dir = Dir::new("rename");
    let bytes = synth_source(13, 50, 25);
    let path = dir.file("rename.mp4", &bytes);
    let (tl, mem, at) = both(&bytes, &path);
    let new = dir.file("rename.new", &synth_source(500, 50, 25));
    std::fs::rename(&new, &path).unwrap();
    let (want, got) = (rendered(&tl, &mem).unwrap(), rendered(&tl, &at).unwrap());
    assert!(got.frames == want.frames && got.pcm == want.pcm, "a renamed-over file still reads the reel that was opened");
    let mut again = Sources::new(&tl);
    again.add_file(SourceId(0), &path).unwrap();
    let fresh = rendered(&tl, &again).unwrap();
    assert!(fresh.frames != want.frames, "a reopen at the path reads the new file");
}

/// The seat's condition (b): a reel whose file was rewritten to bytes that do not open refuses; the watch's reload
/// (`Sources::add_file` again) of that file is refused and changes nothing; once the file is rewritten with valid media
/// the next reload succeeds and the frames return — the reel recovers, nothing stuck.
#[test]
fn a_reel_recovers_once_its_file_is_rewritten_with_valid_media() {
    let dir = Dir::new("recover");
    let bytes = synth_source(13, 50, 25);
    let path = dir.file("reel.mp4", &bytes);
    let (tl, _, mut at) = both(&bytes, &path);
    std::fs::write(&path, b"not media").unwrap();
    assert!(matches!(rendered(&tl, &at), Err(RenderError::Demux(w)) if w.contains("the file changed since it was opened")));
    assert!(at.add_file(SourceId(0), &path).is_err(), "the reload of bytes that do not open is refused");
    assert!(rendered(&tl, &at).is_err(), "the refused reload kept the old (refusing) reel, nothing half-replaced");
    let valid = synth_source(13, 50, 25);
    std::fs::write(&path, &valid).unwrap();
    assert_eq!(at.add_file(SourceId(0), &path).unwrap(), valid.len() as u64, "the next reload succeeds");
    let (_, mem) = Sources::from_media("R", &valid, 25).unwrap().unwrap();
    let (want, got) = (rendered(&tl, &mem).unwrap(), rendered(&tl, &at).unwrap());
    assert!(!got.frames.is_empty() && got.frames == want.frames && got.pcm == want.pcm, "the frames return");
}

/// The seat's condition (d): a source rewritten IN PLACE mid-export stops the export by name through the ONE stop rule
/// (`Export::stop` by `Why::Failed`: the finished files kept whole, the movie with no moov removed), never writing a frame
/// from mixed bytes: the next read of the changed file is refused, so the render that would have used it fails first.
#[test]
fn a_source_rewritten_mid_export_stops_the_export_by_name() {
    use stria::nle_export::{AudioOut, ExportError, H264Encoder, export_as_with};
    let dir = Dir::new("export");
    let bytes = synth_source(13, 100, 25); // 4 s: its PCM alone is 96 KB a second, so reads go on after the rewrite
    let path = dir.file("reel.mp4", &bytes);
    let (tl, _, at) = both(&bytes, &path);
    let out = dir.0.join("out");
    std::fs::create_dir(&out).unwrap();
    let mut rewritten = false;
    let mut progress = |done: u64, _total: u64| -> Result<(), ExportError> {
        if done == 5 && !rewritten {
            let mut other = bytes.clone();
            let k = other.len() - 1;
            other[k] ^= 0xFF;
            std::fs::write(&path, &other).map_err(ExportError::Io)?;
            std::fs::OpenOptions::new().write(true).open(&path).and_then(|f| f.set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000))).map_err(ExportError::Io)?;
            rewritten = true;
        }
        Ok(())
    };
    let r = export_as_with(&tl, 0..ticks(&tl), &at, &out, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, build::Container::Mp4, &mut progress);
    assert!(rewritten, "the export ran past its fifth frame");
    match r {
        Err(ExportError::Render(RenderError::Demux(w))) => assert!(w.contains("the file was rewritten since it was opened"), "{w}"),
        Err(e) => panic!("the export stopped as {e:?}"),
        Ok(_) => panic!("the export finished over a source rewritten under it"),
    }
    assert!(!out.join("movie.mp4").exists(), "the one stop rule removed the movie that has no moov");
}

#[test]
fn the_host_readers_of_a_source_reel_use_the_fallible_forms() {
    // DEMUX-READ-SPANS (SR1427): a reel opened from its file answers `sample_data` / `bytes` / `first_sample` empty; no
    // stria reader of a Sources reel may call them without the memory branch (the seat's condition 6).
    let src = |f: &str| std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(f)).unwrap();
    let nle = ["nle/mod.rs", "nle/blocks.rs", "nle/engine.rs", "nle/road.rs"].map(src).concat(); // STRIA-FILE-CAP (SR1530): nle.rs as its module directory
    assert_eq!(nle.matches("cursor.next_packet()").count(), 0, "nle.rs: the render cursors read through try_next_packet");
    assert_eq!(nle.matches("demux.bytes()").count(), 0, "nle.rs: no reel's bytes");
    assert_eq!(nle.matches("first_sample(").count(), 0);
    let ds = src("decode_swap.rs");
    assert_eq!(ds.matches(".bytes()").count(), 0, "decode_swap.rs: the index stamp is source_key()");
    for l in ds.lines().filter(|l| l.contains("sample_data(")) {
        assert!(l.contains("in_memory()"), "decode_swap.rs: sample_data outside the memory branch: {l}");
    }
    let face: String = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/nle_face")).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect(); // STRIA-FACE-FILE-CAP (SR1549): the face is nle_face/ (mod.rs and its parts)
    assert_eq!(face.matches("sources.add(s.id, bytes)").count() + face.matches("sources.add(src, b)").count(), 0, "the face hands reels by path");
}
