// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-CARD-MEDIA (LEDGER SR1922; R144 "something pop up to give user context"): the host's reading of what a film or a sound says of itself, for
//! the card that is open. What it says is thumb_core's (`about`), the words are usage_core's; this is the thread, the file and the time.
//!
//! It has a thread of its own, so a slow disk or a broken file holds up neither the window nor any picture: the card is there at once and says what the file
//! says when that is in. One file has [`LIMIT`] and thumb_core's `Caps::about_bytes`; one that wants more says nothing. The file is opened as
//! every other is ([`open_regular`]).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gneiss_pal::dsp::file_at;
use thumb_core::{Caps, Kind};
use usage_core::About;

use crate::thumbs::{metered, open_regular};

/// The most one file's reading may spend, its processor time and its waits on the disk.
pub const LIMIT: Duration = Duration::from_secs(1);
/// The cards of a process that wait at once; an older one's place is taken, and it asks again.
const MOST: usize = 4;
/// What nobody came for is as old as this at most: the file may be another by then.
const KEPT: Duration = Duration::from_secs(2);

type Asked = (u64, PathBuf, Kind);

#[derive(Default)]
struct State {
    asked: VecDeque<Asked>,
    now: Option<Asked>,
    said: VecDeque<(Asked, Instant, About)>,
    stop: bool,
}

pub(crate) struct Teller {
    sh: Arc<(Mutex<State>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl Teller {
    pub fn new(caps: Caps) -> Teller {
        let sh: Arc<(Mutex<State>, Condvar)> = Arc::default();
        let s2 = sh.clone();
        let thread = std::thread::Builder::new().name("matrix-about".into()).spawn(move || work(&s2, &caps)).expect("the thread for a card's words");
        Teller { sh, thread: Some(thread) }
    }

    /// What `file` says of itself, once: asked again later, it is read again. None: not yet.
    pub fn ask(&self, client: u64, file: PathBuf, kind: Kind) -> Option<About> {
        let mut g = self.sh.0.lock().unwrap();
        let it = (client, file, kind);
        g.said.retain(|s| s.1.elapsed() < KEPT);
        if let Some(i) = g.said.iter().position(|s| s.0 == it) {
            return g.said.remove(i).map(|s| s.2);
        }
        if g.now.as_ref() != Some(&it) && !g.asked.contains(&it) {
            if g.asked.len() == MOST {
                g.asked.pop_front();
            }
            g.asked.push_back(it);
            self.sh.1.notify_one();
        }
        None
    }

    /// Something `client` asked for is not read yet, or was not yet come for.
    pub fn waits(&self, client: u64) -> bool {
        let g = self.sh.0.lock().unwrap();
        g.asked.iter().chain(&g.now).any(|a| a.0 == client) || g.said.iter().any(|s| s.0.0 == client && s.1.elapsed() < KEPT)
    }
}

impl Drop for Teller {
    fn drop(&mut self) {
        self.sh.0.lock().unwrap().stop = true;
        self.sh.1.notify_one();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn work(sh: &(Mutex<State>, Condvar), caps: &Caps) {
    let mut g = sh.0.lock().unwrap();
    while !g.stop {
        let Some(it) = g.asked.pop_front() else {
            g = sh.1.wait(g).unwrap();
            continue;
        };
        g.now = Some(it.clone());
        drop(g);
        let is = read(&it, caps);
        g = sh.0.lock().unwrap();
        g.now = None;
        if g.said.len() == 2 * MOST {
            g.said.pop_front();
        }
        g.said.push_back((it, Instant::now(), is));
    }
}

fn read((_, file, kind): &Asked, caps: &Caps) -> About {
    let Some(src) = open_regular(file).ok().and_then(|(f, _)| file_at::from_file(f).ok()) else { return About::default() };
    let flag = Arc::new(AtomicBool::new(false));
    let a = thumb_core::about::about(*kind, metered(src, flag.clone(), LIMIT), caps, &flag);
    About { picture: a.picture, sound: a.sound, rate: a.rate, channels: a.channels, title: a.title }
}
