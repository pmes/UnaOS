// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SR10967: whose turn it is in one video run of an edit: what its decoder has ready, the next packet, or the end. Apart from the reel and the
// decoder, so that the host can play whole films through it (handlers/stria/tests/stria_avc.rs).

/// What a decoder has.
pub enum Ready<P> {
    Picture(P),
    /// The last picture again, at this time.
    Hold(i64),
    Nothing,
    /// One went for want of memory, and the next may be ready.
    Dropped,
}

pub enum Fed<P> {
    /// The track's end, and what the decoder gave at the word of it.
    End(Option<P>),
    /// Another track's packet.
    Other,
    /// One of this track's, its time, and what came of it. It may be empty.
    Packet(i64, Ready<P>),
}

/// The reel with its decoder.
pub trait Feeder {
    type Pic;
    type Stop;
    fn at(p: &Self::Pic) -> i64;
    /// What is ready before another packet is read; `end`: none follows.
    fn waiting(&mut self, end: bool) -> Ready<Self::Pic>;
    fn read(&mut self) -> Result<Fed<Self::Pic>, Self::Stop>;
}

pub enum Give<P> {
    Picture(P),
    Hold(i64),
    End,
}

/// Where the run is: the greatest time a packet had, the greatest one given, and whether the packets are at their end.
#[derive(Clone, Copy, Default)]
pub struct Turns {
    drained: bool,
    told_to: Option<i64>,
    shown_to: Option<i64>,
}

impl Turns {
    pub fn next<R: Feeder>(&mut self, reel: &mut R) -> Result<Give<R::Pic>, R::Stop> {
        loop {
            match reel.waiting(self.drained) {
                Ready::Dropped => continue,
                Ready::Picture(p) => return Ok(self.picture::<R>(p)),
                Ready::Hold(at) => return Ok(self.hold(at)),
                Ready::Nothing if self.drained => {
                    // the film's last sample has no picture: the last one stands to the film's end
                    return Ok(match self.told_to {
                        Some(at) if self.shown_to.is_some_and(|s| s < at) => self.hold(at),
                        _ => Give::End,
                    });
                }
                Ready::Nothing => {}
            }
            match reel.read()? {
                Fed::End(last) => {
                    self.drained = true;
                    if let Some(p) = last {
                        return Ok(self.picture::<R>(p));
                    }
                }
                Fed::Packet(at, r) => {
                    self.told_to = self.told_to.max(Some(at));
                    match r {
                        Ready::Picture(p) => return Ok(self.picture::<R>(p)),
                        Ready::Hold(at) => return Ok(self.hold(at)),
                        Ready::Nothing | Ready::Dropped => {}
                    }
                }
                Fed::Other => {}
            }
        }
    }

    fn picture<R: Feeder>(&mut self, p: R::Pic) -> Give<R::Pic> {
        self.shown_to = self.shown_to.max(Some(R::at(&p)));
        Give::Picture(p)
    }

    fn hold<P>(&mut self, at: i64) -> Give<P> {
        self.shown_to = self.shown_to.max(Some(at));
        Give::Hold(at)
    }
}
