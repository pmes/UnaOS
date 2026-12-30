// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! `./arroyo watch`: every run of every worktree in a terminal. The behaviour is `aule_core`'s; here are the files ([`reader`]) and the
//! terminal ([`term`]). Nothing is written, sent or started but `stty` and `date`.
//!
//!   aule-watch <unaos dir>            the live view
//!   aule-watch --once <unaos dir>     the list as text, then exit 0

#![forbid(unsafe_code)]

mod reader;
mod term;

use aule_core::view::View;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let once = args.iter().any(|a| a == "--once");
    let start = args.iter().find(|a| *a != "--once").map_or_else(|| PathBuf::from("."), PathBuf::from);
    let mut host = reader::Files::new(&start);
    let mut view = View::new();
    view.scan(&mut host);
    if once {
        let mut out = std::io::stdout().lock();
        for line in view.plain(&mut host) {
            if writeln!(out, "{line}").is_err() {
                break; // the reader of the pipe has gone
            }
        }
        return;
    }
    let Some(term) = term::Term::open() else {
        eprintln!("{}", aule_core::words::NOT_A_TERMINAL);
        std::process::exit(1);
    };
    let keys = term::keys();
    let (mut turned, mut scanned) = (Instant::now(), Instant::now());
    let (mut size, mut worked) = (Instant::now(), Duration::ZERO);
    if let Some((w, h)) = term::size() {
        view.resize(w, h);
    }
    let mut shown = Vec::new();
    loop {
        let rows = view.paint();
        if rows != shown {
            if term.draw(&rows).is_err() {
                return;
            }
            shown = rows;
        }
        // Behind with a long log: as long a pause as the last turn took, so that it never has a processor to itself.
        let wait = if view.busy() { worked.clamp(Duration::from_millis(5), Duration::from_secs(1)) } else { Duration::from_secs(1).saturating_sub(turned.elapsed()) };
        match keys.recv_timeout(wait) {
            Ok(k) => {
                if view.press(&mut host, k) {
                    return;
                }
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return, // the terminal is gone, or Ctrl-C
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if size.elapsed() >= Duration::from_secs(1) {
            if let Some((w, h)) = term::size() {
                view.resize(w, h);
            }
            size = Instant::now();
        }
        if scanned.elapsed() >= Duration::from_secs(5) {
            view.scan(&mut host);
            scanned = Instant::now();
        }
        let from = Instant::now();
        view.turn(&mut host);
        turned = Instant::now();
        worked = turned.duration_since(from);
    }
}
