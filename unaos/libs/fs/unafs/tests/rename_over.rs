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

//! UNLINKRING-SAVE (SR10262): a file renamed over another inherits its history. Before `rename_over` the swap was
//! `unlink` + `rename`, two commits, and the unlink released every version ([`the_old_swap_loses_the_history`] keeps that).

#[path = "common/replace_harness.rs"]
#[allow(dead_code)]
mod harness;
use harness::*;

use unafs::fs::FileSystemError;
use unafs::{Replaced, RoomPermit, UnaFS};

const TMP: &str = "doc.txt.new";

/// The scene's volume (doc.txt holds `old` and has one version) with the finished temp beside it; flattened.
fn laid(old: &[u8], new: &[u8]) -> (Scene, std::sync::Arc<Vec<u8>>) {
    let sc = scene(Some(old));
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    let t = fs.create_file(sc.root, TMP.into()).unwrap();
    fs.write_data(t, 0, new).unwrap();
    let base = fs.test_device_mut().flatten();
    (sc, base)
}

fn open(base: &std::sync::Arc<Vec<u8>>) -> UnaFS<Dev> {
    let mut fs = UnaFS::mount(Dev::over(base.clone(), VOL)).unwrap();
    fs.set_versioning(true);
    fs
}

fn clean<D: unafs::BlockDevice>(fs: &mut UnaFS<D>, what: &str) {
    let rep = fs.fsck(false).unwrap();
    assert!(rep.is_clean(), "{what}: fsck: {rep:?}");
}

#[test]
fn the_old_swap_loses_the_history() {
    let (sc, base) = laid(&pattern(5, BLK), &pattern(6, BLK));
    let mut fs = open(&base);
    fs.unlink(sc.root, DOC).unwrap();
    fs.rename(sc.root, TMP, sc.root, DOC).unwrap();
    let id = fs.resolve_path(DOC).unwrap();
    assert_eq!(fs.versions(id).unwrap().len(), 0, "the control: unlink + rename keeps nothing");
}

#[test]
fn the_ring_is_carried_and_the_replaced_contents_are_the_newest_version() {
    for keep in [true, false] {
        for cross in [false, true] {
            let what = format!("keep={keep} cross={cross}");
            let (old, new) = (pattern(5, 2 * BLK + 9), pattern(6, 3 * BLK));
            let (sc, base) = laid(&old, &new);
            let (old_id, before) = sc.old.clone().unwrap();
            let mut fs = open(&base);
            let from = if cross { fs.resolve_path("/dir").unwrap() } else { sc.root };
            if cross {
                fs.rename(sc.root, TMP, from, DOC).unwrap(); // the same leaf in another directory
            }
            let leaf = if cross { DOC } else { TMP };
            let id = fs.resolve_path(if cross { "/dir/doc.txt" } else { TMP }).unwrap();
            assert!(matches!(fs.rename_over(from, leaf, sc.root, DOC, keep, &[]), Replaced::Landed(i) if i == id), "{what}");
            let mut fs = UnaFS::mount(medium_of(&fs)).unwrap();
            assert_eq!(fs.resolve_path(DOC).unwrap(), id, "{what}");
            assert!(!fs.ls(from).unwrap().iter().any(|e| e.name == leaf && e.inode_id == id && from != sc.root), "{what}: the old name is gone");
            assert!(fs.resolve_path(TMP).is_err(), "{what}");
            assert!(matches!(fs.read_inode(old_id), Err(FileSystemError::NotFound)), "{what}: the replaced inode is released");
            let v = view(&mut fs, id);
            assert!(v.data == new, "{what}");
            let skip = keep as usize;
            assert_eq!(v.versions.len(), before.versions.len() + skip, "{what}");
            if keep {
                assert!(v.versions[0].2 == old, "{what}: the newest version is the replaced contents");
            }
            assert_eq!(&v.versions[skip..], &before.versions[..], "{what}: the ring, numbers included");
            clean(&mut fs, &what);
        }
    }
}

#[test]
fn a_plain_rename_when_the_name_is_free_and_the_refusals_change_nothing() {
    let (sc, base) = laid(&pattern(5, BLK), &pattern(6, BLK));
    let mut fs = open(&base);
    let g = fs.root_generation();
    let no = |r: Replaced<u64>| match r {
        Replaced::NotLanded { cause, .. } => format!("{cause:?}"),
        o => panic!("{o:?}"),
    };
    assert_eq!(no(fs.rename_over(sc.root, "none", sc.root, DOC, true, &[])), "NotFound");
    assert_eq!(no(fs.rename_over(sc.root, TMP, sc.root, "dir", true, &[])), "IsADirectory");
    assert_eq!(no(fs.rename_over(sc.root, "dir", sc.root, DOC, true, &[])), "NotADirectory");
    let doc = fs.resolve_path(DOC).unwrap();
    assert!(matches!(fs.rename_over(sc.root, DOC, sc.root, DOC, true, &[]), Replaced::Landed(i) if i == doc));
    assert_eq!(fs.root_generation(), g, "nothing was committed");
    assert_eq!(view(&mut fs, doc), sc.old.clone().unwrap().1);
    assert!(matches!(fs.rename_over(sc.root, DOC, sc.root, DOC, true, &[("owner".into(), Some(s("alice")))]), Replaced::Landed(i) if i == doc));
    assert_eq!(fs.get_attribute(doc, "owner").unwrap(), Some(s("alice")), "onto its own name: the rows are applied");
    assert_eq!(fs.versions(doc).unwrap().len(), 1);
    let t = fs.resolve_path(TMP).unwrap();
    assert!(matches!(fs.rename_over(sc.root, TMP, sc.root, "free.txt", true, &[]), Replaced::Landed(i) if i == t));
    assert_eq!(fs.resolve_path("/free.txt").unwrap(), t);
    assert!(fs.versions(t).unwrap().is_empty());
    assert!(matches!(fs.rename_over_room(sc.root, "none", sc.root, DOC, &[]), Err(FileSystemError::NotFound)));
    assert!(matches!(fs.rename_over_room(t, TMP, sc.root, DOC, &[]), Err(FileSystemError::NotADirectory)));
    assert!(fs.rename_over_room(sc.root, "free.txt", sc.root, "again.txt", &[]).unwrap() > 0);
    clean(&mut fs, "free name");
}

#[test]
fn the_cap_holds_and_two_rings_become_one() {
    let sc = scene(None);
    let mut fs = open(&sc.base);
    let a = fs.create_file(sc.root, "a".into()).unwrap();
    let b = fs.create_file(sc.root, "b".into()).unwrap();
    // Interleaved saves: b's versions 1..=6, a's 1..=5, numbered across the volume.
    for i in 0..7u8 {
        fs.write_data(b, 0, &pattern(100 + i, BLK)).unwrap();
        if i < 6 {
            fs.write_data(a, 0, &pattern(50 + i, BLK)).unwrap();
        }
    }
    let (va, vb) = (view(&mut fs, a), view(&mut fs, b));
    assert_eq!((va.versions.len(), vb.versions.len()), (5, 6));
    let dropped0 = fs.commit_stats().versions_dropped;
    assert!(matches!(fs.rename_over(sc.root, "a", sc.root, "b", true, &[]), Replaced::Landed(i) if i == a));
    let now = view(&mut fs, a);
    assert!(now.data == va.data);
    assert_eq!(now.versions.len(), 8, "the ring's own cap");
    assert_eq!(fs.commit_stats().versions_dropped - dropped0, 4, "5 + 6 + 1 less 8, counted");
    assert!(now.versions[0].2 == vb.data, "the replaced contents are the newest");
    let mut all: Vec<_> = va.versions.iter().chain(vb.versions.iter()).cloned().collect();
    all.sort_by(|x, y| y.0.cmp(&x.0));
    assert_eq!(&now.versions[1..], &all[..7], "the newest of both rings, newest first");
    clean(&mut fs, "merged");
}

/// The three steps of a rename onto a file that a program has open, uncommitted: the old file goes to `/dir/held`.
fn over_open(fs: &mut UnaFS<Dev>, root: u64, old: u64, new: u64) {
    let dir = fs.resolve_path("/dir").unwrap();
    fs.rename(root, DOC, dir, "held").unwrap();
    fs.rename(root, TMP, root, DOC).unwrap();
    fs.versions_hand_over(old, new).unwrap();
}

#[test]
fn an_open_file_lives_on_and_its_versions_go_with_the_name() {
    let (old, new) = (pattern(5, 2 * BLK + 9), pattern(6, 3 * BLK));
    let (sc, base) = laid(&old, &new);
    let (old_id, before) = sc.old.clone().unwrap();
    let mut fs = open(&base);
    let id = fs.resolve_path(TMP).unwrap();
    fs.set_autocommit(false);
    over_open(&mut fs, sc.root, old_id, id);
    fs.commit().unwrap();
    fs.set_autocommit(true);
    let kept = |fs: &mut UnaFS<Dev>, what: &str| {
        assert_eq!(fs.resolve_path(DOC).unwrap(), id, "{what}");
        let v = view(fs, id);
        assert!(v.data == new, "{what}: the name has the new contents");
        assert_eq!(v.versions.len(), before.versions.len() + 1, "{what}");
        assert!(v.versions[0].2 == old, "{what}: the replaced contents are the newest version");
        assert_eq!(&v.versions[1..], &before.versions[..], "{what}: and the older ones follow");
        clean(fs, what);
    };
    kept(&mut fs, "renamed");
    assert!(view(&mut fs, old_id).data == old, "the open file reads as before");
    assert_eq!(fs.versions(old_id).unwrap().len(), 0, "its ring went with the name");
    fs.set_versioning(false);
    fs.write_data(old_id, 0, &pattern(9, BLK)).unwrap();
    kept(&mut fs, "written through the open file");
    let dir = fs.resolve_path("/dir").unwrap();
    fs.unlink(dir, "held").unwrap();
    kept(&mut fs, "closed");
    assert!(matches!(fs.versions_hand_over(id, id), Err(FileSystemError::NotFound)));
    assert!(matches!(fs.versions_hand_over(dir, id), Err(FileSystemError::NotFound)));
    kept(&mut fs, "refused");
    let base = fs.test_device_mut().flatten();
    kept(&mut open(&base), "mounted again");
}

#[test]
fn an_open_file_without_its_commit_leaves_everything_as_it_was() {
    let (old, new) = (pattern(5, 2 * BLK + 9), pattern(6, 3 * BLK));
    let (sc, base) = laid(&old, &new);
    let (old_id, before) = sc.old.clone().unwrap();
    let mut fs = open(&base);
    let id = fs.resolve_path(TMP).unwrap();
    fs.set_autocommit(false);
    over_open(&mut fs, sc.root, old_id, id);
    let cut = fs.test_device_mut().flatten(); // the power goes before the commit
    let mut fs = open(&cut);
    assert_eq!((fs.resolve_path(DOC).unwrap(), fs.resolve_path(TMP).unwrap()), (old_id, id));
    let v = view(&mut fs, old_id);
    assert!(v.data == old && v.versions == before.versions);
    assert!(view(&mut fs, id).data == new);
    clean(&mut fs, "cut");
}

/// Every write of the clean run fails in every way (cuts and torn writes included), auto and split drivers: the medium
/// holds both files as they were, or the new file with the whole history. Nothing else.
#[test]
fn a_cut_at_every_write_leaves_the_old_pair_or_the_new_file_with_its_history_and_rows() {
    let (old, new) = (pattern(5, 2 * BLK + 9), pattern(6, BLK + 1));
    let (sc, base) = laid(&old, &new);
    let (old_id, before) = sc.old.clone().unwrap();
    let base = {
        let mut fs = UnaFS::mount(Dev::over(base, VOL)).unwrap();
        let t = fs.resolve_path(TMP).unwrap();
        fs.set_attribute(t, "owner".into(), s("bob")).unwrap();
        fs.set_attribute(t, "grants:carol".into(), s("r")).unwrap();
        fs.test_device_mut().flatten()
    };
    let long = "k".repeat(300); // a row that spills
    let rows = [("owner".into(), Some(s("alice"))), ("grants:carol".into(), None), ("grants:dave".into(), Some(s("r"))), ("grants:none".into(), None), ("note".into(), Some(s(&long)))];
    let access = |m: &mut UnaFS<Dev>, id: u64| {
        let i = m.read_inode(id).unwrap();
        let note = m.get_attribute(id, "note").unwrap();
        (i.attributes.get("owner").cloned(), i.attributes.keys().filter(|k| k.starts_with("grants:")).cloned().collect::<Vec<_>>(), note)
    };
    for split in [false, true] {
        let go = |fault: Option<(u64, Mode)>| {
            let mut fs = open(&base);
            fs.test_device_mut().writes = 0;
            fs.test_device_mut().fault = fault;
            let r = if split {
                split_drive(&mut fs, |fs| fs.rename_over(sc.root, TMP, sc.root, DOC, true, &rows))
            } else {
                fs.rename_over(sc.root, TMP, sc.root, DOC, true, &rows)
            };
            let landed = match r {
                Replaced::Landed(_) => Some(true),
                Replaced::NotLanded { .. } => Some(false),
                _ => None,
            };
            (landed, fs.test_device_mut().writes, medium_of(&fs))
        };
        let (landed, n, _) = go(None);
        assert_eq!(landed, Some(true));
        let (mut olds, mut news) = (0, 0);
        for mode in MODES {
            for k in 0..=n {
                let what = format!("split={split} k={k} {mode:?}");
                let (landed, _, medium) = go(Some((k, mode)));
                let mut m = UnaFS::mount(medium).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                let id = m.resolve_path(DOC).unwrap_or_else(|_| panic!("{what}: the name is absent"));
                let v = view(&mut m, id);
                if id == old_id {
                    assert_ne!(landed, Some(true), "{what}: answered landed, is not");
                    assert!(v == before, "{what}: the old file is not as it was");
                    let t = m.resolve_path(TMP).unwrap();
                    assert!(view(&mut m, t).data == new, "{what}: the temp is not as it was");
                    assert_eq!(access(&mut m, t), (Some(s("bob")), vec!["grants:carol".to_string()], None), "{what}: relabelled and not moved");
                    olds += 1;
                } else {
                    assert_ne!(landed, Some(false), "{what}: answered not landed, is");
                    assert!(v.data == new, "{what}");
                    assert_eq!(v.versions.len(), before.versions.len() + 1, "{what}: a file without its history");
                    assert!(v.versions[0].2 == old && v.versions[1..] == before.versions[..], "{what}");
                    assert!(m.resolve_path(TMP).is_err(), "{what}");
                    assert_eq!(access(&mut m, id), (Some(s("alice")), vec!["grants:dave".to_string()], Some(s(&long))), "{what}: moved without its rows");
                    news += 1;
                }
                clean(&mut m, &what);
            }
        }
        eprintln!("[rename_over] split={split} writes={n} old={olds} new={news}");
        assert!(olds > 0 && news > 0);
    }
}

/// A volume whose metadata reserve is spent: refused with both files whole; with a person's yes the listed version makes
/// the room; and with data room gone but the reserve there, it lands with no permit.
#[test]
fn a_full_volume_refuses_with_the_old_file_whole() {
    let sc = scene(Some(&pattern(5, BLK)));
    let mut fs = open(&sc.base);
    let big = fs.create_file(sc.root, "big".into()).unwrap();
    fs.write_data(big, 0, &pattern(7, 900 * BLK)).unwrap();
    fs.write_data(big, 0, &pattern(8, 900 * BLK)).unwrap(); // the version a person can give up
    let yes = (big, fs.versions(big).unwrap()[0].seq);
    let t = fs.create_file(sc.root, TMP.into()).unwrap();
    fs.write_data(t, 0, &pattern(6, BLK)).unwrap();
    // Data until data is refused, then spilled attributes (metadata, which may spend the reserve) until they are.
    fs.set_versioning(false);
    let fill = fs.create_file(sc.root, "fill".into()).unwrap();
    for step in [512, 64, 8, 1] {
        loop {
            let at = fs.read_inode(fill).unwrap().size;
            if fs.write_data(fill, at, &pattern(9, step * BLK)).is_err() {
                break;
            }
        }
    }
    fs.set_versioning(true);
    let at_data_full = medium_of(&fs);
    let mut n = 0;
    for step in [64, 8, 1] {
        loop {
            n += 1;
            if fs.set_attribute(fill, format!("k{n}"), s(&"x".repeat(step * BLK))).is_err() {
                break;
            }
        }
    }
    let (doc, tmp) = (fs.resolve_path(DOC).unwrap(), fs.resolve_path(TMP).unwrap());
    let (d0, t0) = (view(&mut fs, doc), view(&mut fs, tmp));
    let mut hit = false;
    let r = fs.rename_over(sc.root, TMP, sc.root, DOC, true, &[]);
    if let Replaced::NotLanded { cause: FileSystemError::NoSpace, .. } = r {
        hit = true;
    }
    assert!(hit, "the volume is full to the last metadata block: {r:?}");
    let mut m = UnaFS::mount(medium_of(&fs)).unwrap();
    for fs in [&mut fs, &mut m] {
        assert_eq!((fs.resolve_path(DOC).unwrap(), fs.resolve_path(TMP).unwrap()), (doc, tmp));
        assert!(view(fs, doc) == d0 && view(fs, tmp) == t0, "both files as they were");
        assert_eq!(fs.versions(big).unwrap().len(), 1, "no version was removed");
    }
    let need = fs.rename_over_room(sc.root, TMP, sc.root, DOC, &[]).unwrap();
    assert!(need > fs.free_blocks(), "the room query names more than there is: {need}");
    let frees = fs.permit_frees(&RoomPermit::versions([yes])).unwrap().data_free_change;
    assert!(need <= fs.free_blocks() + frees, "a list that frees the difference is enough");
    let r = fs.with_room_permit(RoomPermit::versions([yes]), |fs| fs.rename_over(sc.root, TMP, sc.root, DOC, true, &[])).unwrap();
    assert!(matches!(r, Replaced::Landed(i) if i == tmp), "{r:?}");
    assert_eq!(fs.last_permitted(), &[yes]);
    assert_eq!(view(&mut fs, tmp).versions.len(), d0.versions.len() + 1);
    clean(&mut fs, "permit");

    let mut fs = UnaFS::mount(at_data_full).unwrap();
    fs.set_versioning(true);
    assert!(matches!(fs.rename_over(sc.root, TMP, sc.root, DOC, true, &[]), Replaced::Landed(_)), "the reserve carries a rename");
}
