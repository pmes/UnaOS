// SPDX-License-Identifier: LGPL-3.0-or-later
//! AMBERTHUMBS (LEDGER SR1483): the memory-only cache. Its cap holds; the oldest goes first; the card's item never goes;
//! a file edited in place is a new key (a new picture, the old one gone); a path the rescan dropped is forgotten (C6); a
//! refusal is kept at a small fixed cost.

use thumb_core::cache::NOTHING_BYTES;
use thumb_core::{Cache, Key, Rgba, Thumb, Why};

fn key(p: &str, len: u64, t: i128) -> Key {
    Key { path: p.into(), len, mtime_ns: t, change: 0 }
}
fn still(n: usize) -> Thumb {
    Thumb::Still { pic: Rgba { w: n as u32, h: 1, rgba: vec![1; n * 4] }, length_ns: None }
}

#[test]
fn amberthumbs_cache_cap_holds_oldest_first() {
    let mut c = Cache::new(10_000);
    for i in 0..10 {
        c.put(key(&format!("/p{i}"), 1, 1), still(500)); // 2000 B each
    }
    assert!(c.used() <= c.cap());
    assert_eq!(c.len(), 5);
    assert!(c.get(&key("/p0", 1, 1)).is_none());
    assert!(c.get(&key("/p9", 1, 1)).is_some());
    // Used last is kept: touch p5, add one, p6 goes.
    assert!(c.get(&key("/p5", 1, 1)).is_some());
    c.put(key("/new", 1, 1), still(500));
    assert!(c.get(&key("/p5", 1, 1)).is_some());
    assert!(c.get(&key("/p6", 1, 1)).is_none());
}

#[test]
fn amberthumbs_cache_never_evicts_the_pinned_item() {
    let mut c = Cache::new(4_000);
    c.put(key("/card", 1, 1), still(500));
    c.pin(Some(key("/card", 1, 1)));
    for i in 0..20 {
        c.put(key(&format!("/cell{i}"), 1, 1), still(250));
    }
    assert!(c.get(&key("/card", 1, 1)).is_some());
    assert!(c.used() <= c.cap());
    // An answer larger than the whole cap is not kept (and evicts nothing).
    let before = c.len();
    c.put(key("/giant", 1, 1), still(2000));
    assert_eq!(c.len(), before);
    assert!(c.get(&key("/giant", 1, 1)).is_none());
}

#[test]
fn amberthumbs_cache_edited_file_is_a_new_picture() {
    let mut c = Cache::new(100_000);
    c.put(key("/a.jpg", 100, 5), still(10));
    // Edited in place: a new length or time is a different key, and the old answer for the path is gone.
    assert!(c.get(&key("/a.jpg", 100, 6)).is_none());
    c.put(key("/a.jpg", 100, 6), still(20));
    assert_eq!(c.len(), 1);
    assert!(c.get(&key("/a.jpg", 100, 5)).is_none());
    assert!(matches!(c.get(&key("/a.jpg", 100, 6)), Some(Thumb::Still { pic, .. }) if pic.w == 20));
}

#[test]
fn amberthumbs_cache_forgets_what_the_rescan_dropped() {
    let mut c = Cache::new(100_000);
    c.put(key("/kept", 1, 1), still(10));
    c.put(key("/deleted", 1, 1), still(10));
    c.retain(|p| p != "/deleted");
    assert!(c.get(&key("/deleted", 1, 1)).is_none());
    assert!(c.get(&key("/kept", 1, 1)).is_some());
    c.forget("/kept");
    assert!(c.is_empty());
    assert_eq!(c.used(), 0);
}

#[test]
fn amberthumbs_cache_keeps_a_refusal_cheaply() {
    let mut c = Cache::new(NOTHING_BYTES * 3);
    for i in 0..5 {
        c.put(key(&format!("/r{i}"), 1, 1), Thumb::Nothing(Why::Unreadable));
    }
    assert_eq!(c.len(), 3);
    assert_eq!(c.used(), NOTHING_BYTES * 3);
    assert_eq!(c.get(&key("/r4", 1, 1)), Some(&Thumb::Nothing(Why::Unreadable)));
}
