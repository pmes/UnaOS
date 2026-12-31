// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Panics that unwind, and backtraces, on UnaOS's std. `std-unwind` runs the checks; the last four start this program again with a
//! word, because what they show ends a program.
//!
//!   std-unwind.ELF [without-98]
//!
//! `without-98` is for a kernel that cannot map a file: there a full backtrace has addresses and no names,
//! and a short one, which leaves out what has no name, has nothing.

use std::hint::black_box;
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any, resume_unwind};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// Writes its name into a list when it is dropped.
struct Note<'a>(&'static str, &'a Mutex<Vec<&'static str>>);

impl Drop for Note<'_> {
    fn drop(&mut self) {
        self.1
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(self.0);
    }
}

#[inline(never)]
fn deep(n: usize, dropped: &AtomicUsize) -> usize {
    struct Count<'a>(&'a AtomicUsize);
    impl Drop for Count<'_> {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let _count = Count(dropped);
    if n == 0 {
        panic!("at the bottom")
    }
    black_box(deep(black_box(n - 1), dropped)) + 1
}

// A function whose frame is described by a DWARF expression, as C compilers do for one that realigns its stack. It
// saves a register that is its caller's (rbx, x19), gives it another value, and calls `f`.
#[cfg(target_arch = "x86_64")]
std::arch::global_asm!(
    ".globl expression_frame",
    ".type expression_frame, @function",
    "expression_frame:",
    ".cfi_startproc",
    "push rbp",
    ".cfi_def_cfa_offset 16",
    ".cfi_offset rbp, -16",
    "mov rbp, rsp",
    ".cfi_def_cfa_register rbp",
    "push rbx",
    ".cfi_offset rbx, -24",
    "sub rsp, 8",
    // CFA = rbp + 16: DW_CFA_def_cfa_expression, 2 bytes, DW_OP_breg6 16.
    ".cfi_escape 0x0f, 0x02, 0x76, 0x10",
    "xor ebx, ebx",
    "call rdi",
    "add rsp, 8",
    "pop rbx",
    "pop rbp",
    ".cfi_def_cfa rsp, 8",
    "ret",
    ".cfi_endproc",
    ".size expression_frame, . - expression_frame",
);
#[cfg(target_arch = "aarch64")]
std::arch::global_asm!(
    ".globl expression_frame",
    ".type expression_frame, @function",
    "expression_frame:",
    ".cfi_startproc",
    "stp x29, x30, [sp, #-32]!",
    ".cfi_def_cfa_offset 32",
    ".cfi_offset x29, -32",
    ".cfi_offset x30, -24",
    "str x19, [sp, #16]",
    ".cfi_offset x19, -16",
    "mov x29, sp",
    // CFA = x29 + 32: DW_CFA_def_cfa_expression, 2 bytes, DW_OP_breg29 32.
    ".cfi_escape 0x0f, 0x02, 0x8d, 0x20",
    "mov x19, xzr",
    "blr x0",
    "ldr x19, [sp, #16]",
    ".cfi_def_cfa sp, 32",
    "ldp x29, x30, [sp], #32",
    ".cfi_def_cfa_offset 0",
    ".cfi_restore x19",
    ".cfi_restore x29",
    ".cfi_restore x30",
    "ret",
    ".cfi_endproc",
    ".size expression_frame, . - expression_frame",
);

unsafe extern "C-unwind" {
    fn expression_frame(f: extern "C-unwind" fn());
}

extern "C-unwind" fn panics() {
    panic!("through a foreign frame");
}

extern "C" fn no_panic_may_leave() {
    panic!("inside extern \"C\"");
}

struct PanicsInDrop;

impl Drop for PanicsInDrop {
    fn drop(&mut self) {
        panic!("a second panic, while unwinding");
    }
}

/// Where `traced` panics.
const TRACED: u32 = line!() + 3;
#[inline(never)]
fn traced(n: usize) -> usize {
    panic!("traced {n}")
}

/// Whether a backtrace has this function of this program, and this line under it.
fn shows(trace: &str, function: &str, line: u32) -> bool {
    let place = format!("main.rs:{line}:");
    let mut lines = trace.lines();
    lines.any(|l| l.contains(function)) && lines.next().is_some_and(|l| l.contains(&place))
}

fn only_addresses(trace: &str) -> bool {
    trace.contains("- <unknown>") && !trace.contains("             at ")
}

fn text(e: &(dyn std::any::Any + Send)) -> &str {
    e.downcast_ref::<&str>()
        .copied()
        .or(e.downcast_ref::<String>().map(|s| &**s))
        .unwrap_or("")
}

/// Starts this program again with a word and a `RUST_BACKTRACE`. Its output, and whether it ended well.
fn again(word: &str, trace: &str) -> (String, std::process::ExitStatus) {
    let me = std::env::args().next().unwrap();
    let o = Command::new(me)
        .arg(word)
        .env("RUST_BACKTRACE", trace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();
    let o = o.unwrap();
    (
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr),
        o.status,
    )
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("cross") => {
            let r = catch_unwind(|| no_panic_may_leave());
            println!("CAUGHT {}", r.is_err());
            return;
        }
        Some("twice") => {
            let r = catch_unwind(|| {
                let _p = PanicsInDrop;
                panic!("the first panic");
            });
            println!("CAUGHT {}", r.is_err());
            return;
        }
        Some("traced") => {
            let t = thread::spawn(|| black_box(traced(black_box(1))));
            let _ = t.join();
            black_box(traced(black_box(2)));
        }
        Some("uncaught") => {
            let list = Mutex::new(Vec::new());
            struct Say<'a>(#[allow(dead_code)] Note<'a>);
            impl Drop for Say<'_> {
                fn drop(&mut self) {
                    println!("DROPPED");
                }
            }
            let _say = Say(Note("main", &list));
            panic!("out of main");
        }
        _ => {}
    }

    let mut failed = 0;
    let mut check = |what: &str, ok: bool| {
        println!("{} {what}", if ok { "PASS" } else { "FAIL" });
        failed += u32::from(!ok);
    };

    let r = catch_unwind(|| panic!("number {}", black_box(7)));
    check(
        "a panic in main is caught, with its text",
        text(&*r.unwrap_err()) == "number 7",
    );

    let r = catch_unwind(|| panic_any(42u64));
    check(
        "a panic with a value",
        r.unwrap_err().downcast_ref::<u64>() == Some(&42),
    );

    let list = Mutex::new(Vec::new());
    let r = catch_unwind(AssertUnwindSafe(|| {
        let _a = Note("a", &list);
        let inner = catch_unwind(AssertUnwindSafe(|| {
            let _b = Note("b", &list);
            let _c = Note("c", &list);
            panic!("carried on");
        }));
        list.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push("caught");
        resume_unwind(inner.unwrap_err());
    }));
    check(
        "resumed, the same panic arrives",
        text(&*r.unwrap_err()) == "carried on",
    );
    let order = list.into_inner().unwrap_or_else(|e| e.into_inner());
    check(
        "destructors run in order, inner catch first",
        order == ["c", "b", "caught", "a"],
    );

    let dropped = AtomicUsize::new(0);
    let r = catch_unwind(AssertUnwindSafe(|| deep(1000, &dropped)));
    check(
        "1001 frames, each with a destructor",
        r.is_err() && dropped.into_inner() == 1001,
    );

    // From here on without the message, which would come out thousands of times.
    std::panic::set_hook(Box::new(|_| {}));

    // Values the compiler likes to keep in registers must be back after the catch.
    let (mut sum, mut half) = (black_box(1u64), black_box(0.5f64));
    for i in 0..1000u64 {
        // SAFETY: it only calls `panics`.
        let r = catch_unwind(|| unsafe { expression_frame(panics) });
        sum = sum.wrapping_mul(31).wrapping_add(i + u64::from(r.is_err()));
        half += 0.25;
    }
    let want = (0..1000u64).fold(1u64, |s, i| s.wrapping_mul(31).wrapping_add(i + 1));
    check(
        "1000 times through a frame with a DWARF expression",
        sum == want && half == 250.5,
    );

    let r = thread::Builder::new()
        .name("worker".into())
        .spawn(|| panic!("in a thread"))
        .unwrap()
        .join();
    check(
        "a panic in a thread comes out of join",
        r.is_err_and(|e| text(&*e) == "in a thread"),
    );

    let lock = Arc::new(Mutex::new(0));
    let held = lock.clone();
    let _ = thread::spawn(move || {
        let _guard = held.lock().unwrap();
        panic!("with the lock held");
    })
    .join();
    check(
        "a lock held by it is poisoned, not stuck",
        lock.lock().is_err(),
    );

    let dropped = AtomicUsize::new(0);
    let caught: usize = thread::scope(|s| {
        let work = |t: usize| {
            let dropped = &dropped;
            move || {
                (0..200)
                    .filter(|i| {
                        catch_unwind(AssertUnwindSafe(|| deep((t + i) % 20, dropped))).is_err()
                    })
                    .count()
            }
        };
        let threads: Vec<_> = (0..8).map(|t| s.spawn(work(t))).collect();
        threads.into_iter().map(|t| t.join().unwrap()).sum()
    });
    let want: usize = (0..8usize)
        .flat_map(|t| (0..200).map(move |i| (t + i) % 20 + 1))
        .sum();
    check(
        "8 threads at once, 200 panics each",
        caught == 1600 && dropped.into_inner() == want,
    );

    let names = std::env::args().nth(1).as_deref() != Some("without-98");
    let trace = std::backtrace::Backtrace::force_capture();
    let trace = if names { format!("{trace}") } else { format!("{trace:#}") };
    check(
        "a backtrace has names and lines",
        if names {
            shows(&trace, "main", line!() - 5)
        } else {
            only_addresses(&trace)
        },
    );
    let (out, status) = again("traced", if names { "1" } else { "full" });
    let parts: Vec<&str> = out.split("traced 2").collect();
    check(
        "RUST_BACKTRACE: a panic shows where it was, in a thread and in main",
        status.code() == Some(101)
            && parts.len() == 2
            && parts.iter().all(|p| {
                if names {
                    shows(p, "std_unwind::traced", TRACED)
                } else {
                    only_addresses(p)
                }
            }),
    );
    // For the eye. Without the calls to open and map its own file (98, 100, 101, 104, 108, 117) a program has only
    // addresses to show.
    print!("{trace}{out}");

    let (out, status) = again("cross", "0");
    check(
        "a panic does not leave extern \"C\"",
        !status.success() && status.code() != Some(101) && !out.contains("CAUGHT"),
    );
    let (out, status) = again("twice", "0");
    check(
        "a second panic while unwinding ends the program",
        !status.success() && !out.contains("CAUGHT"),
    );
    let (out, status) = again("uncaught", "0");
    check(
        "out of main: destructors, then exit code 101",
        status.code() == Some(101) && out.contains("DROPPED"),
    );

    println!(
        "{}",
        if failed == 0 {
            "std-unwind: ALL PASS"
        } else {
            "std-unwind: NOT AS EXPECTED"
        }
    );
    std::process::exit(failed as i32);
}
