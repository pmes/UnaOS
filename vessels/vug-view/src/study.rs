// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D), a host face — the study screen's WORKER (VUGSTUDYFACE, LEDGER SR1444). The screen is
//! vugface_core's (`vugface_core::study`): this file only runs the job it leaves OFF the controller task, so a solve
//! never freezes the face. One job at a time, on one std thread:
//!
//! * the thread runs `vugface_core::study::execute` (doc_core's watch / stop seam) and sends each `Progress` and the
//!   outcome back on a channel, waking the controller (`wake`: the window fires a `SurfaceResend`, so the controller's
//!   loop takes the channel on its next turn and paints one frame);
//! * the watch answers `!stop`, an `AtomicBool` the controller sets when the screen asks the stop (Escape, `x`);
//! * dropping the worker (the screen's job replaced, the window closed, the Viewer dropped) sets the stop and JOINS the
//!   thread: no solve is ever left running detached (MEASURE C7).
//!
//! THE MACHINE'S LIMITS are [`STUDY_LIMITS`], set here once and said in a refusal by doc_core's own words.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Instant;

use doc_core::{Limits, Progress};
use vugface_core::study::{Job, Outcome, execute};

/// The host's limits for a study (MEASURE C7: the caller's values, in one place): 5,000,000 elements, 2 GiB.
pub const STUDY_LIMITS: Limits = Limits::new(5_000_000, 2 << 30);

/// What the thread sends back.
pub enum Msg {
    Progress(Progress),
    Done(Outcome, f64),
}

/// A job running on its own thread.
pub struct Worker {
    pub job: Job,
    stop: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    rx: Receiver<Msg>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    /// Start `job` on a new thread; `wake` is called after every message (the window's controller wakes on it).
    pub fn start(job: Job, wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Worker {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        let (s, e, j) = (stop.clone(), ended.clone(), job.clone());
        let handle = std::thread::Builder::new()
            .name("vug-study".into())
            .spawn(move || {
                let t = Instant::now();
                let send = |m: Msg| {
                    let _ = tx.send(m);
                    if let Some(w) = &wake {
                        w();
                    }
                };
                let out = execute(&j, &mut |p| {
                    send(Msg::Progress(p.clone()));
                    !s.load(Ordering::Relaxed)
                });
                send(Msg::Done(out, t.elapsed().as_secs_f64()));
                e.store(true, Ordering::Release);
            })
            .expect("spawn the study thread");
        Worker { job, stop, ended, rx, handle: Some(handle) }
    }

    /// Ask the job to stop (its watch answers false from now on).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// The thread has returned from the job.
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    /// Every message waiting, in order (never blocks).
    pub fn poll(&mut self) -> Vec<Msg> {
        self.rx.try_iter().collect()
    }
}

impl Drop for Worker {
    /// The stop, then the join: nothing outlives the worker.
    fn drop(&mut self) {
        self.stop();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
