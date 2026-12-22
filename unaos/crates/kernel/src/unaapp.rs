//! CHARTER: Tabula — shared-core edit_core (the centre pane) and Midden — shared-core midden_core (the console); the Una vessel's ring-3 face, MIDDENTWIN shape
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! UNAMETAL (LEDGER SR90, R104) — `tests una`: the ring-3 IDE, driven and read back.
//!
//! `APPS/UNA.ELF` (crates/user-una) is the Una IDE's UnaOS-native face: one window split three ways — a file tree,
//! an editor over edit_core, a console that is MIDDEN.ELF's loop over midden_core. This fixture is `middenapp.rs`'s
//! shape: find the image on the volume, run the production validator (`arch::syscall::launch_plan`, the arch's
//! loader check — ARMTESTS A109) in the ELF-window model, check the windowed app note (`midden_core::app_note_flags`), SPAWN it the way
//! `bg` does (`spawn_user_image_bg`), wait for `:: UNA: start`, then drive it the way the input router does —
//! events into its ring by owner (`arch::syscall::launch_push`, the owner the arch's `owner_of_launch`):
//!
//!   1. a KEY_UP of `3` with no press before it — exactly what the HID decoder delivers for Ctrl+3 (the press of a
//!      Ctrl+digit is suppressed, its release is not; see user-una's FOCUS note): the console takes the focus
//!      (the program starts with the editor focused, so a line that reaches the console proves the chord);
//!   2. `help⏎` as KEY_DOWNs, waited on the console's `:: UNA: plan=` line;
//!   3. Ctrl+Q (KEY_DOWN 0x11): the program quits with its packed EXIT STATUS, read back through `bg_poll`.
//!
//! UNAMETAL2 (LEDGER SR98) — SAVE and HIGHLIGHT. On a UnaFS root the fixture first lays [`FIX_PATH`] = [`FIX_SRC`]
//! with KERNEL authority (no owner row: a public object the program may write as `anon` or as the session user),
//! spawns the program with argv `[UNA.ELF, FIX_PATH]` (it opens argv[1]'s file, a Rust source, so syntax_core lexes
//! it), waits on `:: UNA: open path=`, types [`FIX_EDIT`] into the editor (focused at start), Ctrl+S (0x13) — the
//! default kernel's `SYS_PATH_WRITE`, the caller's principal under the write ACL — and waits on `:: UNA: save
//! path=`; then legs 1–3. After the exit the file is read back and must be [`FIX_SAVED`] byte-exact. The status
//! carries SAVED (the last Ctrl+S answered rc=0) and HIGHLIGHT (the document's syntax_core span count, cap 15; the
//! fixture text lexes to 7). An informational ACL leg asks `path_write_as` to write `/apps/UNAPROBE.TXT` as `anon`
//! (ROOTACL's `system` tree): `acl=refused` expected; it is not in PASS. On a FAT root the save leg is `saved=skip`
//! (a FAT volume is written by its mounting principal only) and the program starts with no argument.
//!
//! PASS = the loader takes the image in the ELF model with the windowed note, the program starts, reports three
//! panes, its window, ONE console line planned whose kind is Say and verb `help`, and more console rows than the
//! core's ring-3 `help` text alone (so the help drew in the console pane); and, on a UnaFS root, saved=1, the bytes
//! on the volume are the edited text, and highlight > 0. The single-producer note is middenapp.rs's: do not type
//! into the new window during `tests una` on the bench.
//!
//! UNAIDE2 (LEDGER SR111) — THE IDE DRIVES, on a UnaFS root, after the save leg and before legs 1–3; each is a group
//! of events into the ring and ONE watched wire line whose PREFIX carries the expected values (`serial_line`'s
//! watch matches a prefix, so a wrong value is a timeout, never a false hit):
//!   a. OPEN TWO FILES — Ctrl+1 (the KEY_CTRL_DIGIT press and its bare release), Down, Enter in the tree rooted at
//!      [`FIX_DIR`] (`fix.rs` then `fix2.txt`, matrix_core's byte order) -> `:: UNA: tab active=2 tabs=2 path=<fix2> `;
//!   b. SWITCH — Ctrl+T -> `:: UNA: tab active=1 tabs=2 path=<fix.rs> `;
//!   c. FIND — Ctrl+F, `main`, Enter -> `:: UNA: find needle=main word=0 hits=1 at=2:4 ` (the saved text's line 2);
//!   d. GO TO LINE — Ctrl+G, `1`, Enter -> `:: UNA: goto line=1 `;
//!   e. REPLACE — Ctrl+T back to `fix2.txt`, Ctrl+L (the replace prompt; Ctrl+H never reaches ring 3), Tab, `alpha`,
//!      Tab, `omega`, Ctrl+W (whole-word), Ctrl+A (all) -> `:: UNA: replace needle=alpha with=omega word=1 n=2 `
//!      (whole-word leaves `alphabet`: 2 of the 3 substring hits);
//!   f. SAVE the second tab — Esc, Ctrl+S -> `:: UNA: save path=<fix2> `, and after the exit [`FIX2_PATH`] must read
//!      [`FIX2_SAVED`] byte-exact.
//!   g. RENAME — RING3RENAME (rmbp-ledger B608): Ctrl+1 (the tree), Up, Up, Down (the selection on `fix2.txt`), `r`,
//!      eight Backspaces over the prefilled name, `moved.txt`, Enter -> `:: UNA: tree op=rename
//!      path=/var/tmp/una/fix2.txt to=/var/tmp/una/moved.txt via=rename rc=0 ` (SYS_PATH_WRITE + PATH_W_RENAME).
//!      After the exit [`FIX2_PATH`] is GONE and [`MOVED_PATH`] reads [`FIX2_SAVED`] byte-exact with the SAME object id
//!      `fix2.txt` had before the drive (`id=same`: the owner / grants / attribute rows on the object travel).
//! PASS on a UnaFS root also needs every drive (`ide=ok`); the first one that times out is named (`ide=<step>`).
//!
//! RING3RENAME (B608) — THE TRASH DRIVE, on a UnaFS root, after the first window's exit: trash_core moves only files
//! under the trasher's home (`/home/<user>`, or `/home` with no session — trash_core's `Ctx`, the rule UNA.ELF's tree
//! applies), and the first window's tree is rooted at [`FIX_DIR`], outside every home. So a SECOND window is spawned
//! on [`TRASH_LEAF`] laid with KERNEL authority in `<home>/`[`TRASH_FIX_DIR`] (its tree: that one file, selected),
//! and driven: Ctrl+1, Delete -> `:: UNA: tree op=trash path=<home>/.una-trashfix/unatrash.txt
//! to=<home>/.Trash/unatrash.txt via=rename rc=0 `, Ctrl+Q. After the exit the old path is GONE, the Trash path reads
//! [`TRASH_SRC`] byte-exact with the same object id, and carries `una:trash-origin` = the old path (trash_core's
//! record on the object). With no session `<home>/.Trash` = `/home/.Trash` is laid (kernel authority, when absent) so
//! the drive does not hang on `/home`'s ACL. `[unaapp] trash=<ok|bad|skip|step> id=<same|moved|n/a> home=<h> …`.
//! RING3PIPE (rmbp-ledger B609) — THE RUN DRIVE, on any root, after the IDE drives and before legs 1–3: Ctrl+3 (the
//! KEY_CTRL_DIGIT press and its bare release), [`RUN_LINE`] typed into the console WITHOUT Enter, then Ctrl+R (0x12) —
//! the IDE's Run verb takes the typed line (no `.run` exists beside the fixture) through the console's `run`, which
//! launches `/apps/MIDDEN.ELF -c help` with SYS_SPAWN_PATH's SPAWN_PIPE. MIDDEN.ELF's one-shot mode writes the core's
//! help to its console and exits; the console's `pump` drains the pipe into the pane line by line and, at EOF, says
//! `:: UNA: pipe eof ok=1 …` only when at least one line reached the pane and none was dropped — the watched prefix
//! [`W_RUN`]. The status then carries cmds=2 (the run, then `help`), the last plan still `Say help`. No MIDDEN.ELF on the
//! volume is `run=skip` (the drive is not attempted; cmds=1 as before).
//!
//! WITNESS. `:: UNAAPP: image=/apps/UNA.ELF window=<elf|fixed|bad> panes=<n> lines=<n> saved=<1|0|skip>
//! highlight=<n> ide=<ok|skip|step> run=<ok|skip|unrun|timeout|…> -> PASS|FAIL|SKIP ::` preceded by `[unaapp] …` (pid, slot, timings, the decoded status, the bytes
//! check, the ACL leg) and, on FAIL/SKIP, `:: UNAAPP: reason=… ::`. No `UNA.ELF` on the volume is a SKIP (the
//! builder stages it; a bare kernel has none).

use crate::arch::syscall::{self as sc, BgPoll}; // ARMTESTS (A109): the arch's facade, x86 and aarch64 alike

const IMAGE: &str = "/apps/UNA.ELF";
const START: &str = ":: UNA: start";
const PLANNED: &str = ":: UNA: plan=";
/// UNAMETAL2: the editor's open and save lines.
const OPENED: &str = ":: UNA: open path=";
const SAVED: &str = ":: UNA: save path=";
/// UNAMETAL2: the save leg's scratch file (UnaFS root only), its text, the keys typed into it, the bytes expected back.
const FIX_DIR: &str = "/var/tmp/una";
const FIX_PATH: &str = "/var/tmp/una/fix.rs";
const FIX_SRC: &[u8] = b"fn main() {}\n";
const FIX_EDIT: &[u8] = b"// una\n";
const FIX_SAVED: &[u8] = b"// una\nfn main() {}\n";
/// UNAIDE2: the second file of the IDE drives, its text, the bytes expected back after the whole-word replace-all.
const FIX2_PATH: &str = "/var/tmp/una/fix2.txt";
const FIX2_SRC: &[u8] = b"alpha alphabet alpha\n";
const FIX2_SAVED: &[u8] = b"omega alphabet omega\n";
/// UNAIDE2: the watched prefixes, each carrying the values the drive expects.
const W_TAB2: &str = ":: UNA: tab active=2 tabs=2 path=/var/tmp/una/fix2.txt ";
const W_TAB1: &str = ":: UNA: tab active=1 tabs=2 path=/var/tmp/una/fix.rs ";
const W_FIND: &str = ":: UNA: find needle=main word=0 hits=1 at=2:4 ";
const W_GOTO: &str = ":: UNA: goto line=1 ";
const W_REPL: &str = ":: UNA: replace needle=alpha with=omega word=1 n=2 ";
const W_SAVE2: &str = ":: UNA: save path=/var/tmp/una/fix2.txt ";
/// RING3RENAME (B608): drive g's new path and its watched prefix.
const MOVED_PATH: &str = "/var/tmp/una/moved.txt";
const W_RENAME: &str = ":: UNA: tree op=rename path=/var/tmp/una/fix2.txt to=/var/tmp/una/moved.txt via=rename rc=0 ";
/// RING3RENAME (B608): the trash drive's folder under the home, its file, and its text.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
const TRASH_FIX_DIR: &str = ".una-trashfix";
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
const TRASH_LEAF: &str = "unatrash.txt";
#[cfg(all(feature = "witness", feature = "tests-at-boot"))]
const TRASH_SRC: &[u8] = b"trash me\n";
/// RING3PIPE (B609): the Run drive — the line typed into the console, the child it launches, the watched EOF prefix.
const RUN_LINE: &[u8] = b"run /apps/MIDDEN.ELF -c help";
const RUN_CHILD: &str = "MIDDEN.ELF";
const W_RUN: &str = ":: UNA: pipe eof ok=1 ";
/// The child loads off the volume, plans one line and exits; the pane reads it at frame pace.
const RUN_MS: u64 = 10_000;
/// UNAMETAL2: the ACL leg's probe — a name under ROOTACL's `system` tree `/apps`, which `anon` may not create.
const ACL_PROBE: &str = "/apps/UNAPROBE.TXT";
/// The window, one mono face off the volume and the workspace's first listing come before the start line.
const START_MS: u64 = 20_000;
const LINE_MS: u64 = 5_000;
const EXIT_MS: u64 = 5_000;
const PANES: u32 = 3;

/// Register `tests una` once (`tests::ensure_shellux`'s line; `tests-at-boot` runs it there).
pub fn ensure() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register("una", selftest);
    }
}

/// user-una's `status` read back (UNAMETAL2 layout): `(rows, cmds, kind, verb, panes, window, face, saved, spans)` —
/// rows `[9:0]`, cmds `[11:10]`, kind `[13:12]`, verb code `[21:14]`, panes `[23:22]`, window `[24]`, face `[25]`,
/// saved `[26]`, highlight spans `[30:27]` (cap 15). Kept in step with crates/user-una/src/main.rs `status` by hand
/// (the program links no kernel crate, the kernel no program).
const fn status_parse(s: i32) -> (u32, u32, u32, u8, u32, bool, bool, bool, u32) {
    let s = s as u32;
    (
        s & 0x3FF,
        (s >> 10) & 3,
        (s >> 12) & 3,
        ((s >> 14) & 0xFF) as u8,
        (s >> 22) & 3,
        (s >> 24) & 1 != 0,
        (s >> 25) & 1 != 0,
        (s >> 26) & 1 != 0,
        (s >> 27) & 0xF,
    )
}

fn verdict(window: &str, panes: u32, lines: u32, saved: &str, spans: u32, v: &str) {
    verdict_ide(window, panes, lines, saved, spans, "skip", "skip", v)
}

/// UNAIDE2: the witness with the IDE drives' word (`ok`, `skip`, or the step that failed); RING3PIPE: and the Run
/// drive's.
#[allow(clippy::too_many_arguments)]
fn verdict_ide(window: &str, panes: u32, lines: u32, saved: &str, spans: u32, ide: &str, run: &str, v: &str) {
    serial_println!(":: UNAAPP: image={} window={} panes={} lines={} saved={} highlight={} ide={} run={} -> {} ::", IMAGE, window, panes, lines, saved, spans, ide, run, v);
}

/// UNAMETAL2: lay [`FIX_PATH`] = [`FIX_SRC`] with KERNEL authority (missing directories made, an old file replaced).
/// Kernel-created native objects carry no owner row, so the program may write the file whoever it runs as.
fn lay_fixture(mt: &crate::fs::vfs::MountTable) -> Result<(), &'static str> {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as K};
    for d in ["/var", "/var/tmp", FIX_DIR] {
        match mt.stat(d) {
            Ok(st) if st.kind == NodeKind::Dir => {}
            Ok(_) => return Err("fixture-dir-is-a-file"),
            Err(_) => {
                mt.create(d, NodeKind::Dir, K).map_err(|_| "fixture-mkdir")?;
            }
        }
    }
    // FIXTURESAFE (SR10275): FIX_DIR is made fresh by `selftest` (fs::fixture::Fx) before this runs, so none of these
    // names can already be there; nothing is unlinked first, and every create is exclusive.
    mt.create(FIX_PATH, NodeKind::File, K).map_err(|_| "fixture-create")?;
    match mt.write(FIX_PATH, 0, FIX_SRC, K) {
        Ok(n) if n == FIX_SRC.len() => {}
        _ => return Err("fixture-write"),
    }
    // UNAIDE2: the second file the drives open from the tree.
    mt.create(FIX2_PATH, NodeKind::File, K).map_err(|_| "fixture-create2")?;
    match mt.write(FIX2_PATH, 0, FIX2_SRC, K) {
        Ok(n) if n == FIX2_SRC.len() => Ok(()),
        _ => Err("fixture-write2"),
    }
}

/// UNAMETAL2: the ACL leg — may `anon` create a file under `/apps` through the default kernel's path write?
/// `refused` is the expected answer; an `open` result is unlinked again with KERNEL authority.
fn acl_leg(mt: &crate::fs::vfs::MountTable) -> &'static str {
    // FIXTURESAFE (SR10275): an /apps/UNAPROBE.TXT already there is never sent the anon truncating write (a broken wall
    // would empty it, and the unlink below would remove it); the leg answers `skip`.
    if crate::fs::fixture::taken(&mt, ACL_PROBE) {
        return "skip";
    }
    let r = sc::path_write_as(ACL_PROBE, una_abi::PATH_W_TRUNC, 0, b"x", "anon");
    if r == una_abi::EACCES {
        "refused"
    } else if r >= 0 {
        let _ = mt.unlink(ACL_PROBE, crate::fs::vfs::KERNEL_PRINCIPAL);
        "open"
    } else {
        "error"
    }
}

/// RING3RENAME (B608): the home UNA.ELF's Trash uses — SYS_WHOAMI's home for the session a new slot is stamped with
/// (trailing `/` trimmed), else `/home` (trash_core's `Ctx`: "`/home` with no session"); tree.rs `Tree::trash`'s rule.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))] // PATHAUTH3 (SR10257): test images only
fn trash_home() -> alloc::string::String {
    if let Ok(rec) = crate::ring3abi::whoami_record(crate::ring3abi::session_uid()) {
        if let Some(w) = una_abi::whoami_parse(&rec) {
            if let Ok(h) = core::str::from_utf8(w.home) {
                let h = h.trim_end_matches('/');
                if h.starts_with('/') && h.len() > 1 {
                    return alloc::string::String::from(h);
                }
            }
        }
    }
    alloc::string::String::from("/home")
}

/// RING3RENAME (B608): drive g — the rename of `fix2.txt` from the first window's tree. The ms taken, or the step.
fn rename_drive(pid: u64, slot: u64) -> Result<u64, &'static str> {
    use una_abi::{INPUT_EV_KEY_DOWN as D, INPUT_EV_KEY_UP as U, KEY_CTRL_DIGIT, KEY_DOWN, KEY_UP};
    let mut ev = alloc::vec![(D, KEY_CTRL_DIGIT | 1), (U, b'1'), (D, KEY_UP), (D, KEY_UP), (D, KEY_DOWN), (D, b'r')];
    ev.extend(core::iter::repeat((D, 0x08u8)).take("fix2.txt".len()));
    ev.extend(b"moved.txt\n".iter().map(|&b| (D, b)));
    drive(pid, slot, W_RENAME, &ev).map_err(|_| "rename")
}

/// RING3RENAME (B608): the trash drive (module doc) — lay, spawn the second window, Ctrl+1 + Delete, Ctrl+Q, read
/// back. The word for the witness (`ok`, `bad`, `skip-real-trash`, or the step that failed) and the id check's word.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))] // PATHAUTH3 (SR10257): test images only
fn trash_leg(mt: &crate::fs::vfs::MountTable, img: &[u8]) -> (&'static str, &'static str) {
    // PATHAUTH3 (SR10257): with no session the drive runs in `/home`, which is the kernel's (`machine`). The leg never
    // takes a row from a real directory: it runs only when `/home/.Trash` is absent, so the Trash it lays (and its own
    // fixture folder) are ITS OWN, made public for the drive and removed on every exit. A real Trash there = skip.
    let home = trash_home();
    let tdir = alloc::format!("/home/{}", una_abi::TRASH_DIR_NAME);
    if home == "/home" && mt.stat(&tdir).is_ok() {
        serial_println!("[unaapp] trash skip reason=real-trash path={} (the no-session drive never takes a real directory's row)", tdir);
        return ("skip-real-trash", "n/a");
    }
    let r = trash_leg_inner(mt, img);
    if home == "/home" {
        use crate::fs::vfs::KERNEL_PRINCIPAL as K;
        // FIXTURESAFE (SR10275): the fixture folder and both files are the inner leg's `Fx`es, removed there and only if made there.
        let gone_t = mt.remove_dir(&tdir, K).is_ok() || mt.stat(&tdir).is_err();
        serial_println!("[unaapp] trash home=/home own-trash-removed={} (no real row touched)", gone_t);
    }
    r
}

#[cfg(all(feature = "witness", feature = "tests-at-boot"))] // PATHAUTH3 (SR10257): test images only
fn trash_leg_inner(mt: &crate::fs::vfs::MountTable, img: &[u8]) -> (&'static str, &'static str) {
    use crate::fs::vfs::{NodeKind, KERNEL_PRINCIPAL as K};
    let home = trash_home();
    let dir = alloc::format!("{}/{}", home, TRASH_FIX_DIR);
    let victim = alloc::format!("{}/{}", dir, TRASH_LEAF);
    let tdir = alloc::format!("{}/{}", home, una_abi::TRASH_DIR_NAME);
    let trashed = alloc::format!("{}/{}", tdir, TRASH_LEAF);
    // Lay: the home (no session: `/home`) and the Trash when absent. FIXTURESAFE (SR10275): the fixture folder is made
    // fresh (fs::fixture::Fx) or the leg answers `skip`, and a Trash item already named TRASH_LEAF (the person's) also
    // answers `skip`; before, both the folder's file and that Trash item were unlinked first. At the end the leg removes
    // its own trashed item, its file if still there, and its folder; nothing else in the Trash is touched.
    let mut dirs: alloc::vec::Vec<&str> = alloc::vec![home.as_str()];
    if home == "/home" {
        dirs.push(tdir.as_str());
    }
    for d in dirs {
        if mt.stat(d).is_err() && mt.create(d, NodeKind::Dir, K).is_err() {
            return ("lay-dir", "n/a");
        }
        if home == "/home" && d != "/home" {
            let _ = mt.remove_attr(d, "owner", K); // PATHAUTH3 (SR10257): the leg's OWN folders (laid above, `trash_leg` removes them)
        }
    }
    if crate::fs::fixture::taken(&mt, &trashed) {
        serial_println!("[unaapp] trash -> SKIP reason={}", crate::fs::fixture::taken_why(&mt, &trashed));
        return ("skip", "n/a");
    }
    let mut fx = match crate::fs::fixture::Fx::open(mt, &home, TRASH_FIX_DIR) {
        Ok(f) => f,
        Err(why) => {
            serial_println!("[unaapp] trash -> SKIP reason={}", why);
            return ("skip", "n/a");
        }
    };
    if home == "/home" {
        let _ = mt.remove_attr(&dir, "owner", K); // PATHAUTH3 (SR10257): the leg's own fresh folder, public for the no-session drive
    }
    let mut fxt = crate::fs::fixture::Fx::names_in(&tdir, K);
    let r = trash_drive(mt, img, &home, &victim, &trashed, &mut fx);
    if mt.stat(&trashed).is_ok() {
        fxt.own(&trashed, false);
    }
    if mt.stat(&victim).is_ok() {
        fx.own(&victim, false);
    }
    let _ = fxt.close(mt);
    let _ = fx.close(mt);
    r
}

/// The trash leg's drive, inside the fixture folder `trash_leg` made.
#[cfg(all(feature = "witness", feature = "tests-at-boot"))] // PATHAUTH3 (SR10257): test images only
fn trash_drive(mt: &crate::fs::vfs::MountTable, img: &[u8], home: &str, victim: &str, trashed: &str, fx: &mut crate::fs::fixture::Fx) -> (&'static str, &'static str) {
    use crate::fs::vfs::KERNEL_PRINCIPAL as K;
    use una_abi::{INPUT_EV_KEY_DOWN as D, INPUT_EV_KEY_UP as U, KEY_CTRL_DIGIT};
    if !fx.file_at(mt, victim, TRASH_SRC) {
        return ("lay-file", "n/a");
    }
    fx.forget(victim); // the program under test moves it to the Trash; `trash_leg` re-owns it if it is still here
    let id_before = mt.stat(victim).ok().and_then(|s| s.id);
    // The watched line carries the two paths, so it is built here and kept for the life of the kernel (the watch
    // holds a `&'static str`; one small string per `tests una`).
    let watch: &'static str = alloc::boxed::Box::leak(
        alloc::format!(":: UNA: tree op=trash path={} to={} via=rename rc=0 ", victim, trashed).into_boxed_str(),
    );
    crate::serial_line::line_watch_arm(OPENED);
    let (pid, slot, _) = match sc::spawn_user_image_bg_argv(img, &["UNA.ELF", victim]) {
        Ok(t) => {
            crate::video::wm::app_name_arm_launch(sc::owner_of_launch(t.1), IMAGE);
            t
        }
        Err(_) => {
            crate::serial_line::line_watch_disarm();
            return ("spawn", "n/a");
        }
    };
    let mut step: Option<&'static str> = wait_line(pid, START_MS).err().map(|_| "trash-start");
    if step.is_none() && drive(pid, slot, watch, &[(D, KEY_CTRL_DIGIT | 1), (U, b'1'), (D, 0x7f)]).is_err() {
        step = Some("trash");
    }
    crate::serial_line::line_watch_disarm();
    let mut exited = false;
    if type_line(slot, &[0x11]) {
        let t0 = crate::arch::ticks();
        while crate::arch::ticks() < t0 + EXIT_MS {
            match sc::bg_poll(pid, true) {
                BgPoll::Running => crate::arch::sched::yield_now(),
                BgPoll::Exited(_) => {
                    exited = true;
                    break;
                }
                _ => break,
            }
        }
    }
    if !exited {
        let _ = sc::bg_kill(pid, slot);
    }
    let id_word = match (id_before, mt.stat(trashed).ok().and_then(|s| s.id)) {
        (Some(a), Some(b)) if a == b => "same",
        (Some(_), _) => "moved",
        _ => "n/a",
    };
    let bytes_ok = matches!(mt.read(trashed, 0, TRASH_SRC.len() + 64), Ok(b) if b.as_slice() == TRASH_SRC);
    let origin_ok = matches!(mt.get_attr(trashed, una_abi::ATTR_KEY_TRASH_ORIGIN, K), Ok(crate::fs::vfs::AttrValue::Str(ref o)) if *o == victim);
    let gone = mt.stat(victim).is_err();
    serial_println!(
        "[unaapp] trash home={} path={} to={} gone={} bytes={} origin={} id={} exited={} step={}",
        home, victim, trashed, gone, bytes_ok, origin_ok, id_word, exited, step.unwrap_or("none")
    );
    if let Some(s) = step {
        return (s, id_word);
    }
    (if gone && bytes_ok && origin_ok && id_word == "same" { "ok" } else { "bad" }, id_word)
}

fn why(r: &str) {
    serial_println!(":: UNAAPP: reason={} ::", r);
}

/// Wait until the watched line is seen, the task ends, or `ms` pass. `Ok(ms taken)` on the line.
fn wait_line(pid: u64, ms: u64) -> Result<u64, &'static str> {
    let t0 = crate::arch::ticks();
    while crate::arch::ticks() < t0 + ms {
        if crate::serial_line::line_watch_hit() {
            return Ok(crate::arch::ticks().saturating_sub(t0));
        }
        match sc::bg_poll(pid, false) {
            BgPoll::Running => {}
            BgPoll::Faulted => return Err("faulted"),
            BgPoll::Exited(_) => return Err("exited-early"),
            _ => return Err("gone"),
        }
        crate::arch::sched::yield_now();
    }
    Err("timeout")
}

/// Push one event into the ring of the program the launch handle `slot` names (ARMTESTS: the arch resolves the owner —
/// `slot + 1` on x86, the ASID on aarch64).
fn push(slot: u64, ty: u64, b: u8) -> bool {
    sc::launch_push(slot, una_abi::input_ev_pack(ty, b as u64))
}

/// Type `s` into the ring, one KEY_DOWN per byte (`\n` is Enter, as the router sends it).
fn type_line(slot: u64, s: &[u8]) -> bool {
    let mut ok = true;
    for &b in s {
        ok &= push(slot, una_abi::INPUT_EV_KEY_DOWN, b);
    }
    ok
}

/// UNAIDE2: one IDE drive — arm `watch`, push `evs` (type, byte) into the ring, wait for the line.
fn drive(pid: u64, slot: u64, watch: &'static str, evs: &[(u64, u8)]) -> Result<u64, &'static str> {
    crate::serial_line::line_watch_arm(watch);
    for &(ty, b) in evs {
        if !push(slot, ty, b) {
            return Err("input-ring-full");
        }
    }
    wait_line(pid, LINE_MS)
}

/// UNAIDE2: the drives a–f (module doc), in order. `Ok(ms of each)`, or the name of the step that failed.
fn ide_drives(pid: u64, slot: u64) -> Result<[u64; 7], &'static str> {
    use una_abi::{INPUT_EV_KEY_DOWN as D, INPUT_EV_KEY_UP as U, KEY_CTRL_DIGIT, KEY_DOWN, KEY_ESC};
    let typed = |s: &[u8], out: &mut alloc::vec::Vec<(u64, u8)>| out.extend(s.iter().map(|&b| (D, b)));
    let mut ms = [0u64; 7];
    // a. open two files: Ctrl+1 (press + bare release), Down, Enter.
    ms[0] = drive(pid, slot, W_TAB2, &[(D, KEY_CTRL_DIGIT | 1), (U, b'1'), (D, KEY_DOWN), (D, b'\n')]).map_err(|_| "open2")?;
    // b. switch: Ctrl+T.
    ms[1] = drive(pid, slot, W_TAB1, &[(D, 0x14)]).map_err(|_| "switch")?;
    // c. find: Ctrl+F, `main`, Enter.
    let mut ev = alloc::vec![(D, 0x06)];
    typed(b"main\n", &mut ev);
    ms[2] = drive(pid, slot, W_FIND, &ev).map_err(|_| "find")?;
    // d. go to line: Ctrl+G, `1`, Enter.
    ms[3] = drive(pid, slot, W_GOTO, &[(D, 0x07), (D, b'1'), (D, b'\n')]).map_err(|_| "goto")?;
    // e. back to fix2.txt, then the whole-word replace-all.
    ms[4] = drive(pid, slot, W_TAB2, &[(D, 0x14)]).map_err(|_| "switch2")?;
    let mut ev = alloc::vec![(D, 0x0C), (D, 0x09)];
    typed(b"alpha", &mut ev);
    ev.push((D, 0x09));
    typed(b"omega", &mut ev);
    ev.push((D, 0x17));
    ev.push((D, 0x01));
    ms[5] = drive(pid, slot, W_REPL, &ev).map_err(|_| "replace")?;
    // f. Esc closes the prompt, Ctrl+S saves the second tab.
    ms[6] = drive(pid, slot, W_SAVE2, &[(D, KEY_ESC), (D, 0x13)]).map_err(|_| "save2")?;
    Ok(ms)
}

/// RING3PIPE (B609): the Run drive (module doc) — Ctrl+3, the line typed, Ctrl+R; waited on [`W_RUN`].
fn run_drive(pid: u64, slot: u64) -> Result<u64, &'static str> {
    use una_abi::{INPUT_EV_KEY_DOWN as D, INPUT_EV_KEY_UP as U, KEY_CTRL_DIGIT};
    crate::serial_line::line_watch_arm(W_RUN);
    let mut ev = alloc::vec![(D, KEY_CTRL_DIGIT | 3), (U, b'3')];
    ev.extend(RUN_LINE.iter().map(|&b| (D, b)));
    ev.push((D, 0x12));
    for (ty, b) in ev {
        if !push(slot, ty, b) {
            return Err("input-ring-full");
        }
    }
    wait_line(pid, RUN_MS)
}

pub fn selftest() {
    let Ok(fs) = crate::fs::rootdisk::program_source() else {
        why("no-program-volume");
        return verdict("bad", 0, 0, "skip", 0, "SKIP");
    };
    let cap = sc::user_image_cap();
    let img = match fs.find_app("UNA.ELF") {
        Ok(de) if de.size != 0 && de.size as usize <= cap => {
            let mut b = alloc::vec::Vec::new();
            if fs.read_file(&de, &mut b, cap).is_err() {
                why("read-failed");
                return verdict("bad", 0, 0, "skip", 0, "FAIL");
            }
            b
        }
        Ok(_) => {
            why("size-out-of-range");
            return verdict("bad", 0, 0, "skip", 0, "FAIL");
        }
        Err(_) => {
            why("UNA.ELF-not-on-the-volume");
            return verdict("bad", 0, 0, "skip", 0, "SKIP");
        }
    };
    let plan = match sc::launch_plan(&img) {
        Ok(p) => p,
        Err(e) => {
            serial_println!(":: UNAAPP: reason=loader-refused ({}) ::", e);
            return verdict("bad", 0, 0, "skip", 0, "FAIL");
        }
    };
    let window = if plan.model_elf { "elf" } else { "fixed" };
    let note = midden_core::app_note_flags(&img);
    // RING3PIPE: the Run drive's child must be on the volume, or the drive is skipped.
    let child = fs.find_app(RUN_CHILD).map_or(false, |de| de.size != 0);
    if !plan.model_elf {
        why("not-the-elf-model");
        return verdict(window, 0, 0, "skip", 0, "FAIL");
    }
    if note.map_or(true, |f| f & una_abi::APP_FLAG_WINDOWED == 0) {
        why("no-windowed-app-note");
        return verdict(window, 0, 0, "skip", 0, "FAIL");
    }

    // UNAMETAL2: the save leg's file, on a UnaFS root only (a FAT root is written by its mounting principal).
    let mt = crate::shell::vfs_mount_table();
    let native = matches!(mt.volume_name("/"), Ok(v) if v == "native");
    // FIXTURESAFE (SR10275): FIX_DIR is this run's own fresh folder (fs::fixture::Fx) or the witness SKIPs, leaving a
    // folder of that name as it is (before, its fix.rs / fix2.txt / moved.txt were unlinked and re-laid). `_fixdir`
    // removes every name in it, all made by this run, and the folder, on every return below.
    let mut _fixdir = FixDir(None);
    if native {
        for d in ["/var", "/var/tmp"] {
            if mt.stat(d).is_err() {
                let _ = mt.create(d, crate::fs::vfs::NodeKind::Dir, crate::fs::vfs::KERNEL_PRINCIPAL);
            }
        }
        match crate::fs::fixture::Fx::open(&mt, "/var/tmp", "una") {
            Ok(f) => _fixdir.0 = Some(f),
            Err(why) => {
                why_skip(&why);
                return verdict(window, 0, 0, "skip", 0, "SKIP");
            }
        }
    }
    let laid: Result<(), &'static str> = if native { lay_fixture(&mt) } else { Err("fat-root") };
    if let (true, Err(r)) = (native, laid) {
        why(r);
        return verdict(window, 0, 0, "0", 0, "FAIL");
    }
    let acl = if native { acl_leg(&mt) } else { "n/a" };
    let argv: &[&str] = if laid.is_ok() { &["UNA.ELF", FIX_PATH] } else { &["UNA.ELF"] };

    // The spawn `bg` makes: APPRES sight first, then the image, then the launch name.
    crate::fs::appres::sight(IMAGE);
    crate::serial_line::line_watch_arm(if laid.is_ok() { OPENED } else { START });
    let (pid, slot, entry) = match sc::spawn_user_image_bg_argv(&img, argv) {
        Ok(t) => {
            crate::video::wm::app_name_arm_launch(sc::owner_of_launch(t.1), IMAGE);
            t
        }
        Err(e) => {
            crate::serial_line::line_watch_disarm();
            serial_println!(":: UNAAPP: reason=spawn-refused ({}) ::", e);
            return verdict(window, 0, 0, "skip", 0, "FAIL");
        }
    };
    let started = wait_line(pid, START_MS);
    let mut help_ms: Option<u64> = None;
    let mut fail: Option<&'static str> = started.err();
    let mut save_ms: Option<u64> = None;
    if fail.is_none() && laid.is_ok() {
        // UNAMETAL2: the edit into the focused editor, then Ctrl+S — waited on the program's save line.
        crate::serial_line::line_watch_arm(SAVED);
        if !type_line(slot, FIX_EDIT) || !type_line(slot, &[0x13]) {
            fail = Some("input-ring-full");
        } else {
            match wait_line(pid, LINE_MS) {
                Ok(ms) => save_ms = Some(ms),
                Err(e) => fail = Some(e),
            }
        }
    }
    // UNAIDE2: the IDE drives a–f, on a UnaFS root after the save leg.
    let mut ide: &'static str = if laid.is_ok() { "unrun" } else { "skip" };
    let mut ide_ms: Option<[u64; 7]> = None;
    if fail.is_none() && laid.is_ok() {
        match ide_drives(pid, slot) {
            Ok(ms) => {
                ide = "ok";
                ide_ms = Some(ms);
            }
            Err(step) => ide = step,
        }
    }
    // RING3RENAME (B608): drive g after the IDE drives, on the same window; `fix2.txt`'s id taken first.
    let id_before = if laid.is_ok() { mt.stat(FIX2_PATH).ok().and_then(|s| s.id) } else { None };
    let mut ren_ms: Option<u64> = None;
    if fail.is_none() && ide == "ok" {
        match rename_drive(pid, slot) {
            Ok(ms) => ren_ms = Some(ms),
            Err(step) => ide = step,
        }
    }
    // RING3PIPE: the Run drive — the launched program's output into the console pane through its pipe.
    let mut run: &'static str = if child { "unrun" } else { "skip" };
    let mut run_ms: Option<u64> = None;
    if fail.is_none() && child {
        match run_drive(pid, slot) {
            Ok(ms) => {
                run = "ok";
                run_ms = Some(ms);
            }
            Err(e) => run = e,
        }
    }
    if fail.is_none() {
        // Ctrl+3 as the decoder delivers it (a bare release of `3`), then the line into the console.
        crate::serial_line::line_watch_arm(PLANNED);
        if !push(slot, una_abi::INPUT_EV_KEY_UP, b'3') || !type_line(slot, b"help\n") {
            fail = Some("input-ring-full");
        } else {
            match wait_line(pid, LINE_MS) {
                Ok(ms) => help_ms = Some(ms),
                Err(e) => fail = Some(e),
            }
        }
    }
    crate::serial_line::line_watch_disarm();
    // Ctrl+Q quits with the packed status; the reap is `jobs`'s.
    let mut status: Option<i32> = None;
    if fail.is_none() && type_line(slot, &[0x11]) {
        let t0 = crate::arch::ticks();
        while crate::arch::ticks() < t0 + EXIT_MS {
            match sc::bg_poll(pid, true) {
                BgPoll::Running => crate::arch::sched::yield_now(),
                BgPoll::Exited(s) => {
                    status = Some(s);
                    break;
                }
                BgPoll::Faulted => {
                    fail = Some("faulted");
                    break;
                }
                _ => {
                    fail = Some("gone");
                    break;
                }
            }
        }
        if status.is_none() && fail.is_none() {
            fail = Some("no-exit");
        }
    }
    let killed = if status.is_none() { sc::bg_kill(pid, slot) } else { "exited" };
    let (rows, cmds, kind, code, panes, win_ok, face, saved, spans) = status.map_or((0, 0, 0, 0, 0, false, false, false, 0), status_parse);
    let verb = midden_core::ring3::verb_of(code).unwrap_or("none");
    // UNAMETAL2: what the save left on the volume.
    let bytes_ok = laid.is_ok() && matches!(mt.read(FIX_PATH, 0, FIX_SAVED.len() + 64), Ok(b) if b.as_slice() == FIX_SAVED);
    // UNAIDE2: what the replace-all and the second save left on the volume — RING3RENAME (B608): read at the file's
    // new path (drive g renamed it), the old path gone, the object id the one `fix2.txt` had.
    let bytes2_ok = laid.is_ok() && matches!(mt.read(MOVED_PATH, 0, FIX2_SAVED.len() + 64), Ok(b) if b.as_slice() == FIX2_SAVED);
    let rename_ok = laid.is_ok() && mt.stat(FIX2_PATH).is_err() && mt.stat(MOVED_PATH).is_ok();
    let id_word = match (id_before, mt.stat(MOVED_PATH).ok().and_then(|s| s.id)) {
        (Some(a), Some(b)) if a == b => "same",
        (Some(_), _) => "moved",
        _ => "n/a",
    };
    // RING3RENAME (B608): the trash drive, a second window, once the first has gone (UnaFS root, every earlier leg green).
    #[cfg(all(feature = "witness", feature = "tests-at-boot"))]
    let (trash_word, trash_id) = if laid.is_ok() && status.is_some() && ide == "ok" { trash_leg(&mt, &img) } else { ("skip", "n/a") };
    #[cfg(not(all(feature = "witness", feature = "tests-at-boot")))]
    let (trash_word, trash_id) = ("skip-untested", "n/a"); // PATHAUTH3 (SR10257): the trash drive is test-image code
    serial_println!(
        "[unaapp] rename={} id={} ms(rename)={:?} trash={} trash_id={}",
        if laid.is_err() { "n/a" } else if rename_ok { "ok" } else { "bad" },
        id_word,
        ren_ms,
        trash_word,
        trash_id
    );
    serial_println!("[unaapp] run={} run_ms={:?} line={}", run, run_ms, core::str::from_utf8(RUN_LINE).unwrap_or("?"));
    serial_println!(
        "[unaapp] ide={} ms(open2,switch,find,goto,switch2,replace,save2)={:?} bytes2={}",
        ide,
        ide_ms,
        if laid.is_err() { "n/a" } else if bytes2_ok { "ok" } else { "bad" }
    );
    serial_println!(
        "[unaapp] pid={} slot={} entry={:#x} start_ms={:?} save_ms={:?} help_ms={:?} status={:?} panes={} rows={} cmds={} kind={} verb={} window_ok={} face={} saved={} spans={} bytes={} acl={} kill={}",
        pid, slot, entry, started.ok(), save_ms, help_ms, status, panes, rows, cmds, midden_core::ring3::kind_name(kind), verb, win_ok, face, saved, spans,
        if laid.is_err() { "n/a" } else if bytes_ok { "ok" } else { "bad" }, acl, killed
    );
    let help_rows = midden_core::help(&midden_core::Facts::ring3(true)).lines().count() as u32;
    let want_cmds = if child { 2 } else { 1 };
    let base = fail.is_none() && status.is_some() && win_ok && panes == PANES && cmds == want_cmds && kind == 1 && verb == "help" && rows > help_rows;
    let run_ok = !child || run == "ok";
    let save_ok = laid.is_err() || (saved && bytes_ok && spans > 0);
    let ide_ok = laid.is_err() || (ide == "ok" && bytes2_ok && rename_ok && id_word == "same" && matches!(trash_word, "ok" | "skip" | "skip-real-trash" | "skip-untested"));
    // FIXTURESAFE (SR10275): the trash leg SKIPs on a taken name, a real Trash, or a build without the test drive (its line says which); then the whole fixture is a SKIP,
    // never a PASS, unless something else failed.
    let trash_skipped = laid.is_ok() && trash_word.starts_with("skip");
    let ok = base && save_ok && ide_ok && run_ok;
    if let Some(r) = fail {
        why(r);
    } else if !base {
        serial_println!(":: UNAAPP: reason=status-mismatch (want panes=3 cmds={} kind=Say verb=help rows>{}) ::", want_cmds, help_rows);
    } else if !save_ok {
        serial_println!(":: UNAAPP: reason=save-mismatch (want saved=1 bytes=ok highlight>0 at {}) ::", FIX_PATH);
    } else if !ide_ok {
        serial_println!(":: UNAAPP: reason=ide-mismatch (step={} bytes2={} at {} rename={} id={} trash={}) ::", ide, if bytes2_ok { "ok" } else { "bad" }, MOVED_PATH, rename_ok, id_word, trash_word);
    } else if !run_ok {
        serial_println!(":: UNAAPP: reason=run-mismatch (run={}: want `{}` from the Run verb's pipe) ::", run, W_RUN.trim_end());
    }
    let saved_word = if laid.is_err() { "skip" } else if saved { "1" } else { "0" };
    verdict_ide(window, panes, rows, saved_word, spans, ide, run, if !ok { "FAIL" } else if trash_skipped { "SKIP reason=trash-leg-not-run" } else { "PASS" });
}

/// CHARTER: RING3UNDO (rmbp-ledger B771) — `tests undokeys`'s ring-3 leg: UNA.ELF spawned bare, one edit typed,
/// INPUT_EV_ACTION 51 pushed, `:: UNA: undo code=51 -> ok ::` awaited; the slot killed and reaped. `("ok", true)`;
/// `("skip", true)` with no UNA.ELF on the volume; else `(<step>, false)`, step one of spawn/start/ring-full/timeout.
pub fn undo_leg() -> (&'static str, bool) {
    const W_UNDO: &str = ":: UNA: undo code=51 -> ok ";
    let Ok(fs) = crate::fs::rootdisk::program_source() else {
        return ("skip", true);
    };
    let cap = sc::user_image_cap();
    let mut img = alloc::vec::Vec::new();
    match fs.find_app("UNA.ELF") {
        Ok(de) if de.size != 0 && de.size as usize <= cap && fs.read_file(&de, &mut img, cap).is_ok() => {}
        _ => return ("skip", true),
    }
    crate::serial_line::line_watch_arm(START);
    let (pid, slot, _) = match sc::spawn_user_image_bg_argv(&img, &["UNA.ELF"]) {
        Ok(t) => {
            crate::video::wm::app_name_arm_launch(sc::owner_of_launch(t.1), IMAGE);
            t
        }
        Err(_) => {
            crate::serial_line::line_watch_disarm();
            return ("spawn", false);
        }
    };
    let step: Option<&'static str> = if wait_line(pid, START_MS).is_err() {
        Some("start")
    } else if !push(slot, una_abi::INPUT_EV_KEY_DOWN, b'x') {
        Some("ring-full")
    } else {
        crate::serial_line::line_watch_arm(W_UNDO);
        if !push(slot, una_abi::INPUT_EV_ACTION, 51) {
            Some("ring-full")
        } else {
            wait_line(pid, LINE_MS).err().map(|_| "timeout")
        }
    };
    crate::serial_line::line_watch_disarm();
    // No Ctrl+Q: the tab is dirty (the undo keeps `dirty`), so the slot is killed and reaped.
    let _ = sc::bg_kill(pid, slot);
    let t0 = crate::arch::ticks();
    while crate::arch::ticks() < t0 + EXIT_MS && matches!(sc::bg_poll(pid, true), BgPoll::Running) {
        crate::arch::sched::yield_now();
    }
    match step {
        Some(s) => (s, false),
        None => ("ok", true),
    }
}

// ── FIXTURESAFE (LEDGER SR10275) — TAIL-APPENDED ─────────────────────────────────────────────────────────────────────
/// The UNAAPP fixture folder ([`FIX_DIR`]), made fresh by `selftest`; dropped on every return, it removes every name in
/// the folder (all made by this run: the laid files and what the program under test saved or renamed there) and then
/// the folder itself.
struct FixDir(Option<crate::fs::fixture::Fx>);

impl Drop for FixDir {
    fn drop(&mut self) {
        if let Some(mut f) = self.0.take() {
            let mt = crate::shell::vfs_mount_table();
            f.own_tree(&mt);
            let _ = f.close(&mt);
        }
    }
}

fn why_skip(r: &str) {
    serial_println!(":: UNAAPP: reason={} ::", r);
}
