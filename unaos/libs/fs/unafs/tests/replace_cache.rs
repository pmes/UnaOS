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

//! UNAFSCONTRACT2 (LEDGER SR10246): every operation, every write index and every flush index, on a WRITE-THROUGH device
//! and on a WRITE-BACK-CACHE device (reads see the cache, a flush that answers Ok moves it to the medium, a cut drops
//! it). Faults: every write k in five modes; every flush f failing once, and failing from f on; every write k in
//! ErrBefore / ErrAfter with every later flush failing too. After each run the medium is taken WITHOUT the cache (the
//! power cut) and the answer is judged against its remount:
//! * the replace verbs, by THE answer rule (`common/replace_harness.rs` `judge`: Landed => new, NotLanded => old,
//!   Unknown only at or after a slot write and then resolved to the medium's side);
//! * the Result ops (create, write, set_attribute, rename, unlink, truncate; no versioning, so no drop commits), by the
//!   Result-op rule: `Ok` => the change is on the medium; `Err` with `standing()` Unknown and a cause that is not
//!   `MustRemount` => `doubt()` resolves to the medium's side; any other `Err` => the change is not on the medium and
//!   `commits` did not move.
//! Counts per answer and per device are printed (`[cache]` lines).

#[path = "common/replace_harness.rs"]
mod harness;
use harness::*;

#[derive(Clone, Copy, Debug)]
enum Fault {
    Write(u64, Mode),
    Flush(u64, bool),
    WriteThenFlushes(u64, Mode),
}

fn arm(d: &mut Dev, f: Fault, write_back: bool) {
    d.write_back = write_back;
    match f {
        Fault::Write(k, m) => d.fault = Some((k, m)),
        Fault::Flush(j, p) => d.flush_fault = Some((j, p)),
        Fault::WriteThenFlushes(k, m) => {
            d.fault = Some((k, m));
            d.fail_flushes_after_fault = true;
        }
    }
}

fn faults(writes: u64, flushes: u64) -> Vec<Fault> {
    let mut v = Vec::new();
    for k in 0..=writes {
        for m in MODES {
            v.push(Fault::Write(k, m));
        }
        for m in [Mode::ErrBefore, Mode::ErrAfter] {
            v.push(Fault::WriteThenFlushes(k, m));
        }
    }
    for j in 0..=flushes {
        v.push(Fault::Flush(j, false));
        v.push(Fault::Flush(j, true));
    }
    v
}

// ---------------------------------------------------------------- the replace verbs

fn replace_case(name: &str, old: Option<&[u8]>, new: &[u8], verb: Verb, path: Path, write_back: bool) -> Tally {
    let sc = scene(old);
    let clean = run_with(&sc, verb, path, new, |d| d.write_back = write_back);
    assert!(matches!(clean.ans, Ans::Landed(_)), "{name}: clean {:?}", clean.ans);
    // the flush count of a clean run on a fresh device
    let flushes = {
        let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
        fs.set_versioning(true);
        fs.test_device_mut().write_back = write_back;
        fs.test_device_mut().flushes = 0;
        let _ = apply(&mut fs, &sc, verb, path, new);
        fs.test_device_mut().flushes
    };
    let mut t = Tally::default();
    for f in faults(clean.writes, flushes) {
        let r = run_with(&sc, verb, path, new, |d| arm(d, f, write_back));
        let mut m = UnaFS::mount(r.medium.clone()).unwrap_or_else(|e| panic!("{name} {f:?}: remount {e:?}"));
        let side = match (m.resolve_path(DOC), verb) {
            (Ok(id), Verb::Fresh) => {
                if sc.old.as_ref().map(|(o, _)| *o) == Some(id) { Side::Old } else { Side::New }
            }
            (Ok(id), Verb::Data { .. }) => {
                let d = data_of(&mut m, id);
                if d == new {
                    Side::New
                } else {
                    assert!(d == sc.old.as_ref().unwrap().1.data, "{name} {f:?}: neither old nor new");
                    Side::Old
                }
            }
            (Err(_), _) => Side::Old,
        };
        assert!(m.fsck(false).unwrap().is_clean(), "{name} {f:?}: fsck");
        judge(&r, side, &mut t, &format!("{name} {path:?} wb={write_back} {f:?}"));
    }
    eprintln!("[cache] case={name} path={path:?} write_back={write_back} {}", t.line());
    t
}

fn replace_all(write_back: bool) -> Tally {
    let (b1, sv) = (pattern(20, BLK), pattern(21, 3 * BLK + 100));
    let e: Vec<u8> = Vec::new();
    let mut all = Tally::default();
    for path in [Path::Auto, Path::Split] {
        all.add(&replace_case("data 1blk->3blk", Some(&b1), &sv, Verb::Data { keep: true }, path, write_back));
        all.add(&replace_case("data 3blk->1blk nokeep", Some(&sv), &b1, Verb::Data { keep: false }, path, write_back));
        all.add(&replace_case("data empty->1blk", Some(&e), &b1, Verb::Data { keep: true }, path, write_back));
        all.add(&replace_case("fresh 1blk->3blk", Some(&b1), &sv, Verb::Fresh, path, write_back));
        all.add(&replace_case("fresh absent->1blk", None, &b1, Verb::Fresh, path, write_back));
    }
    all
}

#[test]
fn replace_verbs_write_through_every_write_and_flush() {
    let t = replace_all(false);
    eprintln!("[cache] replace write-through total {}", t.line());
    assert!(t.landed > 0 && t.not_landed > 0 && t.unknown > 0);
}

#[test]
fn replace_verbs_write_back_every_write_and_flush() {
    let t = replace_all(true);
    eprintln!("[cache] replace write-back total {}", t.line());
    assert!(t.landed > 0 && t.not_landed > 0 && t.unknown > 0);
}

// ---------------------------------------------------------------- the Result ops

type Op = fn(&mut UnaFS<Dev>, u64, u64) -> Result<(), FileSystemError>;

/// (name, the op, did its change reach this medium)
fn result_ops() -> Vec<(&'static str, Op, fn(&mut UnaFS<Dev>, u64) -> bool)> {
    vec![
        ("create_file", |fs, root, _| fs.create_file(root, "new.txt".into()).map(|_| ()), |m, _| m.resolve_path("/new.txt").is_ok()),
        ("write_data", |fs, _, id| fs.write_data(id, 0, &pattern(60, 2 * BLK)), |m, id| data_of(m, id).starts_with(&pattern(60, 2 * BLK))),
        ("set_attribute", |fs, _, id| fs.set_attribute(id, "mark".into(), s("set")), |m, id| m.get_attribute(id, "mark").ok().flatten().is_some()),
        ("rename", |fs, root, _| fs.rename(root, DOC, root, "moved.txt"), |m, _| m.resolve_path("/moved.txt").is_ok()),
        ("unlink", |fs, root, _| fs.unlink(root, DOC).map(|_| ()), |m, _| m.resolve_path("/doc.txt").is_err()),
        ("truncate_data", |fs, _, id| fs.truncate_data(id, 5), |m, id| m.read_inode(id).map(|i| i.size == 5).unwrap_or(false)),
    ]
}

/// One Result op over every write and flush fault. `staged = false`: the op under autocommit, judged by the Result-op
/// rule (SR10250: an `Err` with standing Unknown and a cause that is not `MustRemount` is "may or may not": no answer
/// carries its doubt). `staged = true`: the op with autocommit off, then `commit_answer` — the path whose answer carries
/// the doubt, which must resolve to the medium. Returns (runs, ok, err with a doubt or "maybe", err not landed).
fn result_case(name: &str, op: Op, landed: fn(&mut UnaFS<Dev>, u64) -> bool, write_back: bool, staged: bool) -> (u64, u64, u64, u64) {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let id = sc.old.as_ref().unwrap().0;
    let root = sc.root;
    let go = |f: Option<Fault>| {
        let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
        fs.test_device_mut().writes = 0;
        fs.test_device_mut().flushes = 0;
        fs.test_device_mut().write_back = write_back;
        if let Some(f) = f {
            arm(fs.test_device_mut(), f, write_back);
        }
        let c0 = fs.commit_stats().commits;
        let r: Result<(), CommitError> = if staged {
            fs.set_autocommit(false);
            match op(&mut fs, root, id) {
                Ok(()) => fs.commit_answer(),
                Err(cause) => Err(CommitError { cause, fate: CommitFate::NotLanded }),
            }
        } else {
            op(&mut fs, root, id).map_err(|cause| CommitError { cause, fate: CommitFate::Refused })
        };
        fs.set_autocommit(true);
        (fs, r, c0)
    };
    let (mut clean, r, _) = go(None);
    assert!(r.is_ok(), "{name}: clean {r:?}");
    let (writes, flushes) = (clean.test_device_mut().writes, clean.test_device_mut().flushes);
    let (mut ok, mut err_unknown, mut err_not, mut runs) = (0, 0, 0, 0);
    for f in faults(writes, flushes) {
        let (mut fs, r, c0) = go(Some(f));
        let medium = fs.test_device_mut().medium();
        let mut m = UnaFS::mount(medium.clone()).unwrap();
        let on = landed(&mut m, id);
        let what = format!("{name} wb={write_back} staged={staged} {f:?}: {r:?} standing {:?}", fs.standing());
        match r {
            Ok(()) => {
                assert!(on, "{what}: Ok and the change is not on the medium after the cut");
                ok += 1;
            }
            Err(CommitError { fate: CommitFate::Unknown(d), .. }) => {
                assert!(staged, "{what}: a Result op carries no doubt");
                let want = if on { Landing::Landed } else { Landing::NotLanded };
                assert_eq!(d.resolve(&mut medium.clone()), want, "{what}: the answer's doubt resolves against the medium");
                fs.test_device_mut().revive();
                assert_eq!(fs.resolve_doubt(&d), want, "{what}: through the instance's revived device (resolve_doubt)");
                err_unknown += 1;
            }
            Err(CommitError { cause, .. }) if !staged && fs.standing() == Standing::Unknown && !matches!(cause, FileSystemError::MustRemount) => {
                // the op's own commit is in doubt: "may or may not" (either side is true)
                err_unknown += 1;
            }
            Err(_) => {
                assert!(!on, "{what}: Err and the change IS on the medium");
                assert_eq!(fs.commit_stats().commits, c0, "{what}: commits moved for a change that did not land");
                err_not += 1;
            }
        }
        assert!(m.fsck(false).unwrap().is_clean(), "{what}: fsck");
        runs += 1;
    }
    eprintln!("[cache] op={name} write_back={write_back} staged={staged} runs={runs} Ok={ok} Err-Unknown={err_unknown} Err-not-landed={err_not}");
    (runs, ok, err_unknown, err_not)
}

#[test]
fn result_ops_write_through_and_write_back_every_write_and_flush() {
    let mut tot = [0u64; 4];
    for write_back in [false, true] {
        for staged in [false, true] {
            for (name, op, landed) in result_ops() {
                let (a, b, c, d) = result_case(name, op, landed, write_back, staged);
                tot[0] += a;
                tot[1] += b;
                tot[2] += c;
                tot[3] += d;
            }
        }
    }
    eprintln!("[cache] result ops total runs={} Ok={} Err-Unknown={} Err-not-landed={}", tot[0], tot[1], tot[2], tot[3]);
    assert!(tot[1] > 0 && tot[2] > 0 && tot[3] > 0);
}
