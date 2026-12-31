// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A Linux task that waits with a lock held is not ended where it stands, for it has a place in the table of who waits (`parktab.rs`). There is one
//! for each of them, also when the heap has nothing: that is seen to before the task is made (SR11152).

use super::proctests::{by, thread};
use super::*;
use drivers::{block::park_keeps, parktab};

/// The heap has nothing for one more block of places (`true`), or has.
fn dry(yes: bool) { SIZE.store(if yes { parktab::BLOCK * size_of::<parktab::Slot>() + 8 } else { usize::MAX }, SeqCst) }
/// Others take every place they can get, and the heap has no more.
fn others_take_all() -> usize {
    dry(true);
    (1_000_000u64..).take_while(|t| parktab::take(*t).is_some()).count()
}

tests! {
    /// `fd::lk` yields to who has the lock. The task is kept over that.
    t01_who_waits_for_a_lock_is_kept {
        boot(1024);
        static M: crate::sync::Mutex<u32> = crate::sync::Mutex::new(7);
        static SEEN: AtomicU64 = AtomicU64::new(0);
        fn holder_goes_on() {
            SEEN.fetch_add(1 + park_keeps(sched::current_id().unwrap()) as u64, SeqCst);
            crate::sync::release_task(9);
        }
        let p = new("p");
        let u = thread(&p);
        others_take_all();
        for (k, t) in [task(&p), u].into_iter().enumerate() {
            set_current(Some(Task { id: 9, ..task(&p) }));
            std::mem::forget(M.lock());
            *sched::YIELD.lock().unwrap() = Some(holder_goes_on);
            assert_eq!(by(t, || *fd::lk(&M)), 7);
            assert_eq!(SEEN.swap(0, SeqCst), 2, "{k}: it can be ended with its process's lock held");
            assert!(parktab::of(t.id).is_none(), "{k}: its place is not free again");
        }
        set_current(None);
        dry(false);
    }

    /// The places are for all of them at once, and one more task than there are places for is not made.
    t02_no_more_tasks_than_places {
        boot(1024);
        let shell = new("shell");
        let all: Vec<_> = (0..100).map(|_| fork(&shell, "job").unwrap()).collect();
        let n = others_take_all();
        assert!(n >= 32, "{n}: the others have none");
        let held: Vec<_> = all.iter().map(|p| { set_current(Some(task(p))); let k = fs::diskwait::kept(); assert!(park_keeps(p.pid as u64), "no place for {}", p.pid); k }).collect();
        set_current(None);
        drop(held);
        // No block more (a list of 320 programs would be as large: there are fewer): the programs are, in time, and not one is there without a place.
        let more: Vec<_> = (0..190).map_while(|_| fork(&shell, "more")).collect();
        println!("   {} more programs with no block more", more.len());
        assert!(more.len() < 190);
        let ps = proc::snapshot();
        let held: Vec<_> = ps.iter().map(|p| { set_current(Some(task(p))); let k = fs::diskwait::kept(); assert!(park_keeps(p.pid as u64), "no place for {}", p.pid); k }).collect();
        set_current(None);
        drop(held);
        dry(false);
        assert!(fork(&shell, "again").is_some(), "the heap has room again");
    }

    /// A place is for the time of a wait only: a task that has waited can be ended as before.
    t03_a_place_is_no_mark {
        boot(1024);
        let p = new("p");
        let t = task(&p);
        by(t, || { let k = fs::diskwait::kept(); assert!(park_keeps(t.id)); drop(k); assert!(!park_keeps(t.id)) });
        p.end(None);
        others(); others();
        assert!(p.freed.load(SeqCst));
    }
}
