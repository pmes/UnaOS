// SPDX-License-Identifier: LGPL-3.0-or-later
//! AMBERTHUMBS (LEDGER SR1483) and THUMB-STORE-TRAIT (SR1787): the memory-only store. Its cap holds; the oldest goes
//! first; the card's item never goes; a file edited in place is a new key (a new picture, the old one gone); a renamed
//! one is not; another class or an older rule is a miss; a file the rescan dropped is forgotten (C6); a refusal is kept at
//! a small fixed cost.

use thumb_core::cache::NOTHING_BYTES;
use thumb_core::store::RULE;
use thumb_core::{Cache, Caps, Class, Identity, Rgba, Store, Thumb, Why};

/// File `n` as it was at `t`.
fn file(n: u64, t: i128) -> Identity {
    Identity { volume: 1, object: n, len: 1, mtime_ns: t, change: 0 }
}
fn card() -> Class {
    Caps::HOST.class()
}
fn still(n: usize) -> Thumb {
    Thumb::Still { pic: Rgba { w: n as u32, h: 1, rgba: vec![1; n * 4] }, length_ns: None, of: Some((n as u32 * 10, 10)) }
}

#[test]
fn amberthumbs_cache_cap_holds_oldest_first() {
    let mut c = Cache::new(10_000);
    for i in 0..10 {
        c.put(&file(i, 1), card(), still(500)); // 2000 B each
    }
    assert!(c.used().0 <= c.cap());
    assert_eq!(c.len(), 5);
    assert!(c.get(&file(0, 1), card()).is_none());
    assert!(c.get(&file(9, 1), card()).is_some());
    // Used last is kept: touch 5, add one, 6 goes.
    assert!(c.get(&file(5, 1), card()).is_some());
    c.put(&file(10, 1), card(), still(500));
    assert!(c.get(&file(5, 1), card()).is_some());
    assert!(c.get(&file(6, 1), card()).is_none());
}

#[test]
fn amberthumbs_cache_never_evicts_the_pinned_item() {
    let mut c = Cache::new(4_000);
    c.put(&file(99, 1), card(), still(500));
    c.pin(Some((file(99, 1), card())));
    for i in 0..20 {
        c.put(&file(i, 1), card(), still(250));
    }
    assert!(c.get(&file(99, 1), card()).is_some());
    assert!(c.used().0 <= c.cap());
    // An answer larger than the whole cap is not kept (and evicts nothing).
    let before = c.len();
    c.put(&file(100, 1), card(), still(2000));
    assert_eq!(c.len(), before);
    assert!(c.get(&file(100, 1), card()).is_none());
}

#[test]
fn amberthumbs_cache_edited_file_is_a_new_picture() {
    let mut c = Cache::new(100_000);
    let was = Identity { len: 100, ..file(7, 5) };
    c.put(&was, card(), still(10));
    // Edited in place: any one of the four moved is another file's contents, whatever its path is.
    for now in [Identity { len: 101, ..was }, Identity { mtime_ns: 6, ..was }, Identity { change: 1, ..was }, Identity { volume: 2, ..was }] {
        assert!(c.get(&now, card()).is_none(), "{now:?}");
    }
    let now = Identity { mtime_ns: 6, ..was };
    c.put(&now, card(), still(20));
    assert_eq!(c.len(), 1, "and the old answer for the file is gone");
    assert!(c.get(&was, card()).is_none());
    assert!(matches!(c.get(&now, card()), Some(Thumb::Still { pic, .. }) if pic.w == 20));
}

/// A volume as UnaFS will be: a path names a file, a file has a number, its contents have another that moves when they do.
#[test]
fn thumbstore_the_contents_are_the_key_and_the_path_is_not() {
    let mut names = std::collections::BTreeMap::from([("/a.jpg", (7u64, 40i128))]);
    let id = |names: &std::collections::BTreeMap<&str, (u64, i128)>, p: &str| names.get(p).map(|f| Identity { change: f.1, ..file(f.0, 0) }).unwrap();
    let mut c: Box<dyn Store> = Box::new(Cache::new(100_000));
    c.put(&id(&names, "/a.jpg"), card(), still(10));
    // Renamed: the same file with the same contents. A hit.
    let f = names.remove("/a.jpg").unwrap();
    names.insert("/trip/b.jpg", f);
    assert_eq!(c.get(&id(&names, "/trip/b.jpg"), card()), Some(still(10)));
    // The same path, its contents changed. A miss.
    names.insert("/trip/b.jpg", (7, 41));
    assert_eq!(c.get(&id(&names, "/trip/b.jpg"), card()), None);
    // The same path, another file put there. A miss.
    names.insert("/trip/b.jpg", (8, 40));
    assert_eq!(c.get(&id(&names, "/trip/b.jpg"), card()), None);
}

#[test]
fn thumbstore_another_class_or_an_older_rule_is_a_miss() {
    let mut c = Cache::new(100_000);
    let (now, large) = (card(), Caps { box_w: 320, box_h: 240, ..Caps::HOST }.class());
    assert_eq!((now.box_w, now.box_h, now.rule), (160, 120, RULE));
    let old = Class { rule: RULE - 1, ..now };
    // HEIF-STREAM-COLOUR (LEDGER SR1834) shows some photos otherwise: what was made under rule 2 is made again.
    assert_eq!((RULE, old.rule), (3, 2));
    c.put(&file(1, 1), old, still(10));
    assert!(c.get(&file(1, 1), now).is_none(), "made by an older rule");
    c.put(&file(1, 1), now, still(20));
    assert!(c.get(&file(1, 1), large).is_none(), "made for another box");
    c.put(&file(1, 1), large, still(30));
    assert_eq!((c.get(&file(1, 1), now), c.get(&file(1, 1), large)), (Some(still(20)), Some(still(30))), "side by side");
    c.forget(&file(1, 1));
    assert!(c.is_empty() && !c.holds(&file(1, 1)));
}

#[test]
fn amberthumbs_cache_forgets_what_the_rescan_dropped() {
    let mut c = Cache::new(100_000);
    c.put(&file(1, 1), card(), still(10));
    c.put(&file(2, 1), card(), still(10));
    c.forget(&file(2, 1));
    assert!(c.get(&file(2, 1), card()).is_none());
    assert!(c.get(&file(1, 1), card()).is_some());
    c.forget(&file(1, 1));
    assert!(c.is_empty());
    assert_eq!(c.used().0, 0);
}

#[test]
fn amberthumbs_cache_keeps_a_refusal_cheaply() {
    let mut c = Cache::new(NOTHING_BYTES * 3);
    for i in 0..5 {
        c.put(&file(i, 1), card(), Thumb::Nothing(Why::Unreadable));
    }
    assert_eq!(c.len(), 3);
    assert_eq!(c.used().0, NOTHING_BYTES * 3);
    assert_eq!(c.get(&file(4, 1), card()), Some(Thumb::Nothing(Why::Unreadable)));
}
