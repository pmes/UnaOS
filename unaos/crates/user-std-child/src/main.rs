// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The program `std-check` starts. The first word is the exit code it ends with, the second what it does before.

use std::io::{Write, stderr, stdin, stdout};
use std::process::ExitCode;
use std::time::Duration;

/// The exit code when there is no second thread to end the program.
const NO_THREAD: u8 = 99;

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let code = words.first().and_then(|w| w.parse::<u8>().ok());
    match words.get(1).map(String::as_str) {
        // Its input, once it has ended.
        Some("repeat") => match std::io::read_to_string(stdin()) {
            Ok(text) => println!("child: input: {text:?}"),
            Err(e) => println!("child: input not read: {e}"),
        },
        // Bytes that are not text.
        Some("bytes") => {
            let done = stdout().write_all(b"<\xff\x04>\n").and_then(|()| stdout().flush());
            done.expect("bytes not written");
        }
        // More than a pipe holds, on both outputs in turn.
        Some("loud") => {
            for _ in 0..64 {
                stderr().write_all(&[b'e'; 4096]).expect("stderr");
                stdout().write_all(&[b'o'; 4096]).expect("stdout");
            }
        }
        // What it was started with.
        Some("where") => {
            println!("var: {:?}", std::env::var("STD_CHECK"));
            println!("other: {:?}", std::env::var("STD_CHECK_2"));
            println!("folder: {:?}", std::env::current_dir().map_err(|e| e.kind()));
            println!("program: {:?}", std::env::current_exe().map_err(|e| e.kind()));
        }
        // How many words, and how long they are together.
        Some("count") => println!("{} {}", words.len(), words.concat().len()),
        // A number no two programs should share.
        Some("random") => {
            use std::hash::{BuildHasher, RandomState};
            println!("{}", RandomState::new().hash_one(0));
        }
        // The end of the program is asked for by a thread that is not the first.
        Some("exit") => {
            let end = move || std::process::exit(code.unwrap_or(1).into());
            if std::thread::Builder::new().spawn(end).is_err() {
                return ExitCode::from(NO_THREAD);
            }
            std::thread::sleep(Duration::from_secs(20));
            println!("child: still here");
        }
        _ => {
            println!("child: {} words: {words:?}", words.len());
            eprintln!("child: this line is on stderr");
        }
    }
    match code {
        Some(code) => ExitCode::from(code),
        None => {
            println!("child: the first word must be an exit code from 0 to 255");
            ExitCode::FAILURE
        }
    }
}
