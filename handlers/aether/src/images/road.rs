// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10642): the one road a page's pictures come by. They are fetched and decoded beside the engine's
//! thread, a few at a time for each page, and the engine takes what is done at its next tick: so the page is shown first and
//! its pictures as they come. Stop, another page and the tab's end end the road: nothing queued begins, and what is being
//! fetched or decoded ends soon after.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use gneiss_pal::dsp::room::{Asker, until};

/// Pictures of one page fetched or decoded at a time.
const WORKERS: usize = 8;

type Bytes = Box<dyn FnOnce(&Asker) -> Result<Vec<u8>, String> + Send>;

struct Job {
    /// The absolute urls it is stored under.
    keys: Vec<String>,
    /// It is one of those the page was loaded with.
    page: bool,
    bytes: Bytes,
}

struct Road {
    engine: ThreadId,
    asker: Arc<Asker>,
    /// What waits, and the workers there are.
    work: Mutex<(VecDeque<Job>, usize)>,
    /// The page's own pictures not yet settled.
    owed: AtomicUsize,
}

/// This engine thread's road. Dropped (another page, or the thread's end), it is over.
struct Mine(Arc<Road>, Option<Instant>);

impl Mine {
    fn new() -> Mine {
        let engine = std::thread::current().id();
        Mine(Arc::new(Road { engine, asker: Default::default(), work: Default::default(), owed: AtomicUsize::new(0) }), None)
    }
}

impl Drop for Mine {
    fn drop(&mut self) {
        let _none_settles = super::LAZY_DONE.lock().unwrap_or_else(PoisonError::into_inner);
        self.0.asker.leave();
        self.0.work().0.clear();
    }
}

thread_local!(static ROAD: RefCell<Option<Mine>> = const { RefCell::new(None) });

impl Road {
    fn work(&self) -> MutexGuard<'_, (VecDeque<Job>, usize)> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settle(&self, job: Vec<String>, page: bool, img: Option<image::RgbaImage>) {
        let mut done = super::LAZY_DONE.lock().unwrap_or_else(PoisonError::into_inner);
        if self.asker.gone() {
            return; // the next page may ask for the same url
        }
        let mut img = img;
        let last = job.len().saturating_sub(1);
        for (i, k) in job.into_iter().enumerate() {
            done.push((self.engine, k, if i == last { img.take() } else { img.clone() }));
        }
        if page {
            self.owed.fetch_sub(1, Relaxed);
        }
    }

    fn worker(&self) {
        loop {
            let job = {
                let mut w = self.work();
                match w.0.pop_front() {
                    Some(j) if !self.asker.gone() => j,
                    _ => {
                        w.1 -= 1;
                        return;
                    }
                }
            };
            let Job { keys, page, bytes } = job;
            let name: String = keys.first().map_or("", |k| k).chars().take(48).collect();
            // A fault in a decoder is this picture's alone.
            let img = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let b = bytes(&self.asker).map_err(|e| format!("img-lazy-fetch-failed:{name}: {e}"))?;
                until(&self.asker, || super::decode_raster(&b).or_else(|| super::decode_svg(&b))).ok_or_else(|| format!("img-lazy-decode-failed:{name}"))
            }))
            .unwrap_or_else(|_| Err(format!("img-decode-panicked:{name}")));
            if let (Err(why), false) = (&img, self.asker.gone()) {
                crate::ledger::record_dom(why);
            }
            self.settle(keys, page, img.ok());
        }
    }
}

/// Fetch by `bytes` and decode one picture for this engine's page, under each of `keys`.
pub(super) fn ask(keys: Vec<String>, page: bool, bytes: Bytes) {
    let road = ROAD.with(|r| r.borrow_mut().get_or_insert_with(Mine::new).0.clone());
    if page {
        road.owed.fetch_add(1, Relaxed);
    }
    let mut w = road.work();
    w.0.push_back(Job { keys, page, bytes });
    if w.1 >= WORKERS {
        return;
    }
    w.1 += 1;
    let r = road.clone();
    if std::thread::Builder::new().name("aether-img".into()).spawn(move || r.worker()).is_err() {
        w.1 -= 1;
        if w.1 == 0 {
            // nobody will: each settles as an error
            let all: Vec<Job> = w.0.drain(..).collect();
            drop(w);
            all.into_iter().for_each(|j| road.settle(j.keys, j.page, None));
        }
    }
}

/// The road is over; the next picture asked for begins another.
pub(super) fn end() {
    ROAD.with(|r| r.take());
}

/// Whether pictures the page was loaded with are still to come.
pub fn loading() -> bool {
    ROAD.with(|r| r.borrow().as_ref().is_some_and(|m| m.0.owed.load(Relaxed) > 0))
}

/// Whether the engine takes now what is done: while more are to come, four times a second, since each time lays the page out.
pub(super) fn due() -> bool {
    ROAD.with(|r| {
        let mut r = r.borrow_mut();
        let Some(m) = r.as_mut() else { return true };
        if m.0.owed.load(Relaxed) > 0 && m.1.is_some_and(|t| t.elapsed() < Duration::from_millis(250)) {
            return false;
        }
        true
    })
}

/// It took some.
pub(super) fn taken() {
    ROAD.with(|r| {
        if let Some(m) = r.borrow_mut().as_mut() {
            m.1 = Some(Instant::now());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png() -> Vec<u8> {
        gneiss_pal::dsp::image::encode_rgba(2, 1, &[1, 2, 3, 255, 4, 5, 6, 255]).unwrap()
    }

    fn wait(f: impl Fn() -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn a_page_comes_first_and_its_pictures_as_they_are_done() {
        let base = "https://road.test/a";
        super::super::set_page(base, Vec::new());
        let (go, wait_for) = std::sync::mpsc::channel::<()>();
        super::super::ask_page(vec!["https://road.test/1.png".into(), "https://road.test/one".into()], Box::new(|_| Ok(png())));
        super::super::ask_page(vec!["https://road.test/2.png".into()], Box::new(move |_| wait_for.recv().map(|()| png()).map_err(|e| e.to_string())));
        assert!(super::super::pending("https://road.test/2.png") && loading());
        assert!(wait(|| super::super::take_lazy_loaded() > 0));
        assert!(super::super::has("https://road.test/1.png") && super::super::has("https://road.test/one") && loading());
        go.send(()).unwrap();
        assert!(wait(|| super::super::take_lazy_loaded() > 0));
        assert!(super::super::has("https://road.test/2.png") && !loading());
    }

    #[test]
    fn stop_and_leaving_end_what_waits_and_what_runs() {
        for leave in [false, true] {
            super::super::set_page("https://road.test/b", Vec::new());
            let ran = Arc::new(AtomicUsize::new(0));
            let ended = Arc::new(AtomicUsize::new(0));
            let url = |i: usize| format!("https://road.test/{leave}/{i}.png");
            for i in 0..WORKERS + 5 {
                let (ran, ended) = (ran.clone(), ended.clone());
                super::super::ask_page(vec![url(i)], Box::new(move |a: &Asker| {
                    ran.fetch_add(1, Relaxed);
                    while !a.gone() {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    ended.fetch_add(1, Relaxed);
                    Ok(png())
                }));
            }
            assert!(wait(|| ran.load(Relaxed) == WORKERS));
            if leave {
                super::super::set_page("https://road.test/c", Vec::new());
            } else {
                super::super::stop();
            }
            assert!(!loading());
            assert!(wait(|| ended.load(Relaxed) == WORKERS));
            std::thread::sleep(Duration::from_millis(50));
            assert_eq!(ran.load(Relaxed), WORKERS, "nothing queued began");
            // Stop settles each as an error, once; a page that was left owes nothing.
            assert_eq!(super::super::take_lazy_loaded(), if leave { 0 } else { WORKERS + 5 });
            assert!(!super::super::has(&url(0)) && !super::super::pending(&url(0)) && super::super::failed(&url(0)) == !leave);
        }
    }

    #[test]
    fn a_tab_that_closes_ends_its_road() {
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (begin, begun) = std::sync::mpsc::channel();
            ask(vec!["https://road.test/t.png".into()], true, Box::new(move |a: &Asker| {
                begin.send(()).map_err(|e| e.to_string())?;
                while !a.gone() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                tell.send(()).map_err(|e| e.to_string())?;
                Err("gone".into())
            }));
            begun.recv().unwrap();
        });
        told.recv_timeout(Duration::from_secs(10)).expect("its worker was told");
    }

    #[test]
    fn a_fault_is_one_pictures() {
        super::super::set_page("https://road.test/p", Vec::new());
        super::super::ask_page(vec!["https://road.test/x.png".into()], Box::new(|_| panic!("a fault, of this test's making")));
        super::super::ask_page(vec!["https://road.test/y.png".into()], Box::new(|_| Ok(png())));
        assert!(wait(|| { super::super::take_lazy_loaded(); !super::super::pending("https://road.test/x.png") && super::super::has("https://road.test/y.png") }));
        assert!(super::super::failed("https://road.test/x.png"));
    }
}
