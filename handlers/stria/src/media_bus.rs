// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Stria's media bus face (PLAYBACK M4): the `Media*` verbs of `bandy::SMessage`.
//!
//! [`MediaService::spawn`] starts one thread that owns every playback session (a cpal stream is
//! not `Send` on every platform, so sessions never cross threads) and runs them at the display
//! cadence. Requests, keyed by the media url:
//!
//! | in | effect | out |
//! |---|---|---|
//! | `PlayMedia { url, .. }` | open (if new) and play | `MediaOpened`, `MediaFrame`…, `MediaEnded` |
//! | `MediaPoster { url }` | open, present the first frame, stay paused | `MediaOpened`, one `MediaFrame` |
//! | `MediaPause` / `MediaResume` | freeze / run the session's clock | frames stop / resume |
//! | `MediaSeek { url, position_ns }` | keyframe at or before, decode forward | the frame at the target |
//! | `MediaMute { url, muted }` | zero / restore the samples sent to the device (clock runs on) | |
//! | `MediaVolume { url, volume }` | scale the samples sent to the device (0..=1; mute wins) | |
//! | `MediaRate { url, rate }` | 0 holds the clock (session stays playing); 0.25..=4 runs the master clock at that rate, audio time-stretched (WSOLA, pitch kept); outside that, clamped (logged) | |
//! | `MediaStop { url }` | close the session | `MediaEnded` |
//!
//! A stream with no video track is an AUDIO-ONLY session (AUDIOTRACK, SR45): `MediaOpened`
//! carries width = height = 0 and `video` = "", and instead of pictures every tick whose audio
//! meters came due fires a 0×0 `MediaFrame` whose `levels` are the peak L/R per 50 ms window
//! (a video session attaches its due meters to the next frame). Failures (unreadable url,
//! nothing playable) answer `MediaError`. Urls are `file://` and a whole path (SR2018); network
//! fetches are Aether's — it caches the http(s) resource and hands Stria the file
//! (AUDIOTRACK M4).
//!
//! AETHERMEDIA2 (SR134): a `mediasource:<journal>` key is a Media Source Extensions session — a
//! [`MediaSourceFeed`] tails the page's journal of MediaSource records each tick; the session opens
//! (`MediaOpened`) once every SourceBuffer has its initialization segment, plays the appended frames
//! through `Player::open_live`, holds at the buffered end, and ends (`MediaEnded`) after endOfStream.
//! Requests that arrive before it can open are remembered (play / pause).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use bandy::{SMessage, Synapse};
use gneiss_pal::dsp::avsync::SystemTime;
use tokio::sync::broadcast::error::TryRecvError;

use crate::media::{AudioOut, Player, Tick, resonance_out};
use timeline_core::render::FrameSink;
use crate::media_source::{self, MediaSourceFeed};

struct Session {
    player: Player,
    _engine: Option<resonance::AudioEngine>,
    playing: bool,
    ended: bool,
    levels: Vec<[f32; 2]>,
    /// AETHERMEDIA2 (SR134): the MediaSource feed of a `mediasource:` session.
    feed: Option<MediaSourceFeed>,
    /// PLAYERFACE (SR1457): what the last `MediaWaiting` said (the session holds at its buffered end or a gap).
    waiting: bool,
}

/// AETHERMEDIA2 (SR134): a `mediasource:` session not yet open (no initialization segment on every
/// SourceBuffer): its feed and whether the requester asked it to play.
struct PendingFeed {
    feed: MediaSourceFeed,
    play: bool,
}

/// ONEFACE-FRAMESINK step 1 (LEDGER SR1415): the bus's picture sink is THE picture sink (`render::FrameSink`). The Player
/// hands it the RGBA the bus has always sent (its rule, `media::Player`); the frame is held until the tick returns, then
/// the meters that came due in that tick ([`Player::take_levels`]) are applied as before (an audio-only session fires them
/// as 0x0 frames, a video's ride its next frame, at most the last second's worth) and the frame fires carrying them: the
/// same messages in the same order as when the meters were sink callbacks.
#[derive(Default)]
struct BusSink {
    frame: Option<(i64, u32, u32, Vec<u8>)>,
}
impl FrameSink for BusSink {
    fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        self.frame = Some((out_t, w, h, rgba.to_vec()));
    }
}

/// SR1415: one tick's meters and frame on the bus (see [`BusSink`]).
fn fire_tick(synapse: &Synapse, url: &str, audio_only: bool, levels: &mut Vec<[f32; 2]>, due: Vec<crate::media::Levels>, frame: Option<(i64, u32, u32, Vec<u8>)>) {
    for (pts_ns, peaks, _) in due {
        if audio_only {
            synapse.fire(SMessage::MediaFrame { url: url.to_string(), pts_ns, width: 0, height: 0, rgba: Vec::new(), levels: peaks });
        } else {
            levels.extend_from_slice(&peaks);
            // a video's meters ride its frames; keep at most the last second's worth
            let n = levels.len();
            if n > 20 {
                levels.drain(..n - 20);
            }
        }
    }
    if let Some((pts_ns, width, height, rgba)) = frame {
        let levels = std::mem::take(levels);
        synapse.fire(SMessage::MediaFrame { url: url.to_string(), pts_ns, width, height, rgba, levels });
    }
}

/// The file a media url names: `file://` and a whole path, as it is, and nothing else (STRIA-ASKED-FILES, LEDGER SR2018). All who
/// ask for a film of the person's say it so; a text without it is somebody's word that was never read as an address.
pub fn local_path(url: &str) -> Option<std::path::PathBuf> {
    url.strip_prefix("file://").filter(|p| std::path::Path::new(p).is_absolute()).map(Into::into)
}

pub struct MediaService {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl MediaService {
    /// Start the service. `with_audio` opens a resonance output per session whose audio track
    /// decodes (false for headless hosts and tests: wall clock, silent).
    pub fn spawn(synapse: Synapse, display_hz: u32, with_audio: bool) -> MediaService {
        let stop = Arc::new(AtomicBool::new(false));
        let st = stop.clone();
        let mut rx = synapse.subscribe();
        let thread = std::thread::Builder::new()
            .name("stria-media".into())
            .spawn(move || {
                let period = Duration::from_nanos(1_000_000_000 / display_hz.max(1) as u64);
                let mut sessions: HashMap<String, Session> = HashMap::new();
                let mut feeds: HashMap<String, PendingFeed> = HashMap::new();
                let mut next = Instant::now();
                while !st.load(Ordering::Acquire) {
                    loop {
                        match rx.try_recv() {
                            Ok(msg) => {
                                if !handle_feed_request(&mut sessions, &mut feeds, &msg) {
                                    handle(&synapse, &mut sessions, msg, display_hz, with_audio)
                                }
                            }
                            Err(TryRecvError::Lagged(n)) => log::warn!("[STRIA] :: media bus lagged {n}"),
                            Err(_) => break,
                        }
                    }
                    poll_feeds(&synapse, &mut sessions, &mut feeds, display_hz, with_audio);
                    for (url, s) in sessions.iter_mut() {
                        if s.ended {
                            continue;
                        }
                        let audio_only = !s.player.info().has_video;
                        let mut sink = BusSink::default();
                        let ticked = s.player.tick(&mut sink);
                        fire_tick(&synapse, url, audio_only, &mut s.levels, s.player.take_levels(), sink.frame); // SR1415: the tick's meters, then its frame
                        if s.player.waiting() != s.waiting {
                            // PLAYERFACE (SR1457): the live session's stall, once at each change (HTML `waiting` / `playing`)
                            s.waiting = s.player.waiting();
                            synapse.fire(SMessage::MediaWaiting { url: url.clone(), waiting: s.waiting });
                        }
                        if ticked == Tick::Stopped {
                            // DEMUX-READ-SPANS-PLAYER (SR1436): the file failed under the session: the one MediaError with the
                            // editor's sentence, nothing after it (no frame: the face keeps the last one up beside the words)
                            s.ended = true;
                            synapse.fire(SMessage::MediaError { url: url.clone(), error: s.player.stopped().unwrap_or("stopped").to_string() });
                            continue;
                        }
                        if ticked == Tick::Ended && s.playing {
                            s.ended = true;
                            let st = s.player.stats();
                            synapse.fire(SMessage::MediaEnded { url: url.clone(), presented: st.presented, dropped: st.dropped });
                        }
                    }
                    next += period;
                    let now = Instant::now();
                    if next > now {
                        std::thread::sleep(next - now);
                    } else {
                        next = now;
                    }
                }
            })
            .expect("stria-media thread");
        MediaService { stop, thread: Some(thread) }
    }
}

impl Drop for MediaService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn open(synapse: &Synapse, url: &str, display_hz: u32, with_audio: bool) -> Option<Session> {
    let err = |e: String| {
        synapse.fire(SMessage::MediaError { url: url.to_string(), error: e });
        None
    };
    let Some(path) = local_path(url) else { return err("only local files (file://) are opened by Stria".into()) };
    // DEMUX-READ-SPANS-PLAYER (LEDGER SR1436): the file through its source, never read whole, and opened ONCE: the
    // rate the resonance stream opens with is asked of the open the Player then plays (no second parse).
    let src = match crate::file_at::open(&path) {
        Ok(f) => f,
        Err(e) => return err(format!("{}: {e}", path.display())),
    };
    let opened = match crate::media_open::Opened::from_source(src) {
        Ok(o) => o,
        Err(e) => return err(e.to_string()),
    };
    let rate = opened.audio_rate();
    let (engine, out): (Option<resonance::AudioEngine>, Option<Box<dyn AudioOut>>) = if with_audio && rate > 0 {
        match resonance_out(rate) {
            Some((e, f)) => (Some(e), Some(Box::new(f))),
            None => (None, None),
        }
    } else {
        (None, None)
    };
    match Player::open_opened(opened, Arc::new(SystemTime::new()), out, display_hz) {
        Ok(player) => {
            let i = player.info().clone(); let info = crate::media::summary_line(&i); // STRIAINFOBITRATEFACE (SR734): the one-line summary, taken before the literal moves i.video
            synapse.fire(SMessage::MediaOpened {
                url: url.to_string(),
                duration_ns: i.duration_ns,
                width: i.width,
                height: i.height,
                video: i.video,
                audio: i.audio,
                real_video: i.real_video,
                audio_clock: i.audio_clock, info,
            });
            Some(Session { player, _engine: engine, playing: false, ended: false, levels: Vec::new(), feed: None, waiting: false })
        }
        Err(e) => err(e.to_string()),
    }
}

/// AETHERMEDIA2 (SR134): a request for a `mediasource:` key that has no open session yet is kept on
/// its pending feed (created by `PlayMedia` / `MediaPoster`). True when the request was consumed.
fn handle_feed_request(sessions: &mut HashMap<String, Session>, feeds: &mut HashMap<String, PendingFeed>, msg: &SMessage) -> bool {
    let url = match msg {
        SMessage::PlayMedia { url, .. }
        | SMessage::MediaPoster { url }
        | SMessage::MediaPause { url }
        | SMessage::MediaResume { url }
        | SMessage::MediaStop { url } => url,
        _ => return false,
    };
    if !url.starts_with(media_source::SCHEME) || sessions.contains_key(url) {
        return false;
    }
    match msg {
        SMessage::PlayMedia { .. } | SMessage::MediaPoster { .. } | SMessage::MediaResume { .. } => {
            let play = !matches!(msg, SMessage::MediaPoster { .. });
            if let Some(p) = feeds.get_mut(url) {
                p.play |= play;
            } else {
                let Some(feed) = MediaSourceFeed::for_url(url) else { return false }; // refused by `open`, in words
                feeds.insert(url.clone(), PendingFeed { feed, play });
            }
        }
        SMessage::MediaPause { .. } => {
            if let Some(p) = feeds.get_mut(url) {
                p.play = false;
            }
        }
        SMessage::MediaStop { .. } => {
            feeds.remove(url);
        }
        _ => {}
    }
    true
}

/// AETHERMEDIA2 (SR134): read every feed's journal; open the sessions whose SourceBuffers all have an
/// initialization segment (`MediaOpened`), and hand open sessions their rebuilt demuxer.
fn poll_feeds(synapse: &Synapse, sessions: &mut HashMap<String, Session>, feeds: &mut HashMap<String, PendingFeed>, hz: u32, with_audio: bool) {
    let mut ready: Vec<String> = Vec::new();
    for (url, p) in feeds.iter_mut() {
        p.feed.poll();
        if let Some(why) = &p.feed.broken {
            synapse.fire(SMessage::MediaError { url: url.clone(), error: format!("MediaSource journal: {why}") });
            ready.push(url.clone());
        } else if p.feed.ready() {
            ready.push(url.clone());
        }
    }
    for url in ready {
        let Some(p) = feeds.remove(&url) else { continue };
        if p.feed.broken.is_some() {
            continue;
        }
        let Some(demux) = p.feed.demuxer() else { continue };
        let rate = p.feed.audio_rate();
        let (engine, out): (Option<resonance::AudioEngine>, Option<Box<dyn AudioOut>>) = if with_audio && rate > 0 {
            match resonance_out(rate) {
                Some((e, f)) => (Some(e), Some(Box::new(f))),
                None => (None, None),
            }
        } else {
            (None, None)
        };
        match Player::open_live(demux, Arc::new(SystemTime::new()), out, hz) {
            Ok(mut player) => {
                player.refresh_live(demux_again(&p.feed), p.feed.duration_ns(), p.feed.ended());
                let i = player.info().clone(); let info = crate::media::summary_line(&i); // STRIAINFOBITRATEFACE (SR734): the one-line summary, taken before the literal moves i.video
                synapse.fire(SMessage::MediaOpened {
                    url: url.clone(),
                    duration_ns: p.feed.duration_ns(),
                    width: i.width,
                    height: i.height,
                    video: i.video,
                    audio: i.audio,
                    real_video: i.real_video,
                    audio_clock: i.audio_clock, info,
                });
                if p.play {
                    player.play();
                }
                sessions.insert(url, Session { player, _engine: engine, playing: p.play, ended: false, levels: Vec::new(), feed: Some(p.feed), waiting: false });
            }
            Err(e) => synapse.fire(SMessage::MediaError { url, error: e.to_string() }),
        }
    }
    for s in sessions.values_mut() {
        let Some(feed) = s.feed.as_mut() else { continue };
        if feed.poll() {
            if let Some(d) = feed.demuxer() {
                s.player.refresh_live(d, feed.duration_ns(), feed.ended());
                s.ended = false;
            }
        }
    }
}

/// The feed's demuxer again (it is Some once the feed is ready), for the first `refresh_live`, which
/// positions the new session at the keyframe at or before 0 and states endOfStream.
fn demux_again(feed: &MediaSourceFeed) -> gneiss_pal::dsp::demux::Demuxer {
    feed.demuxer().unwrap_or_else(|| gneiss_pal::dsp::demux::Demuxer::from_frames(gneiss_pal::dsp::demux::Format::Mp4, Vec::new(), std::iter::empty(), None))
}

fn handle(synapse: &Synapse, sessions: &mut HashMap<String, Session>, msg: SMessage, hz: u32, with_audio: bool) {
    match msg {
        SMessage::PlayMedia { url, .. } => {
            if !sessions.contains_key(&url) {
                match open(synapse, &url, hz, with_audio) {
                    Some(s) => {
                        sessions.insert(url.clone(), s);
                    }
                    None => return,
                }
            }
            if let Some(s) = sessions.get_mut(&url) {
                s.player.play();
                s.playing = true;
            }
        }
        SMessage::MediaPoster { url } => {
            if !sessions.contains_key(&url) {
                if let Some(s) = open(synapse, &url, hz, with_audio) {
                    sessions.insert(url, s);
                }
            }
        }
        SMessage::MediaPause { url } => {
            if let Some(s) = sessions.get_mut(&url) {
                s.player.pause();
            }
        }
        SMessage::MediaResume { url } => {
            if let Some(s) = sessions.get_mut(&url) {
                s.player.play();
                s.playing = true;
            }
        }
        SMessage::MediaSeek { url, position_ns } => {
            if let Some(s) = sessions.get_mut(&url) {
                s.player.seek(position_ns as i64);
                s.ended = false;
            }
        }
        SMessage::MediaMute { url, muted } => {
            if let Some(s) = sessions.get_mut(&url) {
                s.player.set_muted(muted);
            }
        }
        // AETHERMEDIA (SR107): HTMLMediaElement.volume / playbackRate
        SMessage::MediaVolume { url, volume } => {
            if let Some(s) = sessions.get_mut(&url) {
                s.player.set_volume(volume);
            }
        }
        SMessage::MediaRate { url, rate } => {
            if let Some(s) = sessions.get_mut(&url) {
                if !s.player.set_rate(rate) {
                    log::warn!("[STRIA] :: {url}: playbackRate {rate} outside 0.25..=4; clamped to {}", s.player.rate());
                }
            }
        }
        SMessage::MediaStop { url } => {
            if let Some(s) = sessions.remove(&url) {
                let st = s.player.stats();
                synapse.fire(SMessage::MediaEnded { url, presented: st.presented, dropped: st.dropped });
            }
        }
        _ => {}
    }
}
