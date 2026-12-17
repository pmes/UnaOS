// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365): the export's road over `timeline_core::render` in TIME order with bounded memory (ring 3's; the
//! host's once its sources implement `render::Source`). Each video step is rendered offline (`Renderer::video(.., None,
//! ..)`: never dropped), then the sound due by the END of that frame (the kernel export's interleave rule,
//! `stream_sound`) through `Renderer::sound`, which keeps what a sink does not take, so the PCM is the stream
//! `render_all` makes; after the last picture the sound runs to its end.

use core::fmt;

use timeline_core::render::{self, PcmSink, Renderer, Source, Video};
use timeline_core::Kind;

use crate::{Export, Fail, Files};

/// Why [`drive`] stopped.
#[derive(Debug)]
pub enum DriveFail<E> {
    /// The render's own refusal.
    Render(render::Error),
    /// The export's ([`Fail`]).
    Export(Fail<E>),
    /// The face's `progress` asked to stop.
    Stopped,
}

impl<E: fmt::Display> fmt::Display for DriveFail<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use render::Error as R;
        match self {
            DriveFail::Export(e) => write!(f, "{e}"),
            DriveFail::Stopped => f.write_str("the export was stopped"),
            DriveFail::Render(R::Room { what, need, free }) => write!(f, "the export needs {need} bytes for the {what} and {free} are free"),
            DriveFail::Render(R::NoSource(s)) => write!(f, "the timeline names source {} and it is not there", s.0),
            DriveFail::Render(R::NoStream(s, k)) => write!(f, "source {} has no {} stream", s.0, if *k == Kind::Video { "video" } else { "audio" }),
            DriveFail::Render(R::Demux(m)) => write!(f, "a reel could not be read: {m}"),
            DriveFail::Render(R::Decode(m)) => write!(f, "a picture could not be decoded: {m}"),
            DriveFail::Render(R::Format { src, rate, channels }) => write!(f, "source {} has {channels} channels at {rate} Hz: no downmix for {channels} channels (1 to 8 play in any project)", src.0), // RENDER-CHANNEL-MAP-ALL (SR1463)
            DriveFail::Render(R::Short(s)) => write!(f, "source {} ended before the timeline did", s.0),
            DriveFail::Render(R::NoSize) => f.write_str("the timeline has no picture size to export"),
            DriveFail::Render(R::Schedule(e)) => write!(f, "the timeline could not be scheduled: {e:?}"),
            // RENDERGUARD (LEDGER SR1400): the core's refusals of a crafted file's numbers
            DriveFail::Render(R::Size { src: Some(s), w, h, max }) => write!(f, "source {} states a {w}x{h} picture; a side is 1 to {max} pixels", s.0),
            DriveFail::Render(R::Size { src: None, w, h, max }) => write!(f, "the export size {w}x{h} is refused; a side is 1 to {max} pixels"),
            DriveFail::Render(R::Count { src, what, said, room }) => write!(f, "source {}'s {what} claims {said} where {room} fit", src.0),
            DriveFail::Render(R::Growing { src, what }) => write!(f, "source {} is still growing: {what}", src.0), // LIVEGROW (SR1431)
        }
    }
}

impl<E> DriveFail<E> {
    /// The cause [`Export::stop`] takes: the person stopped it, a write failed, or a refusal.
    pub fn why(&self) -> crate::Why {
        match self {
            DriveFail::Stopped => crate::Why::Cancelled,
            DriveFail::Export(f) => crate::Why::of(f),
            DriveFail::Render(_) => crate::Why::Failed,
        }
    }
}

/// The export as a `PcmSink` that takes frames only before `due` (stream frames).
struct Due<'a, F: Files> {
    x: &'a mut Export<F>,
    due: u64,
}

impl<F: Files> PcmSink for Due<'_, F> {
    fn write(&mut self, at: u64, pcm: &[i16]) -> usize {
        let ch = self.x_ch();
        let room = self.due.saturating_sub(at) as usize;
        let n = (pcm.len() / ch).min(room);
        if n == 0 {
            return 0;
        }
        self.x.write(at, &pcm[..n * ch])
    }
}

impl<F: Files> Due<'_, F> {
    fn x_ch(&self) -> usize {
        self.x.audio_ch()
    }
}

impl<F: Files> Export<F> {
    fn audio_ch(&self) -> usize {
        self.held_fmt().map_or(1, |(_, c)| c.max(1) as usize)
    }
}

/// Render `r` into `x` in time order; `progress(done, total)` after each frame (false: stop). Every refusal is named;
/// a failed or stopped export is the face's to [`Export::stop`] by [`DriveFail::why`].
pub fn drive<S: Source, F: Files>(r: &mut Renderer<S>, src: &mut S, x: &mut Export<F>, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<(), DriveFail<F::Error>> {
    let fmt = r.format();
    x.set_audio_fmt(fmt);
    let total = r.video_total(src).map_err(DriveFail::Render)?; // LONGPLAY (SR1448): the range's video steps, whole or windowed
    let tb = r.timeline().tb;
    let mut done = 0u64;
    loop {
        if x.failed() {
            return Err(DriveFail::Export(x.take_fail().expect("failed")));
        }
        match r.video(src, None, x).map_err(DriveFail::Render)? {
            Video::Shown(t) | Video::Skipped(t) => {
                done += 1;
                if let Some((rate, _)) = fmt {
                    let due = render::samples(tb.to_ns(t + 1), rate).max(0) as u64;
                    r.sound(src, &mut Due { x, due }).map_err(DriveFail::Render)?;
                }
                if !progress(done, total) {
                    return Err(DriveFail::Stopped);
                }
            }
            Video::NotDue => unreachable!("offline: every step is due"),
            Video::Waiting { .. } => unreachable!("offline: a growing source is refused before any step (LIVEGROW SR1431)"),
            Video::End => break,
        }
    }
    if fmt.is_some() {
        while !matches!(r.sound(src, x).map_err(DriveFail::Render)?, render::Sound::End) {}
    }
    match x.take_fail() {
        Some(e) => Err(DriveFail::Export(e)),
        None => Ok(()),
    }
}

/// RENDERGUARD (SR1400): the export's sentences for the core's two new refusals, pinned.
#[cfg(test)]
mod renderguard_words {
    use super::DriveFail;
    use alloc::string::ToString;
    use timeline_core::render::Error as R;
    use timeline_core::SourceId;

    #[test]
    fn renderguard_drive_words_name_the_reel() {
        let w = |e| DriveFail::<&str>::Render(e).to_string();
        assert_eq!(w(R::Size { src: Some(SourceId(2)), w: 70000, h: 2, max: 65536 }), "source 2 states a 70000x2 picture; a side is 1 to 65536 pixels");
        assert_eq!(w(R::Size { src: None, w: 16385, h: 2, max: 16384 }), "the export size 16385x2 is refused; a side is 1 to 16384 pixels");
        assert_eq!(w(R::Count { src: SourceId(1), what: "planes", said: 7, room: 8 }), "source 1's planes claims 7 where 8 fit");
    }
}
