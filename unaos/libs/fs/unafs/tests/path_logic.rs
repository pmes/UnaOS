// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! B302 M3 — queries return paths. v6 inodes carry a parent pointer + name in
//! their meta trailer; `query` derives each hit's path in O(depth) inode reads;
//! `mkdir`/create/batch stamp it, `rename` restamps it (same transaction), fsck
//! checks it against the name tree and repair restamps it.

use std::collections::BTreeMap;
use unafs::inode::INODE_META_MAGIC;
use unafs::{AttributeValue, BLOCK_SIZE, BatchFile, BlockDevice, MemDevice, UnaFS};

fn fresh_fs() -> UnaFS<MemDevice> {
    let mut device = MemDevice::new();
    device.write_block(8191, &vec![0u8; BLOCK_SIZE as usize]).unwrap();
    UnaFS::format(device, 0).unwrap()
}

fn paths(fs: &mut UnaFS<MemDevice>, q: &str) -> Vec<String> {
    fs.query(q).unwrap().into_iter().map(|h| h.path).collect()
}

fn tag(fs: &mut UnaFS<MemDevice>, id: u64, v: &str) {
    fs.set_attribute(id, "tag".into(), AttributeValue::String(v.into())).unwrap();
}

#[test]
fn hits_carry_their_paths() {
    let mut fs = fresh_fs();
    let root = fs.superblock().root_inode;
    let a = fs.mkdir(root, "a".into()).unwrap();
    let b = fs.mkdir(a, "b".into()).unwrap();
    let c = fs.create_file(b, "c.txt".into()).unwrap();
    tag(&mut fs, c, "x");
    tag(&mut fs, a, "x");
    tag(&mut fs, root, "x");
    let bare = fs.create_inode(BTreeMap::new()).unwrap();
    tag(&mut fs, bare, "x");
    let hits = fs.query("tag == \"x\"").unwrap();
    let got: Vec<(u64, &str)> = hits.iter().map(|h| (h.inode_id, h.path.as_str())).collect();
    assert_eq!(got, vec![(root, "/"), (a, "/a"), (c, "/a/b/c.txt"), (bare, "")]);
    assert_eq!(fs.path_of(b).unwrap(), "/a/b");
    let st = fs.stat(c).unwrap();
    assert_eq!(st.parent, b);
    assert!(fs.fsck(false).unwrap().is_clean());
}

#[test]
fn rename_and_move_restamp_the_link() {
    let mut fs = fresh_fs();
    let root = fs.superblock().root_inode;
    let a = fs.mkdir(root, "a".into()).unwrap();
    let z = fs.mkdir(root, "z".into()).unwrap();
    let f = fs.create_file(a, "f".into()).unwrap();
    tag(&mut fs, f, "m");
    fs.rename(a, "f", a, "g").unwrap();
    assert_eq!(paths(&mut fs, "tag == \"m\""), vec!["/a/g"]);
    fs.rename(a, "g", z, "h").unwrap();
    assert_eq!(paths(&mut fs, "tag == \"m\""), vec!["/z/h"]);
    // Moving a directory moves every descendant's derived path with it.
    fs.rename(root, "z", a, "zz").unwrap();
    assert_eq!(paths(&mut fs, "tag == \"m\""), vec!["/a/zz/h"]);
    assert!(fs.fsck(false).unwrap().is_clean());
    // Remount: the links are durable.
    let dev = fs.test_device_mut().clone();
    drop(fs);
    let mut fs = UnaFS::mount(dev).unwrap();
    assert_eq!(paths(&mut fs, "tag == \"m\""), vec!["/a/zz/h"]);
}

#[test]
fn power_cut_mid_rename_keeps_the_old_link() {
    let mut fs = fresh_fs();
    let root = fs.superblock().root_inode;
    let f = fs.create_file(root, "old".into()).unwrap();
    tag(&mut fs, f, "p");
    fs.set_autocommit(false);
    fs.rename(root, "old", root, "new").unwrap();
    let torn = fs.test_device_mut().clone();
    drop(fs);
    let mut fs = UnaFS::mount(torn).unwrap();
    assert_eq!(paths(&mut fs, "tag == \"p\""), vec!["/old"]);
    assert!(fs.fsck(false).unwrap().is_clean());
}

#[test]
fn batch_long_names_and_deep_chains() {
    let mut fs = fresh_fs();
    let root = fs.superblock().root_inode;
    let d = fs.mkdir(root, "batch".into()).unwrap();
    let files: Vec<BatchFile> = (0..20)
        .map(|i| {
            let mut attributes = BTreeMap::new();
            attributes.insert("i".to_string(), AttributeValue::Int(i));
            BatchFile { name: format!("b{i:02}"), data: vec![], attributes }
        })
        .collect();
    fs.create_files_batch(d, files).unwrap();
    assert_eq!(paths(&mut fs, "i BETWEEN 3 AND 4"), vec!["/batch/b03", "/batch/b04"]);

    // A name longer than the trailer stores: the path asks the parent.
    let long = "n".repeat(300);
    let l = fs.create_file(d, long.clone()).unwrap();
    assert_eq!(fs.read_inode(l).unwrap().name, None);
    tag(&mut fs, l, "long");
    assert_eq!(paths(&mut fs, "tag == \"long\""), vec![format!("/batch/{long}")]);

    // 60 levels deep: O(depth) inode reads, no name-tree walk.
    let mut cur = root;
    let mut want = String::new();
    for i in 0..60 {
        cur = fs.mkdir(cur, format!("d{i}")).unwrap();
        want.push_str(&format!("/d{i}"));
    }
    tag(&mut fs, cur, "deep");
    assert_eq!(paths(&mut fs, "tag == \"deep\""), vec![want]);
    assert!(fs.fsck(false).unwrap().is_clean());
}

#[test]
fn fsck_detects_and_repairs_a_forged_parent_link() {
    let mut fs = fresh_fs();
    let root = fs.superblock().root_inode;
    let a = fs.mkdir(root, "a".into()).unwrap();
    let f = fs.create_file(a, "f".into()).unwrap();
    // Media corruption: rewrite the parent field of f's meta trailer IN
    // PLACE (no CoW — this is the disk lying, not the file system).
    let pb = fs.inode_block(f).unwrap();
    let mut block = vec![0u8; BLOCK_SIZE as usize];
    fs.test_device_mut().read_block(pb, &mut block).unwrap();
    let magic = INODE_META_MAGIC.to_le_bytes();
    let off = block.windows(8).position(|w| w == magic).expect("v6 trailer present");
    block[off + 8..off + 16].copy_from_slice(&root.to_le_bytes());
    fs.test_device_mut().write_block(pb, &block).unwrap();

    let r = fs.fsck(false).unwrap();
    assert_eq!(r.bad_parent_links, vec![f]);
    assert!(!r.is_clean());
    let r = fs.fsck(true).unwrap();
    assert_eq!(r.bad_parent_links, vec![f]);
    let r = fs.fsck(false).unwrap();
    assert!(r.is_clean(), "{r:?}");
    assert_eq!(fs.path_of(f).unwrap(), "/a/f");
}

/// DIRFIND (SR10886): a path's look for a name answers what the folder's listing has, for every name and for one that is not there.
#[test]
fn a_path_finds_what_the_listing_shows() {
    let mut fs = fresh_fs();
    let root = fs.superblock().root_inode;
    let d = fs.mkdir(root, "big".into()).unwrap();
    let files = (0..1500).map(|i| BatchFile { name: format!("0x{i:x}_h16_wLight.txt"), data: Vec::new(), attributes: BTreeMap::new() }).collect();
    fs.create_files_batch(d, files).unwrap();
    let sub = fs.mkdir(d, "z\u{e9}ro".into()).unwrap();
    fs.create_file(sub, "end".into()).unwrap();
    let all = fs.ls(d).unwrap();
    assert_eq!(all.len(), 1501);
    let t = std::time::Instant::now();
    for e in &all {
        assert_eq!(fs.resolve_path(&format!("/big/{}", e.name)).unwrap(), e.inode_id);
    }
    println!("{} looks in {} ms", all.len(), t.elapsed().as_millis());
    assert!(fs.resolve_path("/big/z\u{e9}ro/end").is_ok());
    for no in ["/big/0x0", "/big/0x0_h16_wLight.txt2", "/big/z\u{e9}ro/en", "/big/z\u{e9}ro/end/x", "/big/0x0_h16_wLight.txt/x"] {
        assert!(fs.resolve_path(no).is_err(), "{no}");
    }
}

/// Damage behind the wanted name is still damage: the folder is read whole, as its listing is.
#[test]
fn a_look_refuses_a_folder_its_listing_refuses() {
    let mut fs = fresh_fs();
    let root = fs.superblock().root_inode;
    let d = fs.mkdir(root, "d".into()).unwrap();
    fs.create_file(d, "first".into()).unwrap();
    fs.create_file(d, "last".into()).unwrap();
    let size = fs.read_inode(d).unwrap().size;
    let mut blob = fs.read_data(d, 0, size).unwrap();
    let kind = blob.len() - 4;
    blob[kind] = 9; // no such kind
    let at = fs.read_inode(d).unwrap().chunks[0].physical_block;
    blob.resize(unafs::storage::BLOCK_SIZE as usize, 0);
    unafs::storage::BlockDevice::write_block(fs.test_device_mut(), at, &blob).unwrap(); // the crate writes no bytes into a folder
    let listed = fs.ls(d).map(|_| ()).unwrap_err().to_string();
    assert_eq!(fs.resolve_path("/d/first").unwrap_err().to_string(), listed);
}

/// What `resolve_path` answered before DIRFIND: the whole folder decoded, its first entry of that name.
fn by_listing(fs: &mut UnaFS<MemDevice>, dir: u64, name: &str) -> Option<u64> {
    fs.ls(dir).unwrap().into_iter().find(|e| e.name == name).map(|e| e.inode_id)
}

/// Every name asked for answers as the listing does, the found and the not found; `all` is asked against ONE listing.
fn same_answers(fs: &mut UnaFS<MemDevice>, dir: u64, at: &str, all: &[String]) {
    let mut had = BTreeMap::new();
    for e in fs.ls(dir).unwrap() {
        had.entry(e.name).or_insert(e.inode_id);
    }
    for n in all {
        assert_eq!(fs.resolve_path(&format!("{at}/{n}")).ok(), had.get(n).copied(), "{n:?}");
    }
}

/// DIRFIND: 10,000 names, then the same folder with entries removed from its head, middle and end, and names put back.
/// (A UnaFS folder is a list, not a hash table: there is no collision to make.)
#[test]
fn ten_thousand_names_and_removed_ones_answer_as_the_listing() {
    let mut device = MemDevice::new();
    device.write_block(65535, &vec![0u8; BLOCK_SIZE as usize]).unwrap();
    let mut fs = UnaFS::format(device, 0).unwrap();
    let root = fs.superblock().root_inode;
    let d = fs.mkdir(root, "d".into()).unwrap();
    let names: Vec<String> = (0..10_000).map(|i| format!("n{i}")).collect();
    let files = names.iter().map(|n| BatchFile { name: n.clone(), data: Vec::new(), attributes: BTreeMap::new() }).collect();
    fs.create_files_batch(d, files).unwrap();
    assert_eq!(fs.ls(d).unwrap().len(), 10_000);
    let mut ask: Vec<String> = names.iter().step_by(37).cloned().collect();
    ask.extend(["n0", "n1", "n5000", "n9998", "n9999", "n10000", "n", "n00", "N0"].map(String::from));
    same_answers(&mut fs, d, "/d", &ask);
    for gone in ["n0", "n37", "n5000", "n9999"] {
        fs.unlink(d, gone).unwrap();
        assert!(fs.resolve_path(&format!("/d/{gone}")).is_err(), "{gone}");
    }
    same_answers(&mut fs, d, "/d", &ask);
    let back = fs.create_file(d, "n5000".into()).unwrap();
    fs.rename(d, "n1", d, "n0").unwrap();
    assert_eq!(fs.resolve_path("/d/n5000").unwrap(), back);
    same_answers(&mut fs, d, "/d", &ask);
}

/// DIRFIND: names that differ only in case or in Unicode form are different names, each its own file.
#[test]
fn case_and_unicode_form_answer_as_the_listing() {
    let mut fs = fresh_fs();
    let root = fs.superblock().root_inode;
    let d = fs.mkdir(root, "d".into()).unwrap();
    // e-acute in one code point and in two; Angstrom sign, A-ring, A + ring; "ss" and sharp s; a prefix; a space.
    let there = ["Name", "name", "NAME", "caf\u{e9}", "cafe\u{301}", "\u{212b}", "\u{c5}", "ss", "\u{df}", "nam", "name "];
    let mut ids = Vec::new();
    for n in there {
        ids.push(fs.create_file(d, n.into()).unwrap());
    }
    for (n, id) in there.iter().zip(&ids) {
        assert_eq!(fs.resolve_path(&format!("/d/{n}")).unwrap(), *id, "{n:?}");
        assert_eq!(by_listing(&mut fs, d, n), Some(*id), "{n:?}");
    }
    for n in ["nAme", "CAF\u{c9}", "cafe", "A\u{30a}", "SS", "na", " name", "."] {
        assert_eq!(fs.resolve_path(&format!("/d/{n}")).ok(), by_listing(&mut fs, d, n), "{n:?}");
        assert!(by_listing(&mut fs, d, n).is_none(), "{n:?}");
    }
}

/// DIRFIND: a damaged folder that holds one name twice answers its first entry, as the listing's `find` did.
#[test]
fn a_name_held_twice_answers_the_first() {
    let mut fs = fresh_fs();
    let root = fs.superblock().root_inode;
    let d = fs.mkdir(root, "d".into()).unwrap();
    let first = fs.create_file(d, "aa".into()).unwrap();
    fs.create_file(d, "ab".into()).unwrap();
    let size = fs.read_inode(d).unwrap().size;
    let mut blob = fs.read_data(d, 0, size).unwrap();
    let at = blob.windows(2).position(|w| w == b"ab").unwrap();
    blob[at + 1] = b'a';
    let at = fs.read_inode(d).unwrap().chunks[0].physical_block;
    blob.resize(unafs::storage::BLOCK_SIZE as usize, 0);
    unafs::storage::BlockDevice::write_block(fs.test_device_mut(), at, &blob).unwrap(); // the crate writes no bytes into a folder
    assert_eq!(fs.ls(d).unwrap().iter().filter(|e| e.name == "aa").count(), 2);
    assert_eq!(fs.resolve_path("/d/aa").unwrap(), first);
    assert_eq!(by_listing(&mut fs, d, "aa"), Some(first));
}
