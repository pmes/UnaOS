// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The Player: its pictures and its sound from the editor's renderer (STRIA-FILE-CAP SR1530: moved whole from media.rs).

use super::*;

// ---- PLAYERFACE (LEDGER SR1454): the Player's pictures from the editor's renderer (named tail block) ----

/// PLAYERFACE (SR1454): the video track's sample pts (ns), sorted (empty without a picture).
/// TABLE-CALLERS (LEDGER SR1508): read whole through demux_core's `try_track_samples` (a paged table through its pages;
/// a memory open from its table), a read fault or a table's lie the caller's refusal; an index open its window.
pub(super) fn video_pts(demux: Option<&Demuxer>, vtrack: Option<&Track>) -> Result<Vec<i64>, gneiss_pal::dsp::demux::Error> {
    let (Some(d), Some(vt)) = (demux, vtrack) else { return Ok(Vec::new()) };
    let Some(i) = d.track_index(vt.id) else { return Ok(Vec::new()) };
    let mut v: Vec<i64> = if d.indexed() { crate::nle::held_track(d, i).map(|s| vt.to_ns(s.pts)).collect() } else { d.try_track_samples(i).map(|s| s.map(|s| vt.to_ns(s.pts))).collect::<Result<_, _>>()? };
    v.sort_unstable();
    Ok(v)
}

/// PLAYERFACE (SR1454): the Player's sink as the road sees it: a step's time (timeline ticks, ns from the stream's first
/// picture) handed on as the source pts of the picture it shows (the newest sample at or before it: after a seek, the
/// picture that COVERS the target, as the old Player showed it), its ordinal the count of samples before that one.
struct RoadSink<'a> {
    inner: &'a mut dyn FrameSink,
    vpts: &'a [i64],
    /// The timeline's tick and its video clips: a step's source time is its clip's `src_at` (EDITLISTPLAY: any segment,
    /// speed or direction).
    tb: timeline_core::Timebase,
    clips: &'a [timeline_core::Clip],
    shown: Option<(u64, i64)>,
}

impl RoadSink<'_> {
    /// Step `out_t`'s picture: its ordinal (the samples before it) and its pts on the Player's clock ([`prog0`] plus its
    /// programme start: a 1x clip's picture starts where its own sample falls in the clip, so a seek's covering picture
    /// keeps its own time; on the grid, the step's time).
    fn at(&self, out_t: i64) -> (u64, i64) {
        let v0 = self.vpts.first().copied().unwrap_or(0);
        let c = self.clips.iter().rev().find(|c| c.at <= out_t).or(self.clips.first());
        let src_t = c.map_or(out_t, |c| c.src_at(out_t));
        let t = self.tb.to_ns(src_t).saturating_add(v0);
        let k = self.vpts.partition_point(|&p| p <= t).saturating_sub(1);
        let prog = match c {
            Some(c) if c.rate_q16 == 0x1_0000 && !c.reverse => self.tb.to_ns(c.at) + (self.vpts.get(k).copied().unwrap_or(t) - v0) - self.tb.to_ns(c.src_in),
            _ => self.tb.to_ns(out_t),
        };
        (k as u64, prog0(self.vpts, self.tb, self.clips).saturating_add(prog))
    }
}

/// PLAYERFACE (SR1454): where the programme starts on the Player's clock (presentation time, the demuxer's edit shift
/// applied): the stream's first sample plus the first clip's source in, less its place (no edit list: the first pts).
pub(super) fn prog0(vpts: &[i64], tb: timeline_core::Timebase, clips: &[timeline_core::Clip]) -> i64 {
    let v0 = vpts.first().copied().unwrap_or(0);
    clips.first().map_or(v0, |c| v0 + tb.to_ns(c.src_in) - tb.to_ns(c.at))
}

impl FrameSink for RoadSink<'_> {
    fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        let (k, pts) = self.at(out_t);
        self.shown = Some((k, pts));
        self.inner.present(pts, w, h, rgba);
    }
    fn takes_planes(&self) -> bool {
        self.inner.takes_planes()
    }
    fn present_planes(&mut self, out_t: i64, p: &Planes) -> bool {
        let (k, pts) = self.at(out_t);
        let took = self.inner.present_planes(pts, p);
        if took {
            self.shown = Some((k, pts));
        }
        took
    }
}

impl Player {
    /// SR1454: the road's new drops into the scheduler's stats (`MediaEnded`'s presented + dropped).
    fn count_drops(&mut self) {
        if let Ok(r) = &self.road {
            let d = r.dropped();
            self.sched.stats.dropped += d.saturating_sub(self.road_dropped);
            self.road_dropped = d;
            let l = r.lost();
            self.info.lost_pictures += l.saturating_sub(self.road_lost);
            self.road_lost = l;
        }
    }

    /// One refresh's picture from the road (see [`RoadSink`]); true: one was presented. The road's end is the picture's
    /// end; a refusal stops playback by name, as a read fault does.
    pub(super) fn road_tick(&mut self, now: i64, sink: &mut dyn FrameSink) -> bool {
        use timeline_core::render::Video;
        let due = now.saturating_add(self.early_ns).saturating_sub(self.prog0_now());
        let Ok(road) = self.road.as_mut() else { return false };
        let mut rs = RoadSink { inner: sink, vpts: &self.vpts, tb: self.road_tb, clips: &self.road_clips, shown: None };
        let got = road.video(Some(due), &mut rs);
        let shown = rs.shown;
        match got {
            Ok(Video::Shown(_)) => {
                self.count_drops();
                let Some((k, pts)) = shown else { return false };
                self.sched.stats.presented += 1;
                if let Some(l) = self.live.as_mut() {
                    l.video_waits = false;
                }
                if let Some(real) = self.road.as_ref().ok().and_then(crate::nle::PlayerRoad::shown_real) {
                    // SWAPBACK on the road: MediaInfo names the decoder whose picture is on the glass
                    self.info.real_video = real;
                    let name = if real { &self.decoder_names.0 } else { &self.decoder_names.1 };
                    if !name.is_empty() {
                        self.info.video_decoder = name.clone();
                    }
                }
                self.meter.av_offset(pts, now);
                self.ordinal = Some(k);
                self.on_glass = Some(pts);
                true
            }
            Ok(Video::End) => {
                self.count_drops();
                self.video_end = true;
                false
            }
            Ok(Video::Waiting { .. }) => {
                if let Some(l) = self.live.as_mut() {
                    l.video_waits = true; // SR1457: the picture due is not buffered
                }
                false
            }
            Ok(_) => false,
            Err(e) => {
                self.stop(e.to_string());
                false
            }
        }
    }
}

// ---- PLAYERFACE (LEDGER SR1455): the Player's sound from the editor's renderer (named tail block) ----

/// PLAYERFACE (SR1455): the road's float mix as the Player takes it: stereo frames up to `room`, each chunk at its frame.
struct FloatFeed {
    room: usize,
    got: Vec<(u64, Vec<f32>)>,
}

impl timeline_core::render::PcmSink for FloatFeed {
    fn write(&mut self, _at: u64, _pcm: &[i16]) -> usize {
        0 // never offered: this sink takes float (RENDER-PCM-FLOAT C: a float sink gets only float)
    }
    fn takes_float(&self) -> bool {
        true
    }
    fn write_float(&mut self, at: u64, pcm: &[f32]) -> usize {
        let n = (pcm.len() / 2).min(self.room);
        if n > 0 {
            self.got.push((at, pcm[..n * 2].to_vec()));
            self.room -= n;
        }
        n
    }
}

impl Player {
    /// SR1455: the road's sound up to `AUDIO_AHEAD_NS` ahead, placed by the ONE `queue_audio` (its meters, its gap and
    /// drop rules) at the programme's start plus its frame. The road's end is the sound's end; "not yet" waits; a
    /// refusal stops by name.
    pub(super) fn pump_road(&mut self) {
        use timeline_core::render::Sound;
        if !self.sound_on_road() || self.audio_eof {
            return;
        }
        let (rate, p0) = (self.audio_rate.max(1), self.prog0_now());
        loop {
            let ahead = self.audio_ahead_ns();
            if ahead >= AUDIO_AHEAD_NS {
                break;
            }
            let room = (((AUDIO_AHEAD_NS - ahead) as i128 * rate as i128 + 999_999_999) / 1_000_000_000) as usize; // frames, rounded up
            let room = room.max(1);
            let mut feed = FloatFeed { room, got: Vec::new() };
            let Ok(road) = self.road.as_mut() else { return };
            let got = road.sound(&mut feed);
            if let Some(real) = road.sound_real() {
                // AUDIO-SWAP-NAME-ROAD (SR1537): MediaInfo names the decoder whose sound the road made, as the picture's
                self.info.audio_decoder = if real { self.audio_real_name.clone() } else { "stand-in".into() };
            }
            // where the real samples end (frames of programme): nothing past it is queued (the road's silence to the clip's
            // stated end is not the file's sound)
            let end = road.sound_end().map(|e| ((e as i128 * rate as i128 + 500_000_000) / 1_000_000_000) as u64);
            for (at, pcm) in std::mem::take(&mut feed.got) {
                let n = end.map_or(pcm.len() / 2, |e| (e.saturating_sub(at) as usize).min(pcm.len() / 2));
                if n > 0 {
                    let pts = p0 + (at as i128 * 1_000_000_000 / rate as i128) as i64;
                    self.queue_audio(pts, rate, &pcm[..n * 2]);
                }
                if end.is_some_and(|e| at + (pcm.len() / 2) as u64 >= e) {
                    self.audio_eof = true;
                }
            }
            if self.audio_eof {
                break;
            }
            match got {
                Ok(Sound::End) => {
                    self.audio_eof = true;
                    break;
                }
                Ok(Sound::Wrote(n)) if n > 0 => {}
                Ok(Sound::Waiting { .. }) => {
                    if let Some(l) = self.live.as_mut() {
                        l.sound_at_end = true; // SR1457: the sound is at the buffered end
                    }
                    break;
                }
                Ok(_) => break,
                // the programme is the source itself, laid at its STATED length: a stream that decodes out a little before
                // it (Opus's end trim) has ended, as the old pump's EOF said; a truncated file is a read fault, by name
                Err(crate::nle::RenderError::Short(_)) => {
                    self.audio_eof = true;
                    break;
                }
                Err(e) => {
                    self.stop(e.to_string());
                    return;
                }
            }
        }
    }
}
