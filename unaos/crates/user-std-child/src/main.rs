// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The program `std-check` starts. The first word is the exit code it ends with, the second what it does before.

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    match words.get(1).map(String::as_str) {
        // Its input, once it has ended.
        Some("repeat") => match std::io::read_to_string(std::io::stdin()) {
            Ok(text) => println!("child: input: {text:?}"),
            Err(e) => println!("child: input not read: {e}"),
        },
        // Bytes that are not text.
        Some("bytes") => {
            if let Err(e) = std::io::stderr().write_all(b"<\xff>") {
                println!("child: refused: {e}");
            }
        }
        // Half a character, and then the other half.
        Some("half") => {
            let mut out = std::io::stdout();
            let half = out.write_all(b"\xc3").and_then(|()| out.flush());
            let rest = out.write_all(b"\xa9\n").and_then(|()| out.flush());
            println!("child: half refused: {}, whole written: {}", half.is_err(), rest.is_ok());
        }
        // A number no two programs should share.
        Some("random") => {
            use std::hash::{BuildHasher, RandomState};
            println!("{}", RandomState::new().hash_one(0));
        }
        _ => {
            println!("child: {} words: {words:?}", words.len());
            eprintln!("child: this line is on stderr");
        }
    }
    match words.first().map(|w| w.parse::<u8>()) {
        Some(Ok(code)) => ExitCode::from(code),
        _ => {
            println!("child: the first word must be an exit code from 0 to 255");
            ExitCode::FAILURE
        }
    }
}
