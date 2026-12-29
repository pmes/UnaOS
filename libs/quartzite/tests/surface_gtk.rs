// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! What GTK's image Surface says on the bus by itself (SURFACE-RESEND, LEDGER SR1835; SURFACE-LEAVE, SR1836). It needs a build with
//! `--features gtk` and an Xvfb of its own (no network, nobody's screen); where there is none it judges nothing and says NOT RUN. The
//! Surface lives in a second run of this binary, since GTK takes its display from the environment.
#![cfg(all(target_os = "linux", feature = "gtk"))]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use bandy::{SMessage, Synapse};

/// Stopped when the test lets go of it, however it ends.
struct Held(Child);
impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Run the ignored test `name` on a screen of its own; false: this machine has none to give.
fn on_a_screen(name: &str) -> bool {
    let Ok(mut x) = Command::new("Xvfb")
        .args(["-displayfd", "1", "-screen", "0", "400x300x24", "-nolisten", "tcp"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map(Held)
    else {
        return false;
    };
    let mut n = String::new();
    BufReader::new(x.0.stdout.take().unwrap()).read_line(&mut n).unwrap();
    if n.trim().is_empty() {
        return false;
    }
    let home = std::env::temp_dir().join(format!("surface-gtk-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--ignored", "--nocapture"])
        .env("DISPLAY", format!(":{}", n.trim()))
        .envs([("GDK_BACKEND", "x11"), ("GSK_RENDERER", "cairo"), ("GTK_A11Y", "none"), ("GIO_USE_VFS", "local"), ("DBUS_SESSION_BUS_ADDRESS", "disabled:")])
        .envs([("HOME", &home), ("XDG_RUNTIME_DIR", &home), ("XDG_CONFIG_HOME", &home)])
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&home);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&out.stderr));
    true
}

#[test]
fn surfaceresend_a_surface_asks_for_its_picture() {
    if !on_a_screen("child_asks_once_when_it_begins_to_listen") {
        println!("NOT RUN quartzite::surfaceresend_a_surface_asks_for_its_picture: this machine has no Xvfb to show a Surface on");
    }
}

/// Its picture was sent before it was there; it asks, once, and names itself.
#[test]
#[ignore = "run by surfaceresend_a_surface_asks_for_its_picture, on a screen of its own"]
fn child_asks_once_when_it_begins_to_listen() {
    gtk4::init().unwrap();
    let bus = Synapse::new();
    let mut hears = bus.subscribe();
    let blit = || SMessage::SurfaceBlit { url: "one".into(), width: 1, height: 1, pixels: vec![9; 4], damage: None, scroll: None };
    bus.fire(blit());
    let _surface = quartzite::platforms::gtk::image_view::bootstrap_image_surface("one", bus.clone());
    let turn = || while gtk4::glib::MainContext::default().iteration(false) {};
    turn();
    // What it is sent afterwards it takes without asking again.
    bus.fire(blit());
    turn();
    let mut asked = Vec::new();
    while let Ok(m) = hears.try_recv() {
        if let SMessage::SurfaceResend { url } = m {
            asked.push(url);
        }
    }
    assert_eq!(asked, ["one"]);
}

#[test]
fn surfaceleave_a_surface_says_how_the_person_has_it() {
    if !on_a_screen("child_says_its_state_whole_and_only_while_it_listens") {
        println!("NOT RUN quartzite::surfaceleave_a_surface_says_how_the_person_has_it: this machine has no Xvfb to show a Surface on");
    }
}

/// Once when it begins to listen, then at each change; and one that was put in the place of another of its name is not spoken for by
/// the one that leaves. (The pointer and the keyboard need a person: vessels/matrix-view/tests/window.rs.)
#[test]
#[ignore = "run by surfaceleave_a_surface_says_how_the_person_has_it, on a screen of its own"]
fn child_says_its_state_whole_and_only_while_it_listens() {
    use gtk4::prelude::*;
    gtk4::init().unwrap();
    let bus = Synapse::new();
    let mut hears = bus.subscribe();
    // What was said of being seen, after a while in which GTK does what it was told.
    let mut said = || {
        let t = std::time::Instant::now();
        while t.elapsed() < std::time::Duration::from_millis(500) {
            while gtk4::glib::MainContext::default().iteration(false) {}
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut all = Vec::new();
        while let Ok(m) = hears.try_recv() {
            if let SMessage::SurfaceState { url, shown, pointer, .. } = m {
                assert!(url == "one" && (shown || !pointer), "{url} {shown} {pointer}");
                if all.last() != Some(&shown) {
                    all.push(shown);
                }
            }
        }
        all
    };
    let made = || quartzite::platforms::gtk::image_view::bootstrap_image_surface_held("one", bus.clone());
    let (old, listens) = made();
    assert_eq!(said(), [false], "it listens and is on no window yet");
    let (window, holder) = (gtk4::Window::new(), gtk4::Box::new(gtk4::Orientation::Vertical, 0));
    holder.append(&old);
    window.set_child(Some(&holder));
    window.present();
    assert_eq!(said(), [true]);
    assert!(said().is_empty(), "nothing changed, nothing is said");
    window.set_visible(false);
    assert_eq!(said(), [false]);
    window.set_visible(true);
    assert_eq!(said(), [true]);
    // As a live tree puts a Surface in the place of another (`tetra_eval::face_swap`): the old one stops listening, the new one comes on,
    // the old one goes.
    let (new, _listens) = made();
    listens.abort();
    drop(listens);
    holder.insert_child_after(&new, Some(&old));
    holder.remove(&old);
    assert_eq!(said(), [false, true], "the last word is the new one's");
    holder.append(&old);
    holder.remove(&old);
    assert!(said().is_empty());
}
