// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (SR10301): the transport half of the face, moved from the kernel's vplay.rs (STRIAKSHUTTLE SR9061, STRIAKSHUTTLEHOLD
// SR9105, the scrub SR10254): J / K / L through timeline_core's one ladder, the ruler scrub, Escape. A restart is
// `Player::restart`, so the kernel's "a restart is in flight" waits are gone.

use timeline_core::editor::{shuttle_rate, SHUTTLE_MAX};

use super::Edit;
use crate::{Line, Play};

impl Edit {
    /// `shuttle+`, `shuttle-` or `stop`. Forward only; above 1x there is no sound.
    pub fn shuttle(&mut self, w: &str) {
        let (p, f) = (&mut self.p, &mut self.f);
        f.dirty = true;
        if w == "shuttle-" {
            f.notes.error = Some(alloc::string::String::from("shuttle-: this player plays forward only"));
            return;
        }
        if w == "stop" {
            p.set_playing(false);
        } else {
            p.run(shuttle_rate(w, p.playing, p.rate, SHUTTLE_MAX));
        }
        Line::new(b":: STRIA: edit shuttle ").put(w.as_bytes()).put(b" rate=").dec(p.rate).put(b" playing=").dec(p.playing as i64).put(b" ::").wire();
    }

    /// The ruler is dragged: the picture under it is shown still, and an edit that played plays on after the release.
    pub fn scrub(&mut self, t: i64) {
        if self.p.playing {
            self.p.set_playing(false);
            self.f.resume = true;
        }
        self.p.go(t);
    }

    pub fn scrub_end(&mut self) {
        if core::mem::take(&mut self.f.resume) {
            self.p.set_playing(true);
        }
    }

    /// Escape: a live drag, a held header or the find text goes. `false`: nothing was live.
    pub fn cancel(&mut self) -> bool {
        let l = self.layout();
        let f = &mut self.f;
        let c = timeline_core::face::cancel_live(&mut f.st, &mut self.p.st, &l, Some(&mut f.words.find));
        if c.noted {
            f.notes.clear();
        }
        f.dirty |= c.ended;
        f.live = None;
        self.scrub_end();
        c.ended
    }
}
