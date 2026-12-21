// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face. NOCUES-PLAYER (LEDGER SR1535, the SR1510 Player under the Q4 conditions): a cue-less Matroska
//! opened by its head plays from the WALK (demux_core::walk through `nle::Sources::walk_source`): the open walks its first
//! stretch; each tick, before anything is pumped or shown, the stretch the road will ask for (the position, the early window,
//! the road's 2 s horizon and 1 s more) must be walked: while it is not, the Player WAITS (`waiting()`, the bus's
//! `MediaWaiting`, SR1457's one word), its clock and device held as a live stall holds them, and walks a bounded number of
//! Clusters this tick. A seek past the walk is the same wait, the road rebuilt from the target once walked; a newer seek
//! replaces the target, a close drops the walk. A walk that cannot go on (a Cluster that will not validate, a read fault past
//! its retries) stops playback by name: waiting always ends.
//!
//! WALK-LOADS-BY-TIME (the seat's ruling on SR1534's measured 36 s far seek): the FACE sets the loads per tick from the time
//! the last walk took (the core stays clockless: it takes `loads`), aiming at a stated share of a 20 ms tick: while waiting
//! (the clock held, nothing to decode) [`WALK_SHARE_WAITING_NS`], half of it; while playing, the walk-ahead shares the tick
//! with decode and present: [`WALK_SHARE_PLAYING_NS`], a tenth (SR1504's budget: pictures take up to 76% of a core in
//! release, leaving ~4.8 ms of a 20 ms tick). Bounded by [`WALK_LOADS_MAX`]; the first walk takes [`WALK_LOADS_FIRST`]; the
//! time per Cluster it divides by rises at once and falls by at most a quarter a tick.

use super::*;
use gneiss_pal::dsp::demux::walk::Walked;
use timeline_core::SourceId;

/// SR1535: the share of a 20 ms tick the walk aims at while the Player waits for it (ns).
pub const WALK_SHARE_WAITING_NS: u64 = 10_000_000;
/// SR1535: the share of a 20 ms tick the walk-ahead aims at while the Player plays (ns).
pub const WALK_SHARE_PLAYING_NS: u64 = 2_000_000;
/// SR1535: the most Clusters a tick walks, and the loads of a walk with no measure yet.
pub const WALK_LOADS_MAX: usize = 64;
pub const WALK_LOADS_FIRST: usize = 4;
/// SR1535: walked beyond the road's horizon (ns): the road never asks a stretch the walk has not covered.
pub const WALK_MARGIN_NS: i64 = 1_000_000_000;
/// SR1535: how far past the position the road's schedule may ask pictures (ns): it builds to its horizon plus one window
/// and fetches a window past that (timeline_core render `extend`, measured: a 2 s window asked 6..8 s at 4 s), so three
/// windows; an ask past the walk all the same is noted on the reel and the road rebuilt once walked ([`Player::walk_gate`]).
pub const WALK_AHEAD_NS: i64 = 3 * crate::nle::PLAYER_WINDOW_NS;
/// SR1535: what the open walks before the first road is built (ns of the reel): the reach ahead and two margins.
pub const FIRST_WALK_NS: i64 = WALK_AHEAD_NS + 2 * WALK_MARGIN_NS;

/// SR1535: the loads of the next walk: `share_ns` over the last walk's time per Cluster (`per_load_ns`, 0: no measure
/// yet), at least 1, at most [`WALK_LOADS_MAX`].
pub fn walk_loads(per_load_ns: u64, share_ns: u64) -> usize {
    if per_load_ns == 0 {
        return WALK_LOADS_FIRST;
    }
    ((share_ns / per_load_ns) as usize).clamp(1, WALK_LOADS_MAX)
}

/// SR1535: a cue-less open's walk state on the Player.
#[derive(Default)]
pub(super) struct WalkGate {
    /// A seek waiting for its stretch to be walked: the road is rebuilt from it once walked.
    to: Option<i64>,
    /// A schedule asked past the walk up to here (ns of the reel): walked before the road is rebuilt (`i64::MIN`: none).
    need: i64,
    /// The Player waits for the walk (the clock and the device held).
    waiting: bool,
    /// The walk's covered time (stream ns) up to which `vpts` holds every picture.
    covered: i64,
    /// The last walk's time per Cluster (ns; 0: none measured yet).
    per_load_ns: u64,
    /// Measure: the ticks walked, the Clusters walked, and the most Clusters one tick walked.
    pub(super) ticks: u64,
    pub(super) clusters: u64,
    pub(super) most: usize,
    /// Measure: the longest single walk call (ns).
    pub(super) worst_ns: u64,
    /// WALK-LOADS-BY-BYTES (SR1550): the last walk's time per byte (ps; 0: none measured yet).
    per_byte_ps: u64,
    /// SR1550 measure: the most one call walked past its byte budget, and the most bytes one call walked.
    pub(super) over_bytes: u64,
    pub(super) most_bytes: u64,
    /// SR1550 measure: the bytes and the time every call walked, in all.
    pub(super) all_bytes: u64,
    pub(super) all_ns: u64,
}

/// SR1535: the open's first stretch walked ([`FIRST_WALK_NS`]) before the first road is built over it; not a cue-less
/// reel: as is. A walk that cannot go on refuses the open by name.
pub(super) fn first_walk(parts: (timeline_core::Timeline, crate::nle::Sources)) -> Result<(timeline_core::Timeline, crate::nle::Sources), crate::nle::RenderError> {
    let id = SourceId(0);
    if !parts.1.walks(id) {
        return Ok(parts);
    }
    loop {
        match parts.1.walk_source(id, FIRST_WALK_NS, WALK_LOADS_MAX) {
            Ok((Walked::Whole, _)) => return Ok(parts),
            Ok(_) => {}
            Err(e) => return Err(crate::nle::RenderError::Demux(format!("walking the file: {e}"))),
        }
    }
}

/// SR1535: a cue-less open's picture times walked so far and its gate (`None`: not a cue-less open).
pub(super) fn walked_vpts(host: &Result<crate::nle::PlayerRoad, crate::nle::RenderError>) -> Option<(Vec<i64>, WalkGate)> {
    let s = &host.as_ref().ok()?.parts().1;
    let (v, covered) = s.walked_pictures(SourceId(0), i64::MIN)?;
    Some((v, WalkGate { covered, need: i64::MIN, ..Default::default() }))
}

impl Player {
    /// SR1535: a cue-less open waits for its walk ([`Player::waiting`]).
    pub(super) fn walk_waiting(&self) -> bool {
        self.walk.as_ref().is_some_and(|g| g.waiting)
    }

    /// SR1535: the measure of the walk so far: (ticks walked, Clusters walked, the most one tick walked, the longest walk
    /// call in ns).
    pub fn walk_measure(&self) -> Option<(u64, u64, usize, u64)> {
        self.walk.as_ref().map(|g| (g.ticks, g.clusters, g.most, g.worst_ns))
    }

    /// SR1535: a seek on a cue-less open whose stretch is not walked: the target kept (a newer seek replaces it), the road
    /// rebuilt once walked ([`Player::walk_gate`]). True: deferred.
    pub(super) fn walk_defer(&mut self, ns: i64) -> bool {
        let to = self.walk_reach(ns);
        let Some(g) = self.walk.as_mut() else { return false };
        let Ok(road) = self.road.as_ref() else { return false };
        if road.parts().1.walk_source(SourceId(0), to, 0).is_ok_and(|(w, _)| w == Walked::Whole) {
            g.to = None;
            return false;
        }
        g.to = Some(ns);
        true
    }

    /// SR1535: the tick's gate: the stretch the road will ask walked, else a bounded walk this tick and the Player waits.
    /// True: hold this tick (waiting, or stopped by the walk).
    /// SR1535: how far the walk must reach (ns of the reel) for the road at position `pos` (the Player's clock).
    fn walk_reach(&self, pos: i64) -> i64 {
        (pos - self.prog0_now()).max(0).saturating_add(self.early_ns + WALK_AHEAD_NS + WALK_MARGIN_NS)
    }

    pub(super) fn walk_gate(&mut self) -> bool {
        // a schedule that asked past the walk holds the grid there: the road is rebuilt from here once that is walked
        let asked = self.road.as_ref().ok().and_then(|r| r.parts().1.take_unwalked(SourceId(0)));
        let now = self.clock.media_ns();
        let Some(g) = self.walk.as_mut() else { return false };
        if let Some(a) = asked {
            g.need = g.need.max(a.saturating_add(WALK_MARGIN_NS));
            g.to.get_or_insert(now);
        }
        let pos = g.to.unwrap_or(now);
        let g_need = g.need;
        let to = self.walk_reach(pos).max(g_need);
        let g = self.walk.as_ref().expect("the gate");
        let aim = walk_aim(if g.waiting || g.to.is_some() { WALK_SHARE_WAITING_NS } else { WALK_SHARE_PLAYING_NS }); // WALK-LOADS-BY-BYTES (SR1550): below the share
        let (loads, budget) = (walk_loads(g.per_load_ns, aim), walk_budget(g.per_byte_ps, aim));
        let covered = g.covered;
        let Ok(road) = self.road.as_ref() else { return false };
        let s = &road.parts().1;
        let t0 = std::time::Instant::now();
        let got = s.walk_source_bytes(SourceId(0), to, loads, budget);
        let took = t0.elapsed().as_nanos() as u64;
        let more = s.walked_pictures(SourceId(0), covered);
        let g = self.walk.as_mut().expect("the gate");
        let w = match got {
            Ok((w, n, b)) => {
                if n > 0 {
                    g.per_load_ns = (took / n as u64).max(g.per_load_ns - g.per_load_ns / 4).max(1); // up at once, down by a quarter a tick: one slow tick does not overshoot the next
                    g.per_byte_ps = (took.saturating_mul(1000) / b.max(1)).max(g.per_byte_ps - g.per_byte_ps / 4).max(1); // SR1550: the same rule per byte
                    (g.over_bytes, g.most_bytes, g.all_bytes, g.all_ns) = (g.over_bytes.max(b.saturating_sub(budget)), g.most_bytes.max(b), g.all_bytes + b, g.all_ns + took);
                    (g.ticks, g.clusters, g.most, g.worst_ns) = (g.ticks + 1, g.clusters + n as u64, g.most.max(n), g.worst_ns.max(took));
                }
                w
            }
            Err(e) => {
                g.waiting = false;
                self.stop(format!("demux: walking the file: {e}")); // condition 4: named, never an endless wait
                return true;
            }
        };
        if let Some((v, at)) = more.filter(|m| m.1 > covered) {
            self.vpts.extend(v);
            g.covered = at;
        }
        match w {
            Walked::NotYet { .. } => {
                if !g.waiting {
                    g.waiting = true;
                    self.clock.pause(); // held as a live stall holds it
                    if let Some(o) = self.aout.as_mut() {
                        o.set_paused(true);
                    }
                }
                true
            }
            Walked::Whole => {
                let (to, was) = (g.to.take(), std::mem::replace(&mut g.waiting, false));
                g.need = i64::MIN;
                if let Some(ns) = to {
                    self.reroad(ns);
                }
                if was && self.running && !self.rate_held {
                    self.play();
                }
                self.stopped.is_some()
            }
        }
    }
}

// ---- WALK-LOADS-BY-BYTES (LEDGER SR1550): the walk aims below its share and is bounded by bytes (named tail block) ----

/// SR1550: the part of a share a walk call aims at (percent). Aiming AT the share put 19 of 166 calls over it on an idle
/// box (SR1548's measure: p50 9.87 ms, max 10.54 ms of 10 ms); aiming below it leaves the noise inside the share.
pub const WALK_AIM_PERCENT: u64 = 80;

/// SR1550: the time a call aims at for `share_ns`.
pub fn walk_aim(share_ns: u64) -> u64 {
    share_ns / 100 * WALK_AIM_PERCENT
}

/// SR1550: the bytes a call may walk for `aim_ns` at the last walk's time per byte (`per_byte_ps`, 0: none measured yet:
/// no limit, the first call's [`WALK_LOADS_FIRST`] bound it), at least 1. The core stops after the Cluster that reaches
/// it, so a call passes its aim by at most one Cluster's time: a Cluster 20 times the rest no longer makes a call of
/// `loads` such Clusters.
pub fn walk_budget(per_byte_ps: u64, aim_ns: u64) -> u64 {
    if per_byte_ps == 0 {
        return u64::MAX;
    }
    (aim_ns.saturating_mul(1000) / per_byte_ps).max(1)
}

impl Player {
    /// SR1550: the byte measure of the walk so far: (the most one call walked past its budget, the most one call walked,
    /// the bytes and the ns every call walked in all).
    pub fn walk_bytes_measure(&self) -> Option<(u64, u64, u64, u64)> {
        self.walk.as_ref().map(|g| (g.over_bytes, g.most_bytes, g.all_bytes, g.all_ns))
    }
}
