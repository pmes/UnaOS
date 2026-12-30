// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// DEMUXSIZE (LEDGER SR10603): what a person is told of a file that does not open, is damaged, or stops. The wire has the sizes, the
// codes and the codecs. FOR THE MERGE with exec-codecsize: its `budget::words` is the one home; the first part here has its names and its
// text, the second part moves there (docs/dev/evidence/demuxsize/SENTENCES-MERGE.md).

use alloc::{format, string::String};
use timeline_core::edl::EdlError;

// ---- the same in budget/words.rs ----

pub const FILM_NONE: &str = "Stria cannot show the picture of this film. Colour bars are shown instead.";
pub const FILM_MUTE: &str = "Stria cannot play the sound of this film.";
pub const OPEN_ROOM: &str = "This file needs more memory than Stria has.";
pub const OPEN_LARGE: &str = "The pictures of this film are too large for Stria.";
pub const OPEN_LONG: &str = "This file is too large for Stria.";
pub const OPEN_EMPTY: &str = "This file is empty.";
pub const OPEN_READ: &str = "This file could not be read.";
pub const OPEN_KIND: &str = "This file is damaged, or of a kind Stria cannot play.";
pub const OPEN_NOTHING: &str = "Stria found nothing in this file that it can play.";
pub const EDIT_ROOM: &str = "This edit needs more memory than Stria has.";
pub const EDIT_DAMAGED: &str = "Some parts of this edit are damaged and were not shown or heard.";
pub const EDIT_SIZE: &str = "The pictures of a clip in this edit are too large for Stria.";
pub const EDIT_CLIP: &str = "A clip in this edit cannot be played.";
pub const EDIT_FILE: &str = "A file this edit uses is damaged or could not be read.";
pub const EDIT_SHORT: &str = "A clip runs past the end of its file.";
pub const EDIT_WAY: &str = "This edit uses clips in a way that Stria cannot play.";
pub const EDIT_TEXT: &str = "This file is not an edit: it is not plain text.";
pub const EXPORT_ROOM: &str = "There is not enough memory to export this edit.";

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

// ---- this branch's own ----

/// A file not opened, its container known: the bytes are damaged.
pub const OPEN_DAMAGED: &str = "This file is damaged, so it cannot be played.";
/// A file not opened: whole, and of a kind no code here reads.
pub const OPEN_OTHER: &str = "Stria cannot play this kind of file.";
/// A file not opened: more samples, tracks or Clusters than the limits take, however few its bytes.
pub const OPEN_PARTS: &str = "This file has more parts than Stria can open.";

/// The file's card: no decoder took its pictures (budget.rs FILM_NONE speaks of bars, which a card has not).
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
