// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (LEDGER SR10301): the export. The kernel's own exporter (video/export.rs) is gone: export_core (SR1365) is the one
// sink both faces link, and its header names this program. What is here is what a platform owes it: files written through
// vein_ring3::save, the room, and the keys while it runs.
//
// `stria export` ends with 0: all of the edit is in it; 1: it was not made; 2: it was made, and parts of the edit were left out,
// or are grey or silent (the wire says how many and why, and the window's line too), or a clip's reader went past damage in its
// file (C79; `left_out=` does not count it, `skipped=` says it).
//
// `export [<folder>] [<words>]` on the entry line, or `stria export <edl> [<folder> | <file>] [<words>]`: the words are export_core's
// one table; the folder is `<the edit's name>-export` beside the edit when none is given; both marks set, their range. A name
// that ends in .mp4 or .mkv is ONE file, the movie with its sound in it (the kernel's `nle export <edl> <out>`). The
// edit stands still while it runs, so the export has the memory its pictures had. Escape stops it.
//
// The volume's free space is not asked before it starts: no call answers it to a program (QUEUE STRIAEXPORTFREE). A volume
// that fills stops the export, and what it wrote is removed.
//
// Wire: `:: STRIA: export dir=<d> <words> ticks=<n> ::`, `:: STRIA: export done frames=<n> files=<n> bytes=<n> ms=<n> left_out=<n>
// why=<none|damaged|large|mixed> skipped=<0|1> silent=<n> ::`, `:: STRIA: export stopped why=<w> ::`.

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::ops::Range;

use export_core::words::{self, Road, TwoPass};
use export_core::{drive, h264_with, AudioOut, Discard, DriveFail, Export, Fail, Files, Options, Report};
use timeline_core::export_presets::PRESETS;
use timeline_core::face::notes;
use vein_ring3::save::Saving;

use crate::budget::words as said;
use crate::face::{name, stem, Edit};
use crate::sys::{now_ms, unlink};
use crate::{caption, Line, Play, Win};

/// The keys are read, and the count painted, this often (ms), between two pictures.
const LOOK_MS: u64 = 200;

/// A file of the export: its bytes at an offset (a gap past its end is zeros).
pub struct File(Rc<RefCell<Option<Saving>>>);

impl demux_core::build::Sink for File {
    type Error = i64;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), i64> {
        self.0.borrow_mut().as_mut().ok_or(una_abi::EIO)?.write_at(off, bytes)
    }
}

/// The export's folder; or, `one`, the movie file `dir` names itself. SAFESAVE: what an earlier export left there stands until the
/// new file is whole.
struct Folder {
    dir: String,
    one: bool,
    /// The files not kept yet, by name.
    open: Vec<(String, Rc<RefCell<Option<Saving>>>)>,
}

impl Folder {
    fn at(&self, name: &str) -> String {
        if self.one { self.dir.clone() } else { alloc::format!("{}/{}", self.dir, name) }
    }
    fn take(&mut self, name: &str) -> Option<Saving> {
        let i = self.open.iter().position(|o| o.0 == name)?;
        self.open.swap_remove(i).1.take()
    }
}

/// The container of a name that is one movie file.
fn movie(name: &str) -> Option<&'static str> {
    let ext = name.rsplit_once('.')?.1;
    ["mp4", "mkv"].into_iter().find(|e| ext.eq_ignore_ascii_case(e))
}

impl Files for Folder {
    type Error = i64;
    type File = File;
    fn create(&mut self, name: &str) -> Result<File, i64> {
        let f = Rc::new(RefCell::new(Some(Saving::begin(&self.at(name))?)));
        self.open.push((String::from(name), f.clone()));
        Ok(File(f))
    }
    fn keep(&mut self, name: &str) -> Result<(), i64> {
        match self.take(name).ok_or(una_abi::EIO)?.commit().code() {
            0 => Ok(()),
            e => Err(e),
        }
    }
    fn remove(&mut self, name: &str) -> Result<(), i64> {
        if self.take(name).is_some() {
            return Ok(()); // dropped: it never had the name
        }
        match unlink(self.at(name).as_bytes()) {
            n if n < 0 && n != una_abi::ENOENT => Err(n),
            _ => Ok(()),
        }
    }
    fn len(&mut self, name: &str) -> Option<u64> {
        match self.open.iter().find(|o| o.0 == name) {
            Some(o) => o.1.borrow().as_ref()?.len().ok(),
            None => crate::sys::stat_size(self.at(name).as_bytes()).ok(),
        }
    }
}

/// How an export ended.
pub struct End {
    pub ok: bool,
    /// All of the edit is in it: nothing was left out, grey or silent, and no file of it has damage that was passed over.
    pub whole: bool,
    /// The window's close was asked for.
    pub quit: bool,
    /// The events it met and did not answer, for the main loop: a resize, a button that came up.
    pub later: Vec<u64>,
}

/// The keys while it runs.
struct Watch {
    at: u64,
    quit: bool,
    later: Vec<u64>,
}

impl Watch {
    /// `false`: stop.
    fn go_on(&mut self, win: &mut Win, line: impl FnOnce() -> String) -> bool {
        let now = now_ms();
        if now.saturating_sub(self.at) < LOOK_MS && !crate::input::left() {
            return true;
        }
        self.at = now;
        loop {
            let ev = crate::input::next();
            if ev < 0 {
                break;
            }
            let (ev, p) = (ev as u64, una_abi::input_ev_payload(ev as u64));
            match una_abi::input_ev_type(ev) {
                una_abi::INPUT_EV_CLOSE_REQ => {
                    self.quit = true;
                    return false;
                }
                una_abi::INPUT_EV_KEY_DOWN if p as u8 == una_abi::KEY_ESC => return false,
                una_abi::INPUT_EV_WIN_RESIZE => self.later.push(ev),
                una_abi::INPUT_EV_BUTTON if p as u8 == 0 => self.later.push(ev),
                _ => {}
            }
        }
        caption(win, &alloc::format!("{}. Escape stops it.", line()));
        win.present_rows(0, win.pic_h());
        true
    }
}

/// Why an export did not come to its end: for the wire, and for the person.
struct Unmade {
    why: String,
    say: String,
}

impl Unmade {
    fn told(why: &str, say: &str) -> Unmade {
        Unmade { why: String::from(why), say: String::from(say) }
    }
}

/// What the person typed, as export_core refused it, or a sentence of budget.rs: one for both.
impl From<String> for Unmade {
    fn from(why: String) -> Unmade {
        Unmade { say: why.clone(), why }
    }
}

/// Run `line` (`export …`) on the edit; the band's line says how it ended.
pub fn run(e: &mut Edit, win: &mut Win, line: &str) -> End {
    let mut w = Watch { at: 0, quit: false, later: Vec::new() };
    let t = now_ms();
    e.p.set_playing(false);
    e.f.scan.drop_picture();
    let r = export(e, win, line, &mut w);
    e.p.lent_back();
    e.f.dirty = true;
    let ok = r.is_ok();
    let mut whole = false;
    match r {
        Ok((dir, rep, silent)) => {
            let left = e.p.reels.left();
            whole = silent == 0 && left.word() == "none";
            Line::new(b":: STRIA: export done frames=").dec(rep.frames as i64).put(b" files=").dec(rep.files as i64).put(b" bytes=").dec(rep.bytes as i64).put(b" ms=").dec(now_ms().saturating_sub(t) as i64).put(b" left_out=").dec(left.n as i64).put(b" why=").put(left.word().as_bytes()).put(b" skipped=").dec(left.skipped as i64).put(b" silent=").dec(silent as i64).put(b" ::").wire();
            let say = said::exported(rep.frames as u64, &dir, silent > 0, &left);
            if !whole {
                e.p.over = Some(say.clone());
            }
            e.f.notes.set(Some(say));
        }
        Err(Unmade { why, say }) => {
            Line::new(b":: STRIA: export stopped why=").put(why.as_bytes()).put(b" ::").wire();
            e.p.over = Some(say.clone());
            e.f.notes.error = Some(say);
        }
    }
    End { ok, whole, quit: w.quit, later: w.later }
}

/// The export itself: its folder, what it wrote, the reels that were silent.
fn export(e: &mut Edit, win: &mut Win, line: &str, w: &mut Watch) -> Result<(String, Report, u32), Unmade> {
    let mut typed: Vec<&str> = line.split_ascii_whitespace().skip(1).collect();
    if typed.first().is_some_and(|n| movie(n) == Some("mkv")) {
        typed.push("mkv"); // the name says the container, as the word would
    }
    let mut c = words::parse(&typed, &PRESETS, Road::Face, None).map_err(|r| match &r {
        words::Refusal::Unknown(x) => Unmade { why: alloc::format!("{}", r), say: alloc::format!("Stria does not know the word {}.", x) },
        words::Refusal::Said(s) => Unmade::from(s.clone()),
    })?;
    let one = c.dir.as_deref().is_some_and(|d| movie(d).is_some());
    if one {
        if c.video != "h264" {
            return Err(Unmade::told("not one file", said::EXPORT_FOLDER));
        }
        if c.audio == AudioOut::Wav {
            c.audio = AudioOut::Mp4; // the sound goes into the movie, as it was
        }
    }
    let tl = &e.p.st.timeline;
    let (tb, end) = (tl.tb, tl.end_playing());
    let marked = if c.all { None } else { tl.export_range() };
    tl.range_check(&marked).map_err(|why| Unmade { say: String::from(if tl.end_playing() == 0 { said::EXPORT_NONE } else { said::EXPORT_MARKS }), why })?;
    let range = match &c.range {
        Some(r) => {
            let (a, b) = words::range_ticks(r, tl.fps()).map_err(|why| Unmade { why, say: String::from(if tl.fps().is_some() { said::EXPORT_RANGE } else { said::EXPORT_FRAMES }) })?;
            a.max(0)..b.min(end)
        }
        None => marked.unwrap_or(0..end),
    };
    if range.is_empty() {
        return Err(Unmade::told("nothing to export", said::EXPORT_NONE));
    }
    let home = e.p.path.rfind('/').map_or("", |i| &e.p.path[..i]);
    let dir = match c.dir.as_deref() {
        Some(d) if d.starts_with('/') => String::from(d.trim_end_matches('/')),
        Some(d) => alloc::format!("{}/{}", home, d.trim_end_matches('/')),
        None => alloc::format!("{}/{}-export", home, stem(name(&e.p.path))),
    };
    let chapters = tl.chapter_starts(range.clone());
    let reels = tl.reels_colour(|id| e.p.reels.get(id)?.video.as_ref()?.track.colour);
    // the encoder's pictures: its input, what it rebuilds and refers to, and one more a held picture (an ESTIMATE)
    let px = |n: usize| 4 * (4 + n);
    e.p.lend(px(c.h264.bframes.unwrap_or(0) as usize))?;
    Line::new(b":: STRIA: export dir=").put(dir.as_bytes()).put(b" ").put(c.words().as_bytes()).put(b" ticks=").dec(range.end - range.start).put(b" ::").wire();
    let passes = if c.two_pass == TwoPass::InProcess { 2 } else { 1 };
    if passes == 2 {
        let enc = h264_with(tb, c.h264.clone());
        let stats = enc.stats();
        let o = Options { container: c.container, chapters: chapters.clone(), reels, ..Options::new(Box::new(enc), AudioOut::None) };
        pass(e, win, w, &range, Export::new(Discard, o, tb), (0, passes)).map_err(|f| f.0)?;
        c.h264.two_pass_stats = Some(stats.borrow().clone());
    }
    let files = Folder { dir: dir.clone(), one, open: Vec::new() };
    let o = Options { chapters, reels, ..c.options(tb) };
    match pass(e, win, w, &range, Export::new(files, o, tb), (passes - 1, passes)) {
        Ok((rep, silent)) => Ok((dir, rep, silent)),
        Err((mut u, Some((x, kind)))) => {
            let (why, say) = match x.stop(kind) {
                Ok(left) => (left.words(), (!left.kept.is_empty()).then(|| said::export_part(&dir))),
                Err(code) => (alloc::format!("its files could not be removed (code {})", code), Some(String::from(said::EXPORT_LEFT))),
            };
            u.why = alloc::format!("{}; {}", u.why, why);
            if let Some(w) = say {
                u.say = alloc::format!("{} {}", u.say, w);
            }
            Err(u)
        }
        Err((u, None)) => Err(u),
    }
}

/// One pass over `range` into `x`; `(k, n)`: pass `k` of `n`. What it leaves out is counted from its start. A failed one hands `x` back to be stopped.
#[allow(clippy::type_complexity)]
fn pass<F: Files>(e: &mut Edit, win: &mut Win, w: &mut Watch, range: &Range<i64>, mut x: Export<F>, (k, n): (u8, u8)) -> Result<(Report, u32), (Unmade, Option<(Export<F>, export_core::Why)>)>
where
    F::Error: Code,
{
    e.p.reels.anew();
    let mut r = match e.p.lent(range.clone()) {
        Ok(r) => r,
        Err(why) => return Err((why.into(), None)),
    };
    let run = drive(&mut r, &mut e.p.reels, &mut x, &mut |done, total| {
        w.go_on(win, || notes::export_line_passes(done + k as u64 * total, total * n as u64, n, None))
    });
    let silent = r.report().stand_in_audio;
    let fail = match run {
        Ok(()) => match x.finish() {
            Ok(rep) => return Ok((rep, silent as u32)),
            Err(f) => DriveFail::Export(f),
        },
        // the picture it waited for was left for Escape or the close, which stand in the events still
        Err(DriveFail::Render(_)) if crate::input::left() => {
            w.go_on(win, String::new);
            DriveFail::Stopped
        }
        Err(f) => f,
    };
    let kind = fail.why();
    let u = match fail {
        DriveFail::Stopped => Unmade::told("stopped", said::EXPORT_STOPPED),
        DriveFail::Render(r) => {
            let why = alloc::format!("{}", DriveFail::<&str>::Render(r.clone()));
            Unmade { why, say: alloc::format!("{} {}", said::EXPORT_FAULT, crate::edl::play::refusal(&e.p.reels, r).say) }
        }
        DriveFail::Export(Fail::Write(c)) => Unmade { why: alloc::format!("could not write ({})", c.code()), say: String::from(c.said()) },
        DriveFail::Export(Fail::Codec(c)) => {
            let say = if matches!(c, export_core::Codec::AacCap { .. }) { said::EXPORT_SOUND } else { said::EXPORT_MADE };
            Unmade { why: alloc::format!("{}", c), say: String::from(say) }
        }
        DriveFail::Export(Fail::Mux(s)) => Unmade { why: s, say: String::from(said::EXPORT_MADE) },
    };
    Err((u, Some((x, kind))))
}

/// A file error: its number, and its words.
trait Code {
    fn code(&self) -> i64;
    fn said(&self) -> &'static str;
}
impl Code for i64 {
    fn code(&self) -> i64 {
        *self
    }
    fn said(&self) -> &'static str {
        match *self {
            una_abi::ENOSPC => said::EXPORT_FULL,
            una_abi::EACCES | una_abi::EPERM => said::EXPORT_MAY,
            _ => said::EXPORT_WRITE,
        }
    }
}
impl Code for core::convert::Infallible {
    fn code(&self) -> i64 {
        match *self {}
    }
    fn said(&self) -> &'static str {
        match *self {}
    }
}
