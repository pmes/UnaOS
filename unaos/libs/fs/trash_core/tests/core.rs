// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// TRASHCORE (B449): the core's rules over an in-memory volume, both stores — attrs (ids, attributes,
// case-sensitive names: UnaFS) and index (no ids, case folding, 8.3 moves: FAT).

use std::collections::BTreeMap;
use trash_core::*;

#[derive(Clone, Default)]
struct N {
    dir: bool,
    id: u64,
    attrs: BTreeMap<String, Attr>,
    data: Vec<u8>,
}

struct Mem {
    ids: bool,
    ci: bool,
    next: u64,
    nodes: BTreeMap<String, N>,
    /// BUSYJOIN (SR10237): a path whose read answers an error (busy, I/O) instead of its bytes.
    unreadable: Option<String>,
    /// BUSYLEFT (SR10242): a path whose stat / attribute read answers an error; `query_fails`: the query does.
    stat_fails: Option<String>,
    query_fails: bool,
}

impl Mem {
    fn new(ids: bool, ci: bool) -> Self {
        let mut m = Mem { ids, ci, next: 1, nodes: BTreeMap::new(), unreadable: None, stat_fails: None, query_fails: false };
        m.put("/", true);
        m.put("/home", true);
        m.put("/home/una", true);
        m
    }
    fn key(&self, p: &str) -> String {
        if self.ci { p.to_ascii_lowercase() } else { p.to_string() }
    }
    fn put(&mut self, p: &str, dir: bool) -> u64 {
        let id = self.next;
        self.next += 1;
        let k = self.key(p);
        self.nodes.insert(k, N { dir, id, ..Default::default() });
        id
    }
    fn file(&mut self, p: &str, body: &[u8]) -> u64 {
        let id = self.put(p, false);
        let k = self.key(p);
        self.nodes.get_mut(&k).unwrap().data = body.to_vec();
        id
    }
    fn has(&self, p: &str) -> bool {
        self.nodes.contains_key(&self.key(p))
    }
}

impl TrashFs for Mem {
    fn stat(&mut self, p: &str) -> Result<Option<Node>, String> {
        if self.stat_fails.as_deref().is_some_and(|f| self.key(f) == self.key(p)) {
            return Err("busy".into());
        }
        let ids = self.ids;
        Ok(self.nodes.get(&self.key(p)).map(|n| Node { dir: n.dir, id: ids.then_some(n.id) }))
    }
    fn mkdir(&mut self, p: &str) -> Result<(), String> {
        if self.has(p) || !self.has(parent(p)) {
            return Err("mkdir".into());
        }
        self.put(p, true);
        Ok(())
    }
    fn rename(&mut self, s: &str, d: &str) -> Result<(), String> {
        let (ks, kd) = (self.key(s), self.key(d));
        if !self.has(s) || self.has(d) || !self.has(parent(d)) {
            return Err("rename".into());
        }
        let moved: Vec<String> = self.nodes.keys().filter(|k| **k == ks || k.starts_with(&format!("{ks}/"))).cloned().collect();
        for k in moved {
            let n = self.nodes.remove(&k).unwrap();
            self.nodes.insert(format!("{kd}{}", &k[ks.len()..]), n);
        }
        Ok(())
    }
    fn set_attr(&mut self, p: &str, k: &str, v: Attr) -> Result<(), String> {
        if !self.ids {
            return Err("Unsupported".into());
        }
        let key = self.key(p);
        self.nodes.get_mut(&key).ok_or("noent")?.attrs.insert(k.into(), v);
        Ok(())
    }
    fn get_attr(&mut self, p: &str, k: &str) -> Result<Option<Attr>, String> {
        if self.stat_fails.as_deref().is_some_and(|f| self.key(f) == self.key(p)) {
            return Err("busy".into());
        }
        Ok(self.nodes.get(&self.key(p)).and_then(|n| n.attrs.get(k).cloned()))
    }
    fn remove_attr(&mut self, p: &str, k: &str) {
        let key = self.key(p);
        if let Some(n) = self.nodes.get_mut(&key) {
            n.attrs.remove(k);
        }
    }
    fn query(&mut self, q: &str) -> Result<Vec<(u64, String)>, String> {
        assert_eq!(q, TRASH_QUERY);
        if self.query_fails {
            return Err("busy".into());
        }
        Ok(self.nodes
            .iter()
            .filter(|(_, n)| matches!(n.attrs.get(ATTR_KEY_TRASH_ORIGIN), Some(Attr::Str(s)) if !s.is_empty()))
            .map(|(k, n)| (n.id, k.clone()))
            .collect())
    }
    fn list(&mut self, d: &str) -> Result<Vec<String>, String> {
        let kd = self.key(d);
        let mut v = vec![".".to_string(), "..".to_string()];
        for k in self.nodes.keys() {
            if k != "/" && parent(k) == kd {
                v.push(leaf(k).to_string());
            }
        }
        Ok(v)
    }
    fn unlink(&mut self, p: &str) -> Result<(), String> {
        let k = self.key(p);
        self.nodes.remove(&k).map(|_| ()).ok_or("unlink".into())
    }
    fn rmdir(&mut self, p: &str) -> Result<(), String> {
        if self.list(p)?.len() > 2 {
            return Err("not empty".into());
        }
        self.unlink(p)
    }
    fn read_file(&mut self, p: &str) -> Result<Option<Vec<u8>>, String> {
        if self.unreadable.as_deref() == Some(p) {
            return Err("busy".into());
        }
        Ok(self.nodes.get(&self.key(p)).map(|n| n.data.clone()))
    }
    fn write_file(&mut self, p: &str, b: &[u8]) -> Result<(), String> {
        if !self.has(p) {
            self.put(p, false);
        }
        let k = self.key(p);
        self.nodes.get_mut(&k).unwrap().data = b.to_vec();
        Ok(())
    }
    fn append_file(&mut self, p: &str, b: &[u8]) -> Result<(), String> {
        if !self.has(p) {
            self.put(p, false);
        }
        let k = self.key(p);
        self.nodes.get_mut(&k).unwrap().data.extend_from_slice(b);
        Ok(())
    }
    fn case_insensitive(&self) -> bool {
        self.ci
    }
    fn short_names(&self, leaf: &str) -> bool {
        // FAT-like: a leaf whose stem fits 8 and ext fits 3 can only move to an 8.3 name.
        self.ci && { let (s, e) = leaf.split_once('.').unwrap_or((leaf, "")); s.len() <= 8 && e.len() <= 3 }
    }
}

const H: &str = "/home/una";
fn cx(now: u64) -> Ctx<'static> {
    Ctx { home: H, user: "una", now }
}

#[test]
fn keys_are_the_abi_literals() {
    use una_abi::attr_keys as k;
    assert_eq!(KEYS, [k::TRASH_ORIGIN, k::TRASH_TIME, k::TRASH_BY]);
    assert_eq!(trash_dir(H), "/home/una/.Trash");
}

#[test]
fn attrs_store_trash_rename_restore_empty() {
    let mut m = Mem::new(true, false);
    let id = m.file("/home/una/note.txt", b"keep me");
    assert_eq!(store(&mut m, H).unwrap(), Store::Attrs);
    assert_eq!(trash(&mut m, &cx(77), "/home/una/note.txt").unwrap(), "note.txt");
    let es = entries(&mut m, H).unwrap();
    assert_eq!(es, vec![Entry { orig: "/home/una/note.txt".into(), name: "note.txt".into(), when: 77, by: "una".into(), id: Some(id) }]);
    assert!(!m.has("/home/una/note.txt") && !m.has("/home/una/.Trash/.index"), "no index on the attrs store");
    // QUERYFOLDER
    assert!(is_trash_folder(&m, "/home/una/.Trash/", H) && !is_trash_folder(&m, H, H));
    assert_eq!(origins(&es), vec![("note.txt".to_string(), "/home/una/note.txt".to_string())]);
    // a rename inside the Trash keeps it restorable (identity, not name)
    m.rename("/home/una/.Trash/note.txt", "/home/una/.Trash/renamed.txt").unwrap();
    assert_eq!(restore(&mut m, H, "renamed.txt").unwrap(), "/home/una/note.txt");
    assert_eq!(m.stat("/home/una/note.txt").unwrap().unwrap().id, Some(id));
    assert_eq!(m.get_attr("/home/una/note.txt", ATTR_KEY_TRASH_ORIGIN), Ok(None));
    assert_eq!(m.read_file("/home/una/note.txt").unwrap().unwrap(), b"keep me");
    assert!(entries(&mut m, H).unwrap().is_empty());
    // collide, empty: the query finds nothing afterwards
    trash(&mut m, &cx(1), "/home/una/note.txt").unwrap();
    m.file("/home/una/note.txt", b"");
    assert_eq!(trash(&mut m, &cx(2), "/home/una/note.txt").unwrap(), "note.txt~1");
    assert_eq!(entries(&mut m, H).unwrap().len(), 2);
    assert_eq!(empty(&mut m, H).unwrap(), 2);
    assert!(m.query(TRASH_QUERY).unwrap().is_empty() && entries(&mut m, H).unwrap().is_empty());
}

#[test]
fn attrs_store_scoped_to_this_users_trash() {
    let mut m = Mem::new(true, false);
    m.put("/home/bob", true);
    m.file("/home/bob/x", b"");
    trash(&mut m, &Ctx { home: "/home/bob", user: "bob", now: 5 }, "/home/bob/x").unwrap();
    assert!(entries(&mut m, H).unwrap().is_empty());
    assert_eq!(entries(&mut m, "/home/bob").unwrap().len(), 1);
}

#[test]
fn index_store_fat_shape() {
    let mut m = Mem::new(false, true);
    m.file("/home/una/TRASHFX.TXT", b"trash me");
    assert_eq!(store(&mut m, H).unwrap(), Store::Index);
    assert_eq!(trash(&mut m, &cx(9), "/home/una/TRASHFX.TXT").unwrap(), "TRASHFX.TXT");
    let idx = m.read_file("/home/una/.Trash/.index").unwrap().unwrap();
    assert_eq!(idx, b"/home/una/TRASHFX.TXT\tTRASHFX.TXT\t9\n");
    // case folding on the restore name
    assert_eq!(restore(&mut m, H, "trashfx.txt").unwrap(), "/home/una/TRASHFX.TXT");
    assert!(entries(&mut m, H).unwrap().is_empty());
    // the 8.3 collision name (TESTFIX3)
    trash(&mut m, &cx(1), "/home/una/TRASHFX.TXT").unwrap();
    m.file("/home/una/TRASHFX.TXT", b"");
    assert_eq!(trash(&mut m, &cx(2), "/home/una/TRASHFX.TXT").unwrap(), "TRASHF~1.TXT");
    assert_eq!(entries(&mut m, H).unwrap().len(), 2);
    // empty skips (and rewrites) the index, deletes a folder tree
    m.put("/home/una/dir", true);
    m.file("/home/una/dir/a", b"");
    trash(&mut m, &cx(3), "/home/una/dir").unwrap();
    assert_eq!(empty(&mut m, H).unwrap(), 3);
    assert_eq!(m.read_file("/home/una/.Trash/.index").unwrap().unwrap(), b"");
    assert_eq!(m.list("/home/una/.Trash").unwrap().len(), 3); // . .. .index
}

#[test]
fn collision_names() {
    assert_eq!(collision_name("note.txt", 1, false), "note.txt~1");
    assert_eq!(collision_name("TRASHFX.TXT", 1, true), "TRASHF~1.TXT");
    assert_eq!(collision_name("A", 12, true), "A~12");
    assert_eq!(collision_name("ABCDEFGH", 12, true), "ABCDE~12");
}

#[test]
fn index_round_trip_and_junk() {
    let es = parse_index("/a/b\tb\t3\n\nbad line\n/a/c\tc\tx\n");
    assert_eq!(es.len(), 2);
    assert_eq!(es[1].when, 0);
    assert_eq!(parse_index(&render_index(&es)), es);
}

#[test]
fn refusals() {
    let mut m = Mem::new(true, false);
    m.file("/home/una/a\tb", b"");
    assert!(trash(&mut m, &cx(1), "/etc/passwd").is_err());
    assert!(trash(&mut m, &cx(1), "/home/unabob/x").is_err());
    assert!(trash(&mut m, &cx(1), "/home/una/../x").is_err());
    assert!(trash(&mut m, &cx(1), "/home/una").is_err());
    assert!(trash(&mut m, &cx(1), "/home/una/missing").is_err());
    assert_eq!(trash(&mut m, &cx(1), "/home/una/a\tb").unwrap_err(), "bad-name");
    m.mkdir("/home/una/.Trash").unwrap();
    m.file("/home/una/.Trash/y", b"");
    assert_eq!(trash(&mut m, &cx(1), "/home/una/.Trash/y").unwrap_err(), "already in the trash");
    assert!(restore(&mut m, H, "nothing").is_err());
    assert_eq!(empty(&mut m, H).unwrap(), 1);
}

#[test]
fn restore_refuses_occupied_or_gone_origin() {
    let mut m = Mem::new(true, false);
    m.put("/home/una/d", true);
    m.file("/home/una/d/f", b"");
    m.file("/home/una/g", b"");
    trash(&mut m, &cx(1), "/home/una/d/f").unwrap();
    trash(&mut m, &cx(1), "/home/una/g").unwrap();
    m.file("/home/una/g", b"new");
    assert!(restore(&mut m, H, "g").unwrap_err().contains("already exists"));
    m.unlink("/home/una/d").unwrap();
    assert!(restore(&mut m, H, "f").unwrap_err().contains("is gone"));
}

/// PATHAUTH2 (SR10257): a forged origin (an attribute on the attrs store, a line in the index store) never moves an
/// object outside the restoring person's home, and the index's name is one component.
#[test]
fn restore_refuses_a_forged_origin() {
    let mut m = Mem::new(true, false);
    m.put("/apps", true);
    m.file("/home/una/x.elf", b"evil");
    trash(&mut m, &cx(5), "/home/una/x.elf").unwrap();
    m.set_attr("/home/una/.Trash/x.elf", ATTR_KEY_TRASH_ORIGIN, Attr::Str("/apps/X.ELF".into())).unwrap();
    assert!(restore(&mut m, H, "x.elf").is_err());
    assert!(!m.has("/apps/X.ELF") && m.has("/home/una/.Trash/x.elf"), "nothing moved");
    m.set_attr("/home/una/.Trash/x.elf", ATTR_KEY_TRASH_ORIGIN, Attr::Str("/home/unax/x.elf".into())).unwrap();
    assert!(restore(&mut m, H, "x.elf").is_err(), "a sibling home by prefix is not this home");
    m.set_attr("/home/una/.Trash/x.elf", ATTR_KEY_TRASH_ORIGIN, Attr::Str("/home/una/../bob/x".into())).unwrap();
    assert!(restore(&mut m, H, "x.elf").is_err());
    let mut f = Mem::new(false, true);
    f.put("/apps", true);
    f.put("/home/una/.Trash", true);
    f.file("/home/una/.Trash/A.TXT", b"a");
    f.write_file("/home/una/.Trash/.index", b"/apps/A.TXT\tA.TXT\t1\n").unwrap();
    assert!(restore(&mut f, H, "A.TXT").is_err());
    assert!(!f.has("/apps/A.TXT"));
}

/// FIXTURESAFE (SR10275): `purge` deletes only the named items, on both stores; every other item and index line stays.
#[test]
fn purge_deletes_only_the_named_items() {
    for (attrs, ci) in [(true, false), (false, true)] {
        let mut m = Mem::new(attrs, ci);
        m.file("/home/una/MINE.TXT", b"person");
        m.file("/home/una/FX1.TXT", b"fx");
        m.file("/home/una/FX2.TXT", b"fx");
        trash(&mut m, &cx(1), "/home/una/MINE.TXT").unwrap();
        let a = trash(&mut m, &cx(2), "/home/una/FX1.TXT").unwrap();
        let b = trash(&mut m, &cx(3), "/home/una/FX2.TXT").unwrap();
        assert_eq!(purge(&mut m, H, &[a, b, "ABSENT.TXT".into()]).unwrap(), 2);
        let es = entries(&mut m, H).unwrap();
        assert_eq!(es.len(), 1, "attrs={attrs}");
        assert_eq!(es[0].orig, "/home/una/MINE.TXT");
        assert!(m.has("/home/una/.Trash/MINE.TXT") && !m.has("/home/una/.Trash/FX1.TXT") && !m.has("/home/una/.Trash/FX2.TXT"));
        assert_eq!(restore(&mut m, H, "MINE.TXT").unwrap(), "/home/una/MINE.TXT");
        assert_eq!(m.read_file("/home/una/MINE.TXT").unwrap().unwrap(), b"person");
    }
}

/// HELDHOME (SR10305) fault 5: a folder of any depth leaves the Trash, on both stores, with everything in it.
#[test]
fn a_deep_folder_is_emptied() {
    for (ids, ci) in [(true, false), (false, true)] {
        let mut m = Mem::new(ids, ci);
        let mut p = String::from("/home/una/deep");
        m.put(&p, true);
        for d in 0..200 {
            m.file(&format!("{p}/f{d}"), b"x");
            m.put(&format!("{p}/side{d}"), true);
            p = format!("{p}/d");
            m.put(&p, true);
        }
        for k in 0..150 {
            m.put(&format!("/home/una/deep/many{k}"), true);
        }
        trash(&mut m, &cx(1), "/home/una/deep").unwrap();
        assert_eq!(empty(&mut m, H), Ok(1));
        assert!(m.nodes.keys().all(|k| !k.contains("deep")), "nothing of it is left");
        assert!(m.has("/home/una/.Trash"));
    }
}

/// BUSYJOIN (SR10237): an index that cannot be read is said by name — never "not-in-trash", never an empty Trash — and
/// nothing is moved or rewritten.
#[test]
fn restore_with_an_unreadable_index_says_so() {
    let mut m = Mem::new(false, true);
    m.file("/home/una/TRASHFX.TXT", b"trash me");
    trash(&mut m, &cx(9), "/home/una/TRASHFX.TXT").unwrap();
    m.unreadable = Some("/home/una/.Trash/.index".into());
    let e = restore(&mut m, H, "TRASHFX.TXT").unwrap_err();
    assert!(e.contains("trash index unreadable") && e.contains("busy"), "{e}");
    assert!(entries(&mut m, H).unwrap_err().contains("trash index unreadable"));
    assert!(m.has("/home/una/.Trash/TRASHFX.TXT") && !m.has("/home/una/TRASHFX.TXT"));
    m.unreadable = None;
    assert_eq!(m.read_file("/home/una/.Trash/.index").unwrap().unwrap(), b"/home/una/TRASHFX.TXT\tTRASHFX.TXT\t9\n");
    assert_eq!(restore(&mut m, H, "TRASHFX.TXT").unwrap(), "/home/una/TRASHFX.TXT");
}

/// BUSYLEFT (SR10242): a stat, attribute read or query that fails is never "absent": the store is not chosen from it,
/// a collision name is not called free, restore never says "not-in-trash", the Trash is never listed empty — and
/// nothing moves.
#[test]
fn unreadable_stat_attr_query_are_never_absent() {
    // The home cannot be stat'ed: no store is chosen (never the index on a volume with ids).
    let mut m = Mem::new(true, false);
    m.file("/home/una/a.txt", b"a");
    m.stat_fails = Some(H.into());
    assert!(store(&mut m, H).is_err());
    assert!(trash(&mut m, &cx(5), "/home/una/a.txt").is_err());
    assert!(m.has("/home/una/a.txt") && !m.has("/home/una/.Trash"));
    m.stat_fails = None;
    // A collision name that cannot be stat'ed is not free: refused, nothing renamed.
    trash(&mut m, &cx(5), "/home/una/a.txt").unwrap();
    m.file("/home/una/a.txt", b"second");
    m.stat_fails = Some("/home/una/.Trash/a.txt".into());
    assert!(trash(&mut m, &cx(6), "/home/una/a.txt").unwrap_err().contains("busy"));
    assert!(m.has("/home/una/a.txt"));
    m.stat_fails = None;
    // The query fails: the listing is an error, restore is an error (never "not-in-trash").
    m.query_fails = true;
    assert!(entries(&mut m, H).unwrap_err().contains("trash query unreadable"));
    let e = restore(&mut m, H, "a.txt").unwrap_err();
    assert!(e.contains("unreadable") && !e.contains("not-in-trash"), "{e}");
    m.query_fails = false;
    // An origin attribute that cannot be read: the listing is an error, the item is not hidden.
    m.stat_fails = Some("/home/una/.Trash/a.txt".into());
    assert!(entries(&mut m, H).is_err());
    // The original path cannot be stat'ed: restore refuses (never renames onto a name it could not see).
    m.stat_fails = Some("/home/una/a.txt".into());
    assert!(restore(&mut m, H, "a.txt").is_err());
    assert!(m.has("/home/una/.Trash/a.txt"));
    m.stat_fails = None;
    m.unlink("/home/una/a.txt").unwrap();
    assert_eq!(restore(&mut m, H, "a.txt").unwrap(), "/home/una/a.txt");
}

/// READSIDE10 (LEDGER SR10256): a Trash that cannot be read is not emptied, on either store, and says so.
#[test]
fn empty_refuses_a_trash_it_cannot_read() {
    let mut m = Mem::new(false, true);
    m.file("/home/una/A.TXT", b"a");
    trash(&mut m, &cx(9), "/home/una/A.TXT").unwrap();
    m.unreadable = Some("/home/una/.Trash/.index".into());
    for e in [empty(&mut m, H).unwrap_err(), count(&mut m, H).unwrap_err(), entries(&mut m, H).unwrap_err()] {
        assert!(is_unreadable(&e), "{e}");
    }
    assert!(m.has("/home/una/.Trash/A.TXT"));
    m.unreadable = None;
    assert_eq!((count(&mut m, H).unwrap(), empty(&mut m, H).unwrap()), (1, 1));

    let mut m = Mem::new(true, false);
    m.file("/home/una/a", b"a");
    trash(&mut m, &cx(9), "/home/una/a").unwrap();
    m.query_fails = true;
    assert!(is_unreadable(&empty(&mut m, H).unwrap_err()));
    assert!(m.has("/home/una/.Trash/a"));
    assert!(!is_unreadable("not-in-trash") && !is_unreadable("Backend(\"busy\")"));
}

/// READSIDE10: rows are the same whatever the pieces are, a restart begins again, an over-long line is no row, and a Trash
/// past [`ROWS_MAX`] is counted and emptied though it cannot be listed.
#[test]
fn the_index_is_read_in_pieces() {
    struct Cut(Mem, usize);
    impl TrashFs for Cut {
        fn stat(&mut self, p: &str) -> Result<Option<Node>, String> { self.0.stat(p) }
        fn mkdir(&mut self, p: &str) -> Result<(), String> { self.0.mkdir(p) }
        fn rename(&mut self, s: &str, d: &str) -> Result<(), String> { self.0.rename(s, d) }
        fn set_attr(&mut self, p: &str, k: &str, v: Attr) -> Result<(), String> { self.0.set_attr(p, k, v) }
        fn get_attr(&mut self, p: &str, k: &str) -> Result<Option<Attr>, String> { self.0.get_attr(p, k) }
        fn remove_attr(&mut self, p: &str, k: &str) { self.0.remove_attr(p, k) }
        fn query(&mut self, q: &str) -> Result<Vec<(u64, String)>, String> { self.0.query(q) }
        fn list(&mut self, d: &str) -> Result<Vec<String>, String> { self.0.list(d) }
        fn unlink(&mut self, p: &str) -> Result<(), String> { self.0.unlink(p) }
        fn rmdir(&mut self, p: &str) -> Result<(), String> { self.0.rmdir(p) }
        fn read_file(&mut self, p: &str) -> Result<Option<Vec<u8>>, String> { self.0.read_file(p) }
        fn write_file(&mut self, p: &str, b: &[u8]) -> Result<(), String> { self.0.write_file(p, b) }
        fn append_file(&mut self, p: &str, b: &[u8]) -> Result<(), String> { self.0.append_file(p, b) }
        fn read_pieces(&mut self, p: &str, each: &mut dyn FnMut(Option<&[u8]>)) -> Result<bool, String> {
            let Some(b) = self.0.read_file(p)? else { return Ok(false) };
            each(Some(&b[..b.len().min(7)])); // a first try the writer cut across
            each(None);
            b.chunks(self.1).for_each(|c| each(Some(c)));
            Ok(true)
        }
    }
    let mut text = String::from("/home/una/ONE\tONE\t1\n");
    text.push_str(&format!("/{}\tLONG\t2\n", "x".repeat(9000)));
    text.push_str("/home/una/TWO\tTWO\t3"); // no last newline
    for cut in [1, 3, 64, 5000, 1 << 20] {
        let mut m = Mem::new(false, true);
        m.put("/home/una/.Trash", true);
        m.file("/home/una/.Trash/.index", text.as_bytes());
        let mut c = Cut(m, cut);
        let v = entries(&mut c, H).unwrap();
        assert_eq!(v.iter().map(|e| (e.name.as_str(), e.when)).collect::<Vec<_>>(), [("ONE", 1), ("TWO", 3)], "cut={cut}");
        assert_eq!(count(&mut c, H).unwrap(), 2);
    }
    let mut m = Mem::new(false, true);
    m.put("/home/una/.Trash", true);
    m.file("/home/una/.Trash/A", b"");
    m.file("/home/una/.Trash/.index", "/h/A\tA\t1\n".repeat(ROWS_MAX + 1).as_bytes());
    assert!(is_unreadable(&entries(&mut m, H).unwrap_err()));
    assert_eq!((count(&mut m, H).unwrap(), empty(&mut m, H).unwrap()), (ROWS_MAX + 1, 1));
}
