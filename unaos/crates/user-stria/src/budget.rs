// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAHOME C3 (LEDGER SR10270; DESIGN-CUT0-CUT1.md R2.5, R3.5, R4.2, R5.1, R5.2): THE one budget rule both opens use —
// a film (`Session::open`) and an edit (`edl::Player::open`). An open names its parts; each single allocation costs its
// heap class (`class`, vein_ring3 heap.rs `class_upto`), estimates are counted raw; the sum is refused BY NAME (`over-room`, or the
// film's `frame-over-heap`) when it is over `room()`, before any decoder exists.
//
// ROOM = what the heap holds and has not handed out (`HEAP.spare()`) plus what the kernel says SYS_SBRK may still take
// (`SYS_MEM_ROOM(MEM_ROOM_HEAP)`, MEMROOM SR10268: the lesser of the window's rest and what all programs together may
// take, on both arches). STRIACUT: that answer replaces the x86 window arithmetic (an upper bound the kernel's own
// ceiling undercut) and aarch64's 16 MiB interim cap. An infallible allocation the heap cannot serve ends the program with
// EXIT_OOM, named by the panic handler (`:: STRIA: oom used= what= ::`).

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use budget_core::{Account, Budget, Held, Live};

/// STRIAHOME R5.1(d): the side allowance every admission adds, an ESTIMATE (not measured until the self-test's
/// `live_kib=` / `edl_heap_peak_kib=` print it): the audio decoder's state (Vorbis setup and codebooks; at most two audio runs open) and the sinc's tables, the
/// `run_pcm` / `sound` chunk buffers and the live leg's sound ring. An under-estimate ends in the named oom.
/// The heap keeps it as its reserve.
pub const SIDE: usize = 1 << 20;

/// STRIAHOME (DEMUX-READ-SPANS SR1425): one cursor over a file read at an offset: demux_core's read-ahead, one window
/// (`at::READ_AHEAD`) for each of a film's two tracks. The file itself is not held, so it is no part of an admission.
pub const CURSOR: usize = 2 * demux_core::at::READ_AHEAD;

/// STRIACUT (SR10301): the editor's share of an edit's admission: the face's font (DejaVu Sans, a 1 MiB class) and its glyph
/// cache, the tracks' canvas and the copies its painters pass on (2 MiB), the clips' first pictures and the waveforms
/// (face/scan.rs `THUMB_BYTES`, `PEAK_BYTES`). An ESTIMATE, as SIDE is.
pub const FACE: usize = 5 << 20;

static BRK0: AtomicUsize = AtomicUsize::new(0);

/// The break before any allocation, and the heap's reserve (SIDE): `_start`'s FIRST statement.
pub fn init() {
    BRK0.store(crate::sys::sys(una_abi::SYS_SBRK, 0, 0, 0, 0).max(0) as usize, Ordering::Relaxed);
    crate::HEAP.reserve(SIDE);
}

pub fn brk0() -> usize {
    BRK0.load(Ordering::Relaxed)
}

/// The heap's class rounding (vein_ring3 heap.rs `class_upto`): a single allocation of `n` bytes costs this.
/// Saturates at `usize::MAX` (review B1: an admission sum never wraps; a saturated figure is over any room).
pub fn class(n: usize) -> usize {
    n.max(16).checked_next_power_of_two().unwrap_or(usize::MAX)
}

/// Admission arithmetic that never wraps: `None` on overflow (the caller refuses by name).
pub fn mul(a: usize, b: usize) -> Option<usize> {
    a.checked_mul(b)
}
pub fn add(a: usize, b: usize) -> Option<usize> {
    a.checked_add(b)
}
/// `class` as an admission figure: `None` when the class itself overflows.
pub fn class_checked(n: usize) -> Option<usize> {
    n.max(16).checked_next_power_of_two()
}

/// What a new open may still take: the heap's own spare, its reserve and the kernel's answer. A kernel without SYS_MEM_ROOM
/// answers a negative errno: only the heap's own is counted then.
pub fn room() -> usize {
    let kernel = crate::sys::sys(una_abi::SYS_MEM_ROOM, una_abi::MEM_ROOM_HEAP, 0, 0, 0).max(0) as usize;
    crate::HEAP.spare().saturating_add(crate::HEAP.reserved()).saturating_add(kernel)
}

/// CODECSIZE (SR10636): the one account every picture decoder, and every picture kept from one, draws the bytes it holds from
/// and gives them back to. The admission goes by the size the CONTAINER states; this holds the stream's own. Filled at each
/// decoder's open with the room of that moment, less SIDE.
pub static ROOM: Account = Account::new();

/// The second check, asked at each allocation: the largest single one the heap may serve now, by heap class. SIDE is not in
/// it: that is the heap's reserve ([`init`]), which only small blocks are served from, so what the decoders take never ends
/// the program at its next small allocation.
fn free() -> usize {
    let n = room().saturating_sub(SIDE);
    if n == 0 { 0 } else { 1 << n.ilog2() }
}

/// Nobody waits any more for the packet the worker decodes: a seek, a clip left ([`cancel`]), or the film's or the edit's end
/// ([`leave`]).
static CANCEL: AtomicBool = AtomicBool::new(false);
static LEAVE: AtomicBool = AtomicBool::new(false);

pub fn cancel(on: bool) {
    CANCEL.store(on, Ordering::Release);
}
/// Apart from `cancel`: the worker clears that one when it takes the seek up.
pub fn leave(on: bool) {
    LEAVE.store(on, Ordering::Release);
}

/// Every decoder's meter asks this. The window's thread decodes only what the program itself brought (the self-test's reel) and
/// a poster, where no window waits.
fn stop() -> bool {
    crate::sys::on_worker() && (CANCEL.load(Ordering::Acquire) || LEAVE.load(Ordering::Acquire) || crate::sys::ended())
}

/// What a picture decoder opened now may make and hold. Its work is set for each packet (media.rs `VDec`).
pub fn decoder() -> Budget {
    ROOM.refill(room().saturating_sub(SIDE) as u64);
    let live = Live { free, keep: 0, account: Some(&ROOM) };
    Budget::new(1 << 26, una_abi::USER_WINDOW_BYTES as u64, 0).with_live(live).with_stop(stop)
}

/// `n` bytes of a picture kept, drawn on [`ROOM`] while the answer lives. `None`: the account or the heap has not the room.
pub fn held(n: usize) -> Option<Held> {
    if free() >= n { ROOM.hold(n as u64) } else { None }
}

/// `n` times `v`, or `None` where the heap has not the room.
pub fn filled<T: Clone>(n: usize, v: T) -> Option<Vec<T>> {
    let mut o = Vec::new();
    o.try_reserve_exact(n).ok()?;
    o.resize(n, v);
    Some(o)
}

/// CODECSIZE (SR10636, SR10637, SR10641): what a person is told when a film, a sound or an edit is not opened or not shown whole:
/// every such sentence is here, and each is true in every case that shows it. The wire has the sizes, codes and codecs.
pub mod words {
    use alloc::{format, string::String};
    use timeline_core::edl::EdlError;

    /// A film, while it lasts: a packet over its share of work was left out, and the last picture stood. Cleared at the next
    /// keyframe that decodes; a film with one keyframe keeps it.
    pub const FILM_WORK: &str = "Some pictures of this film are too heavy for Stria and are skipped. The picture may look wrong for a while.";
    /// A film, while the bars stand: the decoder found no room for its pictures.
    pub const FILM_ROOM: &str = "This film needs more memory than Stria has. Colour bars are shown instead.";
    /// A film, while the bars stand: a picture of more than 64 Mpx.
    pub const FILM_LARGE: &str = "The pictures of this film are too large for Stria. Colour bars are shown instead.";
    /// A film, while the bars stand: its pictures are, or became, of a kind no decoder here has.
    pub const FILM_KIND: &str = "Stria cannot show part of this film. Colour bars are shown instead.";
    /// A film from its open to its end: no decoder took its video track.
    pub const FILM_NONE: &str = "Stria cannot show the picture of this film. Colour bars are shown instead.";
    /// A film from its open to its end: nothing here plays its sound track. It stands beside FILM_NONE when both are so.
    pub const FILM_MUTE: &str = "Stria cannot play the sound of this film.";
    /// A film not opened: the kernel gave no thread to decode on, or the heap no stack for it (which, nobody can tell here).
    pub const FILM_THREAD: &str = "This film cannot be played now. Close another program, then open the film again.";
    /// The same of an edit.
    pub const EDIT_THREAD: &str = "This edit cannot be played now. Close another program, then open the edit again.";

    /// A file not opened: what it needs before a picture or a sound, or one of its tables, is more than the program may have.
    pub const OPEN_ROOM: &str = "This file needs more memory than Stria has.";
    /// A film not opened, or a clip's: a side its container states is over the limit.
    pub const OPEN_LARGE: &str = "The pictures of this film are too large for Stria.";
    /// A file not opened: it has to be held whole, and is over the cap.
    pub const OPEN_LONG: &str = "This file is too large for Stria.";
    pub const OPEN_EMPTY: &str = "This file is empty.";
    /// The disk refused it, or gave less than it had, or the file was changed meanwhile: asked first, whatever else is wrong.
    pub const OPEN_READ: &str = "This file could not be read.";
    /// Neither a container nor a sound Stria knows, or one it knows whose tables do not hold together.
    pub const OPEN_KIND: &str = "This file is damaged, or of a kind Stria cannot play.";
    /// A container with no picture, and no sound that plays.
    pub const OPEN_NOTHING: &str = "Stria found nothing in this file that it can play.";

    /// An edit not opened, as OPEN_ROOM.
    pub const EDIT_ROOM: &str = "This edit needs more memory than Stria has.";
    /// An edit not opened: a clip in it states a size over the limit.
    pub const EDIT_SIZE: &str = "The pictures of a clip in this edit are too large for Stria.";
    /// An edit not opened, or stopped: a clip has no picture or no sound where the edit wants one, states no size, or its
    /// decoder did not open.
    pub const EDIT_CLIP: &str = "A clip in this edit cannot be played.";
    /// The disk refused a file of the edit while it played.
    pub const EDIT_FILE: &str = "A file this edit uses could not be read.";
    pub const EDIT_SHORT: &str = "A clip runs past the end of its file.";
    /// The scheduler or the renderer does not take what the edit asks for; the wire says what.
    pub const EDIT_WAY: &str = "This edit uses clips in a way that Stria cannot play.";
    /// While it plays: the clock stood for its pictures (edl/pace.rs), twice or for long.
    pub const EDIT_SLOW: &str = "This computer is too slow to play this edit at full speed. Picture and sound wait for each other.";
    pub const EDIT_TEXT: &str = "This file is not an edit: it is not plain text.";
    /// At the end of an edit: since it was last started or moved, packets of its clips would not decode, and all of those were
    /// damaged. The editor's small pictures are not counted.
    pub const EDIT_DAMAGED: &str = "Some parts of this edit are damaged and were not shown or heard.";
    /// The same when each of them was refused the memory or the work.
    pub const EDIT_LARGE: &str = "Some pictures of this edit are too large or too heavy for Stria and were not shown.";
    /// The same when they were of a kind no decoder here has, or were left out for more than one reason.
    pub const EDIT_MIXED: &str = "Stria could not show or play some parts of this edit.";

    /// An edit's file with a line Stria does not take.
    pub fn edl(e: &EdlError) -> String {
        match e {
            EdlError::Timecode { line } | EdlError::DropFrame { line } => format!("Line {line} of this edit has a time that Stria cannot read."),
            EdlError::Fcm { line } | EdlError::Transition { line } | EdlError::Channel { line } => format!("Line {line} of this edit asks for something Stria does not know."),
            EdlError::Duration { line } => format!("On line {line} of this edit the two lengths do not match."),
            EdlError::Syntax { line } => format!("Stria does not understand line {line} of this edit."),
            EdlError::Fps => String::from("Stria cannot read the frame rate of this edit."),
            EdlError::Reel => String::from("Stria cannot read the name of a reel in this edit."),
            EdlError::Edit(_) => String::from(EDIT_WAY),
        }
    }

    /// An edit not saved: it holds what the file's form has no place for (a tenth track, a reel's long name).
    pub const EDL_WRITE: &str = "Not saved: this edit has something in it that an EDL file cannot hold.";

    /// An export not begun.
    pub const EXPORT_ROOM: &str = "There is not enough memory to export this edit.";
    pub const EXPORT_NONE: &str = "There is nothing to export.";
    pub const EXPORT_FOLDER: &str = "This kind of export makes more than one file. Give it the name of a folder.";
    /// An export that ended early.
    pub const EXPORT_STOPPED: &str = "The export was stopped.";
    /// A write was refused; the disk full and a place one may not write to are said as they are ([`EXPORT_FULL`], [`EXPORT_MAY`]).
    pub const EXPORT_WRITE: &str = "The export could not be saved.";
    pub const EXPORT_FULL: &str = "The export could not be saved: the disk is full.";
    pub const EXPORT_MAY: &str = "The export could not be saved: you may not write there.";
    /// An encoder or the movie's writer refused.
    pub const EXPORT_MADE: &str = "The export could not be made.";
    /// Beside one of those: what it had written is still there.
    pub const EXPORT_LEFT: &str = "Some files of the export could not be removed.";
    pub const EXPORT_PART: &str = "What was made so far was kept.";
}

/// THE rule: `cost` against `room` (the program's `room()`, or a caller's override). `Err((need, room))` refuses.
pub fn admit(cost: usize, room: usize) -> Result<(), (usize, usize)> {
    if cost > room { Err((cost, room)) } else { Ok(()) }
}
