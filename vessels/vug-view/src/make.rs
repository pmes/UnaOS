// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D), a host face — the make view's worker (MAKE-VERIFY, LEDGER SR1955). The view is vugface_core's
//! (`vugface_core::make`): this file only runs the check it leaves off the controller task, on one thread, in study.rs's shape: the share
//! done and the answer come back on a channel and the window is woken after each. A check nobody waits for is told to stop and collected
//! when it has ended, so that closing the view never waits for it (the part's meshing hears the stop too, BREP-MESH-STOP SR1991); dropping the worker joins the thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;

use vugface_core::make::{Job, execute};

/// What the thread sends back.
pub enum Msg {
    Progress(f64),
    Done(Result<Vec<doc_core::make::make_core::Checked>, doc_core::make::MakeFault>),
}

/// A check running on its own thread.
pub struct Worker {
    pub job: Job,
    stop: Arc<AtomicBool>,
    rx: Receiver<Msg>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(job: Job, wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Worker {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (s, j) = (stop.clone(), job.clone());
        let handle = std::thread::Builder::new()
            .name("vug-make".into())
            .spawn(move || {
                let send = |m: Msg| {
                    let _ = tx.send(m);
                    if let Some(w) = &wake {
                        w();
                    }
                };
                let mut told = -1.0;
                let out = execute(&j, &mut |f| {
                    // A frame for every fiftieth, not for every move.
                    if f - told >= 0.02 {
                        told = f;
                        send(Msg::Progress(f));
                    }
                    !s.load(Ordering::Relaxed)
                });
                send(Msg::Done(out));
            })
            .expect("spawn the make thread");
        Worker { job, stop, rx, handle: Some(handle) }
    }

    /// Every message waiting, in order (never blocks).
    pub fn poll(&mut self) -> Vec<Msg> {
        self.rx.try_iter().collect()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl crate::Viewer {
    /// After every input: a check nobody waits for is stopped, a running one's messages are handed to the view, a job it left starts.
    /// True when the frame changed.
    pub fn pump_make(&mut self) -> bool {
        let mut changed = false;
        if let Some(w) = self.maker.as_ref().filter(|w| !self.view.make.wants(&w.job)) {
            w.stop.store(true, Ordering::Relaxed);
        }
        if let Some(w) = &mut self.maker {
            for m in w.poll() {
                changed = true;
                match m {
                    Msg::Progress(f) => self.view.make.progress(f),
                    Msg::Done(out) => {
                        let job = w.job.clone();
                        self.view.make.finish(&job, out);
                        self.maker = None;
                        break;
                    }
                }
            }
        }
        if self.maker.is_none() {
            if let Some(job) = self.view.make.take_job() {
                self.maker = Some(Worker::start(job, self.wake.clone()));
                changed = true;
            }
        }
        changed
    }

    /// The headless road: the check the keys left, run on this thread to its end.
    pub fn run_make_here(&mut self) -> bool {
        self.maker = None;
        let Some(job) = self.view.make.take_job() else { return false };
        let out = execute(&job, &mut |_| true);
        self.view.make.finish(&job, out);
        true
    }
}
