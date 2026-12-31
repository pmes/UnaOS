// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SR10966: H.264 for STRIA.ELF: h264_core, and what becomes of a picture that is lost. The film goes on, so a lost one is no error; but who plays
// it counts it (`take_loss`), and an edit shows the last good picture at its time (`hold`, `waiting`), in the order of times: H.264 pictures come out
// later than their packets, and a time that goes backwards would hide good ones. The host's half is handlers/stria's `Vid::stand`.

use alloc::boxed::Box;
use alloc::vec::Vec;

use h264_core::{Budget, Decoder, Error, Frame, Refused};

/// No H.26x stream holds a picture back for longer than so many (A.3.1).
const MOST_HELD: u8 = 16;

pub struct Avc {
    pub dec: Box<Decoder>,
    /// The samples are units with their lengths (an avcC), not with start codes.
    lengths: bool,
    /// What is fed next is a packet, empty or not, and not the film's end.
    packet: bool,
    lost: Option<Error>,
    hold: bool,
    /// The times of the lost pictures nobody has shown the last one at yet, the earliest first, and the packets since.
    owed: Vec<(i64, u8)>,
}

/// What comes next, in the order of times.
pub enum AvcOut {
    Picture(Frame),
    /// The last picture again, at this time.
    Held(i64),
}

impl Avc {
    pub fn new(config: &[u8], room: Budget) -> Result<Avc, Error> {
        let mut dec = Box::new(Decoder::with_budget(room));
        if !config.is_empty() {
            dec.configure_avcc(config)?;
        }
        Ok(Avc { dec, lengths: !config.is_empty(), packet: false, lost: None, hold: false, owed: Vec::new() })
    }

    pub fn reset(&mut self) {
        self.dec.reset();
        self.lost = None;
        self.packet = false;
        self.owed.clear();
    }

    /// The caller shows the last picture at a lost one's time, and asks [`Self::waiting`] for it.
    pub fn hold(&mut self) {
        self.hold = true;
    }

    pub fn holds(&self) -> bool {
        self.hold
    }

    /// What is fed next is a packet of the file, `key`: marked as one the film can be entered at. One of no bytes is then no picture's, or a lost entry
    /// one's (SR10967), and the film goes on.
    pub fn packet(&mut self, key: bool) {
        self.packet = true;
        self.dec.set_key(key);
    }

    /// One packet, its picture's time `at`; an empty one that [`Self::packet`] did not name is the end. An error (a refusal, or a stream of another kind) ends the film; a lost
    /// picture is none, however many there are: it is in [`Self::take_loss`].
    pub fn feed(&mut self, data: &[u8], at: i64) -> Result<(), Error> {
        let before = self.dec.lost_pictures();
        self.owed.iter_mut().for_each(|o| o.1 = o.1.saturating_add(1));
        let end = !core::mem::take(&mut self.packet) && data.is_empty();
        let r = if end {
            self.dec.flush();
            Ok(())
        } else {
            self.dec.set_tag(at);
            if self.lengths {
                self.dec.decode_sample(data)
            } else {
                let r = self.dec.decode_annexb(data);
                self.dec.end_access_unit();
                r
            }
        };
        let r = match self.dec.take_lost() {
            // work that ran out at its end before all: that is no broken stream
            Some(e) if r.is_ok() || matches!(e.refusal(), Some(Refused::Work | Refused::Stopped)) => Err(e),
            _ => r,
        };
        match r {
            Err(e @ (Error::Invalid(_) | Error::Truncated)) => {
                if self.dec.lost_pictures() > before {
                    self.lost = Some(e);
                    if !end {
                        self.owe(at);
                    }
                }
                Ok(())
            }
            r => r,
        }
    }

    /// The last packet's picture is lost, and this is why; once.
    pub fn take_loss(&mut self) -> Option<Error> {
        self.lost.take()
    }

    /// There is no picture at `at`, and the last one is to be shown there.
    pub fn owe(&mut self, at: i64) {
        if self.hold {
            let i = self.owed.partition_point(|o| o.0 <= at);
            self.owed.insert(i, (at, 0)); // no more than MOST_HELD and one, where the caller asks `waiting` after each packet
        }
    }

    /// What is ready to be shown; `end`: no packet follows. A lost picture's turn has come when a later one is out, or none before it can be.
    pub fn waiting(&mut self, end: bool) -> Option<AvcOut> {
        let next = self.dec.next_tag();
        if let Some(&(at, age)) = self.owed.first() {
            if next.map_or(end || age >= MOST_HELD, |t| at < t) {
                self.owed.remove(0);
                return Some(AvcOut::Held(at));
            }
        }
        self.dec.next_frame().map(AvcOut::Picture)
    }
}
