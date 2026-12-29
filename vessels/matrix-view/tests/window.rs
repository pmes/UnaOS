// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BROWSER-CARD-WINDOW (LEDGER SR1829): the real window, a person's pointer and keys, and what is then on the screen. It
//! needs a build with `--features gtk` and an Xvfb of its own (no network, nobody's screen); where there is none it says so,
//! as NOT RUN. `MATRIX_SHOTS` keeps the pictures, `MATRIX_FOLDER` shows a folder of yours in place of the made one.
#![cfg(all(target_os = "linux", feature = "gtk"))]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

/// Stopped when the test lets go of it, however it ends.
struct Held(Child);
impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Person {
    _py: Held,
    says: ChildStdin,
    hears: BufReader<ChildStdout>,
    dir: PathBuf,
}

type Shot = (usize, usize, Vec<u8>);

impl Person {
    fn order(&mut self, o: &str) {
        writeln!(self.says, "{o}").unwrap();
        let mut l = String::new();
        self.hears.read_line(&mut l).unwrap();
        assert_eq!(l.trim(), "ok", "{o}");
    }
    fn shot(&mut self) -> Shot {
        let p = self.dir.join("shot.ppm");
        self.order(&format!("shot {}", p.display()));
        let b = std::fs::read(p).unwrap();
        let end = b.iter().position(|&c| c == b'\n').unwrap();
        let head = String::from_utf8(b[..end].to_vec()).unwrap();
        let n: Vec<usize> = head.split(' ').skip(1).map(|v| v.parse().unwrap()).collect();
        (n[0], n[1], b[end + 1..].to_vec())
    }
    /// The screen once `ok` holds of it, as it is when it has stopped changing; kept as `name`.
    fn until(&mut self, name: &str, ok: impl Fn(&Shot) -> bool) -> Shot {
        let t = Instant::now();
        let mut last = self.shot();
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let s = self.shot();
            if ok(&s) && s == last {
                if let Some(d) = std::env::var_os("MATRIX_SHOTS") {
                    std::fs::copy(self.dir.join("shot.ppm"), Path::new(&d).join(format!("{name}.ppm"))).unwrap();
                }
                return s;
            }
            assert!(t.elapsed() < Duration::from_secs(90), "{name}: the screen never showed it");
            last = s;
        }
    }
}

/// How many pixels differ inside `(x, y, w, h)`.
fn differ(a: &Shot, b: &Shot, (x, y, w, h): (usize, usize, usize, usize)) -> usize {
    (y..y + h).flat_map(|q| (x..x + w).map(move |p| (q * a.0 + p) * 3)).filter(|&o| a.2[o..o + 3] != b.2[o..o + 3]).count()
}

fn have(cmd: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(cmd).is_file()))
}

/// The window on `folder`, 900 x 600 at the left of a screen `wide` pixels wide with a pointer and keys, its person's home `home`. None: this
/// machine cannot show it, which is said.
fn shown(test: &str, home: &Path, folder: &Path, wide: usize) -> Option<(Person, [Held; 2])> {
    if !have("Xvfb") || !have("python3") {
        println!("NOT RUN matrix-view::{test}: this machine has no Xvfb (or no python3) to show the window on");
        return None;
    }
    let mut x = Command::new("Xvfb")
        .args(["-displayfd", "1", "-screen", "0", &format!("{wide}x600x24"), "-nolisten", "tcp"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map(Held)
        .unwrap();
    let mut n = String::new();
    BufReader::new(x.0.stdout.take().unwrap()).read_line(&mut n).unwrap();
    if n.trim().is_empty() {
        println!("NOT RUN matrix-view::{test}: Xvfb does not start on this machine");
        return None;
    }
    let display = format!(":{}", n.trim());
    let mut py = Command::new("python3")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/xdrive.py"))
        .env("DISPLAY", &display)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map(Held)
        .unwrap();
    let mut me = Person { says: py.0.stdin.take().unwrap(), hears: BufReader::new(py.0.stdout.take().unwrap()), _py: py, dir: home.to_path_buf() };
    let mut l = String::new();
    me.hears.read_line(&mut l).unwrap();
    if l.trim() != "ready" {
        println!("NOT RUN matrix-view::{test}: no pointer to move here ({})", l.trim());
        return None;
    }
    let runtime = home.join("run");
    std::fs::create_dir(&runtime).unwrap();
    std::fs::set_permissions(&runtime, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let window = Command::new(env!("CARGO_BIN_EXE_matrix-view"))
        .arg(folder)
        .args(["--size", "900x600"])
        .envs([("DISPLAY", display.as_str()), ("GDK_BACKEND", "x11"), ("GSK_RENDERER", "cairo"), ("GTK_A11Y", "none"), ("GIO_USE_VFS", "local"), ("DBUS_SESSION_BUS_ADDRESS", "disabled:")])
        .env("HOME", home)
        .env("XDG_RUNTIME_DIR", &runtime)
        .env("XDG_CONFIG_HOME", home)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(Held)
        .unwrap();
    Some((me, [window, x]))
}

#[test]
fn matrixwindow_on_a_screen() {
    // The folder is in the person's home of this test, so that is where its Trash is.
    let home = tempfile::tempdir().unwrap();
    let made = home.path().join("Pictures");
    std::fs::create_dir(&made).unwrap();
    let folder = std::env::var_os("MATRIX_FOLDER").map(PathBuf::from).unwrap_or_else(|| {
        std::fs::create_dir(made.join("Trip")).unwrap();
        for i in 0..5usize {
            std::fs::write(made.join(format!("Trip/p{i}.dat")), vec![1u8; 40_000 * (i + 1)]).unwrap();
        }
        std::fs::write(made.join("notes.txt"), "Thursday\n- call about the tap\n").unwrap();
        made.clone()
    });
    let Some((mut me, _held)) = shown("matrixwindow_on_a_screen", home.path(), &folder, 900) else { return };
    // The list: a light bar across the top, and a second row under the first.
    let all = (0, 0, 900, 600);
    // The window's own grey, not the white GTK shows until the first picture is there.
    let list = me.until("1-list", |s| [(880, 10), (450, 400)].iter().all(|(x, y)| (200..250).contains(&s.2[(y * s.0 + x) * 3])));
    // The pointer rests on the first row: a card beside it, and nothing else on the screen moves but that.
    let row = |i: i32| 22 + i * 27 + 13;
    me.order(&format!("move 90 {}", row(0)));
    let folder_card = me.until("2-folder-card", |s| differ(s, &list, all) > 10_000);
    assert!(differ(&folder_card, &list, (0, 0, 200, 22 + 27)) == 0, "the row it is about is not covered");
    // Another row (`MATRIX_ROW`), another card.
    let other = std::env::var("MATRIX_ROW").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    me.order(&format!("move 90 {}", row(other)));
    me.until("3-file-card", |s| differ(s, &list, all) > 10_000 && differ(s, &folder_card, all) > 2_000);
    // By size, by the key; a card there.
    me.order("move 899 599");
    me.order("key u");
    let size = me.until("4-by-size", |s| differ(s, &list, all) > 300_000);
    me.order(&format!("move 700 {}", 22 + 9));
    me.until("5-by-size-card", |s| differ(s, &size, all) > 10_000);
    // That row's item in the list, selected; and back.
    me.order("key r");
    let shown = me.until("6-in-the-list", |s| differ(s, &size, all) > 300_000);
    me.order("move 899 599");
    me.order("key u");
    let back = me.until("7-back", |s| differ(s, &shown, all) > 300_000);
    assert!(differ(&back, &size, all) < 20_000, "the by-size view as it was: {}", differ(&back, &size, all));
    // The list again, and the same folder as pictures (BROWSER-GRID, LEDGER SR1831): by the mark at the bar's end, and back by
    // the key.
    me.order("key u");
    let list = me.until("8-list-again", |s| differ(s, &back, all) > 300_000);
    me.order("move 886 10");
    me.order("click");
    let grid = me.until("9-pictures", |s| differ(s, &list, all) > 5_000);
    me.order("key g");
    let again = me.until("10-list", |s| differ(s, &grid, all) > 5_000);
    assert!(differ(&again, &list, all) < 2_000, "the list as it was left: {}", differ(&again, &list, all));
    // Nobody touches it for a while, and a file comes: the window shows it by itself (BROWSER-FRESH, LEDGER SR1832).
    if folder == made {
        std::thread::sleep(Duration::from_secs(12));
        let rest = me.shot();
        std::fs::write(folder.join("another.txt"), "x").unwrap();
        me.until("11-one-came", |s| differ(s, &rest, all) > 200);
        // The last one goes to the Trash by the key and comes back by the other (MATRIX-VIEW-TRASH, LEDGER SR1855).
        let before = me.shot();
        (0..9).for_each(|_| me.order("key Down"));
        me.order("key Delete");
        let trash = home.path().join(".Trash");
        let gone = me.until("12-in-the-trash", |s| differ(s, &before, all) > 200);
        assert!(!folder.join("notes.txt").exists() && trash.join("notes.txt").exists());
        me.order("key Control_L+z");
        me.until("13-back", |s| differ(s, &gone, all) > 200);
        assert_eq!(std::fs::read_to_string(folder.join("notes.txt")).unwrap(), "Thursday\n- call about the tap\n");
        assert_eq!(std::fs::read_dir(&trash).unwrap().count(), 1, "its notes alone");
        // The Trash as a place, the question, and "Remove them" (MATRIX-TRASH-EMPTY, LEDGER SR1858).
        me.order("key Delete");
        let gone = me.until("14-in-the-trash-again", |s| differ(s, &before, all) > 200);
        me.order("key t");
        let place = me.until("15-the-trash", |s| differ(s, &gone, all) > 2_000);
        me.order("key e");
        let asks = me.until("16-it-asks", |s| differ(s, &place, (0, 500, 900, 100)) > 2_000);
        // Enter keeps; Right and then Enter does not.
        me.order("key Return");
        me.until("17-kept", |s| differ(s, &place, (0, 500, 900, 100)) < 200);
        assert!(trash.join("notes.txt").exists());
        me.order("key e");
        me.until("18-it-asks-again", |s| differ(s, &asks, all) < 200);
        me.order("key Right");
        me.order("key Return");
        me.until("19-removed", |s| differ(s, &asks, all) > 2_000 && !trash.join("notes.txt").exists());
        assert_eq!(std::fs::read_dir(&trash).unwrap().count(), 1, "its notes alone");
        assert!(folder.join("another.txt").exists() && folder.join("Trip/p4.dat").exists());
    }
}

/// SURFACE-LEAVE (LEDGER SR1836): a card goes when the pointer leaves the window or another has the keyboard, long before its ten
/// seconds are over; and it can be had in a window that has not the keyboard.
#[test]
fn matrixwindow_the_card_goes_with_the_person() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("Pictures");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("notes.txt"), "Thursday\n- call about the tap\n").unwrap();
    let Some((mut me, _held)) = shown("matrixwindow_the_card_goes_with_the_person", home.path(), &folder, 1000) else { return };
    let all = (0, 0, 900, 600);
    me.order("move 950 300");
    me.order("focus");
    let list = me.until("20-list", |s| [(880, 10), (450, 400)].iter().all(|(x, y)| (200..250).contains(&s.2[(y * s.0 + x) * 3])));
    for (n, leaves) in ["move 950 300", "blur", "move 950 300"].into_iter().enumerate() {
        me.order("move 300 400");
        me.order("move 90 35");
        me.until("21-card", |s| differ(s, &list, all) > 5_000);
        let t = Instant::now();
        me.order(leaves);
        // `until` waits for two pictures alike, 300 ms apart.
        me.until("22-gone", |s| differ(s, &list, all) == 0);
        println!("MEASURE {n} {leaves}: gone and seen to be gone within {} ms", t.elapsed().as_millis());
        assert!(t.elapsed() < Duration::from_secs(5), "its ten seconds were not waited for");
    }
}

/// WHEEL-NOTCH (LEDGER SR1837): a notch of a real wheel is a row of the grid, whatever the pointer is over.
#[test]
fn matrixwindow_a_notch_is_a_row() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("Things");
    std::fs::create_dir(&folder).unwrap();
    // Names all different, so that no row looks like another.
    (0..90).for_each(|i| std::fs::write(folder.join(format!("{} {i:02}.dat", "abcdefghi".repeat(1 + i % 7 / 3))), "x").unwrap());
    let Some((mut me, _held)) = shown("matrixwindow_a_notch_is_a_row", home.path(), &folder, 1000) else { return };
    me.order("move 300 400");
    let list = me.until("30-list", |s| [(880, 10), (890, 590)].iter().all(|(x, y)| (200..250).contains(&s.2[(y * s.0 + x) * 3])));
    me.order("key g");
    me.order("move 950 300");
    let top = me.until("31-grid", |s| differ(s, &list, (0, 0, 900, 600)) > 5_000);
    // What is at `y` of `a` is `by` higher in `b`.
    let higher = |a: &Shot, b: &Shot, by: usize| (22..600 - by).all(|y| (0..890).all(|x| a.2[((y + by) * a.0 + x) * 3..][..3] == b.2[(y * b.0 + x) * 3..][..3]));
    me.order("move 893 300");
    me.order("wheel 1");
    me.order("move 950 300");
    let one = me.until("32-a-notch", |s| differ(s, &top, (0, 0, 900, 600)) > 5_000);
    assert!(higher(&top, &one, 112) && !higher(&top, &top, 112), "one row");
    me.order("move 893 300");
    me.order("wheel 2");
    me.order("wheel -1");
    me.order("move 950 300");
    let two = me.until("33-two-and-one-back", |s| differ(s, &one, (0, 0, 900, 600)) > 5_000);
    assert!(higher(&one, &two, 112), "one more");
}
