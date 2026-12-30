// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (SR10636, SR10637, SR10641) and DEMUXSIZE (SR10603): what a person is told when a film, a sound or an edit is not opened or not shown whole:
//! every such sentence is here, and each is true in every case that shows it. The wire has the sizes, codes and codecs.
//!
//! No calls to the kernel here: handlers/stria/tests/stria_words.rs compiles this file.
//! docs/dev/evidence/readers/stria-sentences.md lists them, with when each shows.

use alloc::{format, string::String};
use timeline_core::edl::EdlError;

/// A film, while it lasts: a packet over its share of work was left out, and the last picture stood. Cleared at the next
/// keyframe that decodes; a film with one keyframe keeps it.
pub const FILM_WORK: &str = "Some pictures of this film take too much work for Stria and are skipped. The picture may look wrong for a while.";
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
/// The file's card: no decoder took its pictures (FILM_NONE speaks of bars, which a card has not).
pub const FILM_NONE_STILL: &str = "Stria cannot show the picture of this film.";

/// While it plays: damage was passed over; and when that is more than a tenth of the file.
pub const FILM_SKIPPED: &str = "Part of this file is damaged. That part is skipped.";
pub const FILM_SKIPPED_MUCH: &str = "Much of this file is damaged. Those parts are skipped.";

/// The film ended before its file did: another recording was put behind it, whose pictures or sound are made in another way.
pub const FILM_OTHER_KIND: &str = "The film ends here. The rest of this file is a recording of another kind.";

/// The pictures stopped before their end; the sound may go on. They stand until a seek plays on.
pub const PICTURES_READ: &str = "The pictures stopped: the file could not be read any further.";
pub const PICTURES_ROOM: &str = "The pictures stopped: there is not enough memory for the next one.";
pub const PICTURES_LARGE: &str = "The pictures stopped: what comes next is too large for Stria.";
pub const PICTURES_PARTS: &str = "The pictures stopped: what comes next has more parts than Stria can play.";
pub const PICTURES_DAMAGED: &str = "The pictures stopped: what comes next in the file is damaged.";

/// The sound of a film does not play from its start.
pub const SOUND_READ: &str = "The sound could not be read.";
pub const SOUND_ROOM: &str = "There is not enough memory to play the sound.";
pub const SOUND_LARGE: &str = "The sound is too large for Stria.";
pub const SOUND_PARTS: &str = "The sound has more parts than Stria can play.";
pub const SOUND_DAMAGED: &str = "The sound is damaged, so it cannot be played.";
/// A sound track is declared; where Stria looked there was nothing of it.
pub const SOUND_NOT_FOUND: &str = "Stria found no sound in this film.";

/// The sound stopped before its end.
pub const SOUND_STOP_READ: &str = "The sound stopped: the file could not be read any further.";
pub const SOUND_STOP_ROOM: &str = "The sound stopped: there is not enough memory to go on.";
pub const SOUND_STOP_LARGE: &str = "The sound stopped: what comes next is too large for Stria.";
pub const SOUND_STOP_PARTS: &str = "The sound stopped: what comes next has more parts than Stria can play.";
pub const SOUND_STOP_DAMAGED: &str = "The sound stopped: what comes next in the file is damaged.";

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
/// A file not opened, its container known: the bytes are damaged.
pub const OPEN_DAMAGED: &str = "This file is damaged, so it cannot be played.";
/// A file not opened: whole, and of a kind no code here reads.
pub const OPEN_OTHER: &str = "Stria cannot play this kind of file.";
/// A file not opened: more samples, tracks or Clusters than the limits take, however few its bytes.
pub const OPEN_PARTS: &str = "This file has more parts than Stria can open.";
/// Neither a container nor a sound Stria knows: which of the two, nobody can tell.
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
/// A file of the edit while it plays: the disk refused it, or its tables do not hold together. The error does not say which.
pub const EDIT_FILE: &str = "A file this edit uses is damaged or could not be read.";
pub const EDIT_SHORT: &str = "A clip runs past the end of its file.";
/// The same where the file goes on: another recording was put behind the film, whose pictures or sound are made in another way.
pub const EDIT_OTHER_KIND: &str = "A clip runs past the end of its film. The rest of its file is a recording of another kind.";
/// The scheduler or the renderer does not take what the edit asks for; the wire says what.
pub const EDIT_WAY: &str = "This edit uses clips in a way that Stria cannot play.";
/// While it plays, once an edit: in the middle of play the clock stood for its pictures again within 10 s, or for 2 s
/// (edl/pace.rs `slow`). The wait for the first picture after a start or a move does not count.
pub const EDIT_SLOW: &str = "This edit had to pause, because its pictures were not ready in time. It may pause again.";
/// While it plays, once an edit: the pictures made ahead are kept at a half or a quarter of their sides, for there is no
/// memory for them whole.
pub const EDIT_SOFT: &str = "Some pictures of this edit are shown less sharp, because there is not enough memory to prepare them at full size.";
/// It stood again within 10 s, and there is no memory to make a second of its pictures first, even at a quarter of their
/// sides: it is paused on the picture that was due.
pub const EDIT_STILL: &str = "This edit is paused, because there is not enough memory to prepare its pictures in time. Close another program, then open the edit again.";
pub const EDIT_TEXT: &str = "This file is not an edit: it is not plain text.";
/// At the end of an edit: since it was last started or moved, packets of its clips would not decode, and all of those were
/// damaged. The editor's small pictures are not counted.
pub const EDIT_DAMAGED: &str = "Some parts of this edit are damaged and were not shown or heard.";
/// The same when every packet decoded, and the way of a clip through its file, from the keyframe before it, went past damage that was
/// passed over: how much of the clip that was, if any, is not known.
pub const EDIT_SKIPPED: &str = "A file this edit uses is damaged in places. Parts of this edit may be missing.";
/// The same when each of them was refused the memory or the work.
pub const EDIT_LARGE: &str = "Some pictures of this edit are too large, or take too much work, for Stria and were not shown.";
/// The same when they were of a kind no decoder here has, or were left out for more than one reason.
pub const EDIT_MIXED: &str = "Stria could not show or play some parts of this edit.";

/// An edit's file with a line Stria does not take.
pub fn edl(e: &EdlError) -> String {
    match e {
        EdlError::Timecode { line } | EdlError::DropFrame { line } => format!("Line {line} of this edit has a time that Stria cannot read."),
        EdlError::Fcm { line } | EdlError::Transition { line } | EdlError::Channel { line } => format!("Line {line} of this edit asks for something Stria does not know."),
        EdlError::Duration { line } => format!("On line {line}, the length of the clip and the length of its place in the edit are not the same."),
        EdlError::Syntax { line } => format!("Stria does not understand line {line} of this edit."),
        EdlError::Fps => String::from("Stria cannot read the frame rate of this edit."),
        EdlError::Reel => String::from("Stria cannot read the name of a reel in this edit."),
        EdlError::Edit(_) => String::from(EDIT_WAY),
    }
}

/// An edit not saved: it holds what the file's form has no place for.
pub fn unwritten(e: &EdlError) -> &'static str {
    match e {
        EdlError::Channel { .. } => "Not saved: an EDL file holds nine tracks of a kind at most.",
        EdlError::Reel => "Not saved: a reel's name must be 1 to 8 letters or digits without spaces, and not BL.",
        EdlError::Transition { .. } => "Not saved: a transition is longer than 999 frames.",
        _ => "Not saved: this edit has something in it that an EDL file cannot hold.",
    }
}

/// An export not begun.
pub const EXPORT_ROOM: &str = "There is not enough memory to export this edit.";
pub const EXPORT_NONE: &str = "There is nothing to export.";
pub const EXPORT_FOLDER: &str = "This kind of export makes more than one file. Give it the name of a folder.";
/// The marks stand past the last clip.
pub const EXPORT_MARKS: &str = "The marks are past the end of this edit.";
/// The range typed after `export` is not one.
pub const EXPORT_RANGE: &str = "Give the range as two times, like 00:00:10:00..00:00:20:00.";
/// The same where the edit's frame rate is no whole number (29.97): it takes no times.
pub const EXPORT_FRAMES: &str = "This edit's frame rate takes no times here. Set marks, or give the range as two frame numbers, like 250..500.";
/// An export that a person ended: Escape, or the window's close.
pub const EXPORT_STOPPED: &str = "The export was stopped.";
/// One that a fault ended; why stands beside it.
pub const EXPORT_FAULT: &str = "The export could not go on.";
/// A write was refused; the disk full and a place one may not write to are said as they are ([`EXPORT_FULL`], [`EXPORT_MAY`]).
pub const EXPORT_WRITE: &str = "The export could not be saved.";
pub const EXPORT_FULL: &str = "The export could not be saved: the disk is full.";
pub const EXPORT_MAY: &str = "The export could not be saved: you may not write there.";
/// An encoder or the movie's writer refused.
pub const EXPORT_MADE: &str = "The export could not be made.";
/// The sound: more bits a second than its kind of file has room for.
pub const EXPORT_SOUND: &str = "The sound quality asked for is too high for this kind of file. Choose a lower one.";
/// Beside one of those: what it had written is still there.
pub const EXPORT_LEFT: &str = "Some files of the export could not be removed.";
pub fn export_part(dir: &str) -> String {
    format!("What was made so far is in {dir}.")
}

/// An export made: how much, where, and all that is not in it as the edit has it.
pub fn exported(frames: u64, dir: &str, silent: bool, out: &LeftOut) -> String {
    let mut s = format!("Exported {frames} frame{} to {dir}.", if frames == 1 { "" } else { "s" });
    if silent {
        s.push_str(" Stria cannot play the sound of one or more reels, so they are silent.");
    }
    if out.grey {
        s.push_str(" Stria cannot show the picture of one or more clips, so they are grey.");
    }
    if out.n > 0 {
        let (what, are) = if out.n == 1 { ("picture or piece of sound was", "it is") } else { ("pictures or pieces of sound were", "they are") };
        let why = match out.why {
            Cause::Damaged => format!("because {are} damaged"),
            Cause::Large => format!("because {are} too large, or take{} too much work, for Stria", if out.n == 1 { "s" } else { "" }),
            Cause::Mixed => format!("because Stria could not read or show {}", if out.n == 1 { "it" } else { "them" }),
        };
        s.push_str(&format!(" {} {what} left out, {why}.", out.n));
    }
    if out.cut {
        s.push_str(" The sound of one or more clips stops early, because it is damaged.");
    }
    if out.skipped {
        s.push_str(" A file this edit uses is damaged in places. Parts of the export may be missing.");
    }
    s
}

/// What of an edit was left out since it was started (edl/source.rs `Damaged`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub n: u64,
    pub why: Cause,
    /// A clip has no decoder here: it is grey from end to end, and not in `n`.
    pub grey: bool,
    /// The sound of a clip was given up as damaged: silent from there to its end, and that in `n`.
    pub cut: bool,
    /// A clip's reader went past damage in its file: how much of the edit that was is not known, so it is not in `n`.
    pub skipped: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Damaged,
    Large,
    /// Of a kind no decoder here has, or for more than one reason.
    Mixed,
}
impl LeftOut {
    /// Why it is not whole; `None`: all of it was shown.
    fn cause(&self) -> Option<Cause> {
        match (self.n, self.why, self.grey) {
            (0, _, false) => self.skipped.then_some(Cause::Damaged),
            (_, Cause::Damaged, false) => Some(Cause::Damaged),
            (_, Cause::Large, false) if !self.skipped => Some(Cause::Large),
            _ => Some(Cause::Mixed),
        }
    }
    /// What a person is told at the end of an edit that was played.
    pub fn played(&self) -> Option<&'static str> {
        self.cause().map(|c| match c {
            Cause::Damaged if self.n == 0 => EDIT_SKIPPED,
            Cause::Damaged => EDIT_DAMAGED,
            Cause::Large => EDIT_LARGE,
            Cause::Mixed => EDIT_MIXED,
        })
    }
    /// For the wire.
    pub fn word(&self) -> &'static str {
        match self.cause() {
            None => "none",
            Some(Cause::Damaged) => "damaged",
            Some(Cause::Large) => "large",
            Some(Cause::Mixed) => "mixed",
        }
    }
}
