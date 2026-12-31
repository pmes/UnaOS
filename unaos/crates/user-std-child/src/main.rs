// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The program `std-check` starts. The first word is the exit code it ends with, the second what it does before.

use std::fs::File;
use std::io::{Read, Write, stderr, stdin, stdout};
use std::mem::ManuallyDrop;
use std::os::unaos::io::FromRawHandle;
use std::process::ExitCode;
use std::time::Duration;

/// The exit code when there is no second thread to end the program.
const NO_THREAD: u8 = 99;

/// This program's handle `n`, if there is one, until the program ends.
fn handle(n: u64) -> ManuallyDrop<File> {
    // SAFETY: nobody closes it, and nobody here thinks that it is his alone.
    ManuallyDrop::new(unsafe { File::from_raw_handle(n) })
}

/// `SYS_STOP_HANDLE`, which std does not use.
fn stop_handle() -> std::io::Result<ManuallyDrop<File>> {
    let r: i64;
    // SAFETY: no memory, and the registers are the ones the kernel does not keep.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") 85u64 => r, lateout("rdi") _, lateout("rsi") _, lateout("rdx") _,
            lateout("rcx") _, lateout("r8") _, lateout("r9") _, lateout("r10") _, lateout("r11") _, options(nostack))
    };
    // SAFETY: as above; the kernel keeps all but x0.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        core::arch::asm!("svc #0", in("x8") 85u64, lateout("x0") r, options(nostack))
    };
    if r < 0 { Err(std::io::Error::from_raw_os_error(-r as i32)) } else { Ok(handle(r as u64)) }
}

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
        // Which handles it has beside the first three. Then from the one to the other.
        Some("handles") => {
            let open: Vec<u64> = (3..1024).filter(|&n| handle(n).metadata().is_ok()).collect();
            println!("open: {open:?}");
            let number = |i: usize| words[i].parse().expect("a handle's number");
            let done = std::io::copy(&mut &*handle(number(2)), &mut &*handle(number(3)));
            done.expect("not copied");
        }
        // Wants to know when it is asked to stop, twice.
        Some("stop") => match stop_handle() {
            Ok(h) => {
                println!("ready");
                for _ in 0..2 {
                    let mut record = [0; 8];
                    (&*h).read_exact(&mut record).expect("no record");
                    println!("asked: {}", u64::from_le_bytes(record));
                }
            }
            Err(e) => println!("{e} ({:?})", e.kind()),
        },
        // Holds a file's lock until its input ends.
        Some("lock") => {
            let f = File::open(&words[2]).expect("no file");
            f.lock().expect("no lock");
            println!("locked");
            std::io::read_to_string(stdin()).expect("input");
            // Not closed, not unlocked: the end of the program does it.
            std::mem::forget(f);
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
