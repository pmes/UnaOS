// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! Two threads of Rust's std, each in one C function on LLVM's C library, and a thread of the C library's own.
//! With the feature `cxx`, C++ on LLVM's libc++ on the same two threads.
use std::ffi::c_int;
use std::{cell::Cell, thread};

unsafe extern "C" {
    safe fn c_work(id: c_int) -> c_int;
    safe fn c_own_thread(id: c_int) -> c_int;
    safe fn c_total() -> c_int;
}

#[cfg(feature = "cxx")]
unsafe extern "C" {
    safe fn cxx_work(id: c_int) -> c_int;
    safe fn cxx_calls() -> c_int;
}

struct Loud(Cell<i32>);
impl Drop for Loud {
    fn drop(&mut self) {
        println!("Rust: the thread-local value {} is dropped", self.0.get());
    }
}
thread_local!(static MINE: Loud = const { Loud(Cell::new(0)) });

fn main() {
    println!("Rust: main, {} words, variable HOME {:?}", std::env::args().count(), std::env::var_os("HOME"));
    let threads = [1, 2].map(|id| {
        thread::spawn(move || {
            MINE.with(|m| m.0.set(id));
            let text = format!("from Rust's allocator, {id}");
            let r = c_work(id);
            #[cfg(feature = "cxx")]
            let r = r + 100 * cxx_work(id);
            assert_eq!(MINE.with(|m| m.0.get()), id);
            assert_eq!(text, format!("from Rust's allocator, {id}"));
            r
        })
    });
    let answers = threads.map(|t| t.join().unwrap());
    let own = c_own_thread(3);
    let main = c_work(4);
    println!("Rust: C answered {answers:?} {own} {main}, total {}", c_total());
    let caught = std::panic::catch_unwind(|| panic!("a panic with C in the program")).is_err();
    let right = answers == [0, 0] && own == 0 && main == 0 && c_total() == 40000 && caught;
    #[cfg(feature = "cxx")]
    let right = {
        let (main, calls) = (cxx_work(5), cxx_calls());
        println!("Rust: C++ answered {main}, calls {calls}");
        right && main == 0 && calls == 3
    };
    println!("Rust: {}", if right { "all right" } else { "WRONG" });
    std::process::exit(if right { 0 } else { 1 });
}
