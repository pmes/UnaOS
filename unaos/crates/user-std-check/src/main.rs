// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Checks Rust's std on UnaOS from inside an ordinary Rust program: every line compares what std did with what std
//! promises, and the exit code is the number of lines that failed (0 = all passed).
//!
//!   std-check.ELF [the child program]          default /apps/std-child.ELF
//!
//! It writes only in a file of its own name in the user's home folder and removes it. A part the kernel cannot do
//! yet is a FAIL here if std promises it to every program (a child's exit code), and a pass only if std itself
//! allows "unsupported" as an answer and that is the answer given.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// `Ok` = it held. `Err` = what happened instead.
type Outcome = Result<(), String>;

macro_rules! same {
    ($got:expr, $want:expr) => {{
        let (got, want) = (&$got, &$want);
        if got != want {
            return Err(format!("{} is {got:?}, not {want:?}", stringify!($got)));
        }
    }};
}

fn said(e: io::Error) -> String {
    format!("{e} ({:?})", e.kind())
}

fn main() -> ExitCode {
    let child = std::env::args().nth(1).unwrap_or_else(|| "/apps/std-child.ELF".into());
    println!("std-check: Rust's std on {} {}", std::env::consts::OS, std::env::consts::ARCH);

    let checks: &[(&str, &dyn Fn() -> Outcome)] = &[
        ("args: the program has a name", &args),
        ("alloc: grow, move, free", &alloc),
        ("env: set, read, remove", &env),
        ("time: Instant runs with sleep", &instant),
        ("time: SystemTime is after 2025", &system_time),
        ("random: two hash seeds differ", &random),
        ("fs: write, read_to_string", &read_back),
        ("fs: seek, append, grow, metadata", &positions),
        ("fs: create_new refuses a file that is there", &create_new),
        ("fs: read_dir lists the file", &listing),
        ("fs: rename, then remove", &rename_remove),
        ("fs: a missing file is NotFound", &missing),
        ("thread: spawn says Unsupported", &no_threads),
        ("net: connect says Unsupported", &no_net),
        ("process: a missing program is NotFound", &no_program),
        ("process: child's piped output", &|| child_output(&child)),
        ("process: child's input and its end", &|| child_input(&child)),
        ("process: child's exit code", &|| child_status(&child)),
        ("process: Command::output", &|| child_all(&child)),
    ];
    let mut failed = 0u8;
    for (name, check) in checks {
        match check() {
            Ok(()) => println!("PASS  {name}"),
            Err(why) => {
                failed += 1;
                println!("FAIL  {name}: {why}");
            }
        }
    }
    // Whatever a failed check left behind.
    for name in [FILE, MOVED] {
        let _ = fs::remove_file(name);
    }
    println!("std-check: {} passed, {failed} failed", checks.len() - failed as usize);
    ExitCode::from(failed)
}

const FILE: &str = "std-check.tmp";
const MOVED: &str = "std-check-2.tmp";
const TEXT: &str = "first line\nzweite Zeile: äöü €\n";

fn args() -> Outcome {
    match std::env::args().next() {
        Some(name) if !name.is_empty() => Ok(()),
        other => Err(format!("argv[0] is {other:?}")),
    }
}

fn alloc() -> Outcome {
    let mut all: Vec<Vec<u32>> = Vec::new();
    for i in 0..200u32 {
        all.push((0..i * 7).collect());
    }
    all.retain(|v| v.len() % 2 == 0);
    let mut big: Vec<u8> = vec![1; 3 << 20];
    big.resize(5 << 20, 2);
    same!(big.iter().map(|&b| b as u64).sum::<u64>(), (3u64 << 20) + (4 << 20));
    for v in &all {
        same!(v.iter().enumerate().all(|(i, &x)| i as u32 == x), true);
    }
    same!(all.len(), 100);
    Ok(())
}

fn env() -> Outcome {
    // SAFETY: this program has one thread.
    unsafe { std::env::set_var("STD_CHECK", "a value") };
    same!(std::env::var("STD_CHECK"), Ok("a value".to_string()));
    // SAFETY: as above.
    unsafe { std::env::remove_var("STD_CHECK") };
    same!(std::env::var_os("STD_CHECK"), None);
    Ok(())
}

fn instant() -> Outcome {
    let start = Instant::now();
    std::thread::sleep(Duration::from_millis(30));
    let took = start.elapsed();
    // Not less than asked, give or take the clock's one-millisecond step.
    same!(took >= Duration::from_millis(29), true);
    Ok(())
}

fn system_time() -> Outcome {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?;
    same!(now.as_secs() > 1_735_689_600, true);
    Ok(())
}

fn random() -> Outcome {
    use std::hash::{BuildHasher, RandomState};
    // One RandomState's keys are the thread's plus one, so this shows only that hashing is seeded and alive.
    same!(RandomState::new().hash_one(1) == RandomState::new().hash_one(1), false);
    Ok(())
}

fn read_back() -> Outcome {
    fs::write(FILE, TEXT).map_err(said)?;
    same!(fs::read_to_string(FILE).map_err(said)?, TEXT);
    // More than one kernel call's worth.
    let big: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(FILE, &big).map_err(said)?;
    same!(fs::read(FILE).map_err(said)? == big, true);
    fs::write(FILE, TEXT).map_err(said)?;
    same!(fs::read_to_string(FILE).map_err(said)?, TEXT);
    Ok(())
}

fn positions() -> Outcome {
    fs::write(FILE, "0123456789").map_err(said)?;
    let mut f = OpenOptions::new().read(true).write(true).open(FILE).map_err(said)?;
    f.seek(SeekFrom::Start(4)).map_err(said)?;
    f.write_all(b"XY").map_err(said)?;
    let mut rest = String::new();
    f.read_to_string(&mut rest).map_err(said)?;
    same!(rest, "6789");
    f.seek(SeekFrom::End(2)).map_err(said)?;
    f.write_all(b"!").map_err(said)?;
    same!(fs::read(FILE).map_err(said)?, b"0123XY6789\0\0!");
    let mut a = OpenOptions::new().append(true).open(FILE).map_err(said)?;
    a.write_all(b"end").map_err(said)?;
    same!(fs::metadata(FILE).map_err(said)?.len(), 16);
    f.set_len(0).map_err(said)?;
    let m = f.metadata().map_err(said)?;
    same!((m.len(), m.is_file(), m.is_dir()), (0, true, false));
    Ok(())
}

fn create_new() -> Outcome {
    fs::write(FILE, TEXT).map_err(said)?;
    same!(File::create_new(FILE).map(drop).map_err(|e| e.kind()), Err(ErrorKind::AlreadyExists));
    same!(fs::read_to_string(FILE).map_err(said)?, TEXT);
    fs::remove_file(FILE).map_err(said)?;
    File::create_new(FILE).map(drop).map_err(said)?;
    same!(fs::metadata(FILE).map_err(said)?.len(), 0);
    Ok(())
}

fn listing() -> Outcome {
    fs::write(FILE, TEXT).map_err(said)?;
    let mut found = 0;
    for entry in fs::read_dir(".").map_err(said)? {
        let entry = entry.map_err(said)?;
        if entry.file_name() == FILE {
            found += 1;
            same!(entry.file_type().map_err(said)?.is_file(), true);
            same!(entry.metadata().map_err(said)?.len(), TEXT.len() as u64);
        }
    }
    same!(found, 1);
    Ok(())
}

fn rename_remove() -> Outcome {
    fs::write(FILE, TEXT).map_err(said)?;
    fs::rename(FILE, MOVED).map_err(said)?;
    same!(Path::new(FILE).exists(), false);
    same!(fs::read_to_string(MOVED).map_err(said)?, TEXT);
    fs::remove_file(MOVED).map_err(said)?;
    same!(fs::exists(MOVED).map_err(said)?, false);
    Ok(())
}

fn missing() -> Outcome {
    same!(fs::read("no such file").map_err(|e| e.kind()), Err(ErrorKind::NotFound));
    Ok(())
}

fn no_threads() -> Outcome {
    let r = std::thread::Builder::new().spawn(|| ()).map(drop).map_err(|e| e.kind());
    same!(r, Err(ErrorKind::Unsupported));
    Ok(())
}

fn no_net() -> Outcome {
    let r = std::net::TcpStream::connect("127.0.0.1:1").map(drop).map_err(|e| e.kind());
    same!(r, Err(ErrorKind::Unsupported));
    Ok(())
}

fn no_program() -> Outcome {
    let r = Command::new("/apps/no-such-program").spawn().map(drop).map_err(|e| e.kind());
    same!(r, Err(ErrorKind::NotFound));
    Ok(())
}

const CHILD_SAID: &str = "child: 2 words: [\"7\", \"two words\"]\n";

fn child_output(program: &str) -> Outcome {
    let mut child = Command::new(program)
        .args(["7", "two words"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(said)?;
    let mut out = String::new();
    child.stdout.take().ok_or("no pipe")?.read_to_string(&mut out).map_err(said)?;
    same!(out, CHILD_SAID);
    Ok(())
}

fn child_input(program: &str) -> Outcome {
    let mut child = Command::new(program)
        .args(["0", "repeat"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(said)?;
    // The pipe closes at the end of this line, which is how the child learns its input is over.
    child
        .stdin
        .take()
        .ok_or("no input pipe")?
        .write_all("eins zwei €\n".as_bytes())
        .map_err(said)?;
    let mut out = String::new();
    child.stdout.take().ok_or("no output pipe")?.read_to_string(&mut out).map_err(said)?;
    same!(out, "child: 2 words: [\"0\", \"repeat\"]\nchild: input: \"eins zwei €\\n\"\n");
    Ok(())
}

fn child_status(program: &str) -> Outcome {
    let status = Command::new(program).args(["7", "two words"]).status().map_err(said)?;
    same!((status.success(), status.code()), (false, Some(7)));
    Ok(())
}

fn child_all(program: &str) -> Outcome {
    let all = Command::new(program).args(["7", "two words"]).output().map_err(said)?;
    same!(String::from_utf8_lossy(&all.stdout), CHILD_SAID);
    same!((all.status.code(), all.stderr.len()), (Some(7), 0));
    Ok(())
}
