// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The program `std-check` starts. It says which words it was given, repeats its input if the second word is
//! `repeat`, and ends with the first word as its exit code.

use std::process::ExitCode;

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    println!("child: {} words: {words:?}", words.len());
    if words.get(1).is_some_and(|w| w == "repeat") {
        match std::io::read_to_string(std::io::stdin()) {
            Ok(text) => println!("child: input: {text:?}"),
            Err(e) => println!("child: input not read: {e}"),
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
