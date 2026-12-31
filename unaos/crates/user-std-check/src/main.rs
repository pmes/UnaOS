// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Checks Rust's std on UnaOS from inside a Rust program: every line compares what std did with what std promises.
//!
//!   PASS   std kept its promise
//!   LACKS  std promises it, UnaOS cannot do it yet, and std said so with an error
//!   FAIL   anything else; the exit code is the number of these
//!
//!   std-check.ELF [the child program]          default /apps/std-child.ELF
//!
//! It writes only in files of its own name in the user's home folder and removes them.
#![feature(unaos_ext)]

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::unaos::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

enum Why {
    Lacks(String),
    Wrong(String),
}

impl From<String> for Why {
    fn from(s: String) -> Why {
        Why::Wrong(s)
    }
}

type Outcome = Result<(), Why>;

macro_rules! same {
    ($got:expr, $want:expr) => {{
        let (got, want) = (&$got, &$want);
        if got != want {
            return Err(Why::Wrong(format!("{} is {got:?}, not {want:?}", stringify!($got))));
        }
    }};
}

/// "Unsupported" is std's honest answer for what the system cannot do. Any other error is a broken promise.
fn said(e: io::Error) -> Why {
    let text = format!("{e} ({:?})", e.kind());
    if e.kind() == ErrorKind::Unsupported { Why::Lacks(text) } else { Why::Wrong(text) }
}

/// Why a program did not start.
fn not_started(program: &str, e: io::Error) -> Why {
    let hint = match e.kind() {
        ErrorKind::NotFound => "the file is not there: put std-child.ELF in /apps",
        ErrorKind::PermissionDenied => {
            "the kernel refused it: this user may not read the file, or programs of its volume are not trusted yet"
        }
        ErrorKind::WouldBlock => {
            "the kernel had no place for one more program or pipe, or its loader refused the file"
        }
        _ => return said(e),
    };
    Why::Wrong(format!("{program} did not start: {hint} ({e})"))
}

fn main() -> ExitCode {
    let child = std::env::args().nth(1).unwrap_or_else(|| "/apps/std-child.ELF".into());
    println!("std-check: Rust's std on {} {}", std::env::consts::OS, std::env::consts::ARCH);
    match std::env::current_dir() {
        Ok(home) => println!("std-check: in {}", home.display()),
        Err(e) => println!("std-check: NO HOME FOLDER, so the fs checks will fail: {e}"),
    }
    if let Err(e) = fs::metadata(&child) {
        println!("std-check: NO CHILD PROGRAM, so the process checks will fail: {child}: {e}");
    }

    let checks: &[(&str, &dyn Fn() -> Outcome)] = &[
        ("args: the program has a name", &args),
        ("alloc: grow, move, free", &alloc),
        ("env: set, read, remove", &env),
        ("time: Instant runs with sleep", &instant),
        ("fs: write, read_to_string", &read_back),
        ("fs: seek, append, grow, metadata", &positions),
        ("fs: create_new refuses a file that is there", &create_new),
        ("fs: read_dir lists the file", &listing),
        ("fs: rename, then remove", &rename_remove),
        ("fs: a missing file is NotFound", &|| missing(&child)),
        ("fs: rename replaces a file that is there", &rename_over),
        ("fs: a name with a line break", &line_break),
        ("fs: make and remove a folder", &folder),
        ("fs: cut a file short", &cut),
        ("fs: sync_all", &sync),
        ("process: a missing program is NotFound", &|| no_program(&child)),
        ("process: child's output, stderr with stdout", &|| child_output(&child)),
        ("process: child's input and its end", &|| child_input(&child)),
        ("process: child's exit code", &|| child_code(&child)),
        ("process: Command::output, stderr with stdout", &|| child_all(&child)),
        ("process: kill, and how it ended", &|| child_kill(&child)),
        ("process: Command::output, stderr apart", &|| child_apart(&child)),
        ("process: child inherits this program's output", &|| inherit_output(&child)),
        ("process: child inherits this program's input", &|| inherit_input(&child)),
        ("stdout: half a character is an error until it is whole", &|| half(&child)),
        ("stdout: bytes that are not text", &|| bytes(&child)),
        ("random: two programs get different hash seeds", &|| random(&child)),
        ("thread: spawn and join", &thread),
        ("net: listen", &net),
        ("time: SystemTime is after 2025", &system_time),
    ];
    let (mut passed, mut lacks, mut failed) = (0, 0, 0u8);
    for (i, (name, check)) in checks.iter().enumerate() {
        if i + 1 == checks.len() {
            // `SystemTime::now` can answer nothing but a time, so without one it can only panic.
            println!(
                "std-check: so far {passed} passed, {lacks} lacking, {failed} failed. Last, the clock."
            );
            println!(
                "std-check: if a panic ends the program here, this machine's clock was never set."
            );
        }
        match check() {
            Ok(()) => {
                passed += 1;
                println!("PASS  {name}");
            }
            Err(Why::Lacks(why)) => {
                lacks += 1;
                println!("LACKS {name}: {why}");
            }
            Err(Why::Wrong(why)) => {
                failed += 1;
                println!("FAIL  {name}: {why}");
            }
        }
    }
    println!("std-check: {passed} passed, {lacks} lacking in UnaOS, {failed} failed");
    ExitCode::from(failed)
}

const FILE: &str = "std-check.tmp";
const MOVED: &str = "std-check-2.tmp";
const TEXT: &str = "first line\nzweite Zeile: äöü €\n";

/// Removes this program's files however a check ends.
struct Clean;

impl Drop for Clean {
    fn drop(&mut self) {
        for name in [FILE, MOVED] {
            let _ = fs::remove_file(name);
        }
    }
}

/// A new name in this folder: the kernel renames only on its own file system.
fn no_rename(e: io::Error) -> Why {
    match said(e) {
        Why::Lacks(t) => {
            Why::Lacks(format!("{t}: the home folder's volume has no rename, as on FAT"))
        }
        w => w,
    }
}

fn args() -> Outcome {
    match std::env::args().next() {
        Some(name) if !name.is_empty() => Ok(()),
        other => Err(Why::Wrong(format!("argv[0] is {other:?}"))),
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

fn read_back() -> Outcome {
    let _clean = Clean;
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
    let _clean = Clean;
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

fn listing() -> Outcome {
    let _clean = Clean;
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

fn create_new() -> Outcome {
    let _clean = Clean;
    fs::write(FILE, TEXT).map_err(said)?;
    same!(File::create_new(FILE).map(drop).map_err(|e| e.kind()), Err(ErrorKind::AlreadyExists));
    same!(fs::read_to_string(FILE).map_err(said)?, TEXT);
    fs::remove_file(FILE).map_err(said)?;
    File::create_new(FILE).map(drop).map_err(no_rename)?;
    same!(fs::metadata(FILE).map_err(said)?.len(), 0);
    Ok(())
}

fn rename_remove() -> Outcome {
    let _clean = Clean;
    fs::write(FILE, TEXT).map_err(said)?;
    fs::rename(FILE, MOVED).map_err(no_rename)?;
    same!(fs::exists(FILE).map_err(said)?, false);
    same!(fs::read_to_string(MOVED).map_err(said)?, TEXT);
    fs::remove_file(MOVED).map_err(said)?;
    same!(fs::exists(MOVED).map_err(said)?, false);
    Ok(())
}

/// Whole paths, and a file that is there first, so that "not found" can mean only that.
fn missing(there: &str) -> Outcome {
    File::open(there)
        .map(drop)
        .map_err(|e| Why::Wrong(format!("{there}, to compare with: {e}")))?;
    let name = Path::new(there).with_file_name("no such file");
    same!(File::open(name).map(drop).map_err(|e| e.kind()), Err(ErrorKind::NotFound));
    Ok(())
}

fn rename_over() -> Outcome {
    let _clean = Clean;
    fs::write(FILE, TEXT).map_err(said)?;
    fs::write(MOVED, "old").map_err(said)?;
    match fs::rename(FILE, MOVED) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            same!(fs::read_to_string(FILE).map_err(said)?, TEXT);
            same!(fs::read_to_string(MOVED).map_err(said)?, "old");
            return Err(Why::Lacks(format!("{e}; both files are as they were")));
        }
        r => r.map_err(no_rename)?,
    }
    same!(fs::read_to_string(MOVED).map_err(said)?, TEXT);
    Ok(())
}

fn line_break() -> Outcome {
    const NAME: &str = "std-check\n.tmp";
    match fs::write(NAME, TEXT) {
        Err(e) if e.kind() == ErrorKind::InvalidFilename => return Err(Why::Lacks(e.to_string())),
        r => r.map_err(said)?,
    }
    let listed =
        fs::read_dir(".").map_err(said)?.flatten().filter(|e| e.file_name() == NAME).count();
    fs::remove_file(NAME).map_err(said)?;
    same!(listed, 1);
    Ok(())
}

fn folder() -> Outcome {
    fs::create_dir("std-check.dir").map_err(said)?;
    same!(fs::metadata("std-check.dir").map_err(said)?.is_dir(), true);
    fs::remove_dir("std-check.dir").map_err(said)
}

fn cut() -> Outcome {
    let _clean = Clean;
    fs::write(FILE, "0123456789").map_err(said)?;
    let f = OpenOptions::new().write(true).open(FILE).map_err(said)?;
    let r = f.set_len(4);
    same!(fs::read(FILE).map_err(said)?, if r.is_ok() { "0123" } else { "0123456789" }.as_bytes());
    r.map_err(said)
}

fn sync() -> Outcome {
    let _clean = Clean;
    let mut f = File::create(FILE).map_err(said)?;
    f.write_all(TEXT.as_bytes()).map_err(said)?;
    f.sync_all().map_err(said)
}

/// The child with `words`, no input, and both its outputs in one pipe.
fn child(program: &str, words: &[&str]) -> Command {
    let mut c = Command::new(program);
    c.args(words).stdin(Stdio::null()).stdout(Stdio::piped()).stderr_to_stdout();
    c
}

/// What a child with `words` writes.
fn read_child(program: &str, words: &[&str]) -> Result<String, Why> {
    let mut c = child(program, words).spawn().map_err(|e| not_started(program, e))?;
    let mut out = String::new();
    c.stdout.take().ok_or("no pipe".to_string())?.read_to_string(&mut out).map_err(said)?;
    Ok(out)
}

/// The same command with a program that is there first, so that "not found" can mean only that.
fn no_program(there: &str) -> Outcome {
    read_child(there, &["0"])?;
    let r = child("/apps/no-such-program", &["0"]).spawn().map(drop).map_err(|e| e.kind());
    same!(r, Err(ErrorKind::NotFound));
    Ok(())
}

const WORDS: [&str; 2] = ["7", "two words"];
const CHILD_OUT: &str = "child: 2 words: [\"7\", \"two words\"]\n";
const CHILD_ERR: &str = "child: this line is on stderr\n";

fn child_output(program: &str) -> Outcome {
    same!(read_child(program, &WORDS)?, format!("{CHILD_OUT}{CHILD_ERR}"));
    Ok(())
}

fn child_input(program: &str) -> Outcome {
    let mut c = child(program, &["0", "repeat"]);
    let mut c = c.stdin(Stdio::piped()).spawn().map_err(|e| not_started(program, e))?;
    // The pipe closes at the end of this line, which is how the child learns its input is over.
    let mut input = c.stdin.take().ok_or("no input pipe".to_string())?;
    input.write_all("eins zwei €\n".as_bytes()).map_err(said)?;
    drop(input);
    let mut out = String::new();
    c.stdout.take().ok_or("no output pipe".to_string())?.read_to_string(&mut out).map_err(said)?;
    same!(out, "child: input: \"eins zwei €\\n\"\n");
    Ok(())
}

fn child_code(program: &str) -> Outcome {
    for want in [7, 0] {
        let mut c = child(program, &[&want.to_string()]);
        let mut c = c.spawn().map_err(|e| not_started(program, e))?;
        let status = c.wait().map_err(said)?;
        same!((status.success(), status.code()), (want == 0, Some(want)));
    }
    Ok(())
}

fn child_all(program: &str) -> Outcome {
    let all = child(program, &WORDS).output().map_err(|e| not_started(program, e))?;
    same!(String::from_utf8_lossy(&all.stdout), format!("{CHILD_OUT}{CHILD_ERR}"));
    same!((all.status.code(), all.stderr.len()), (Some(7), 0));
    Ok(())
}

fn child_kill(program: &str) -> Outcome {
    let mut c = child(program, &["0", "repeat"]);
    let mut c = c.stdin(Stdio::piped()).spawn().map_err(|e| not_started(program, e))?;
    let running = c.try_wait();
    c.kill().map_err(said)?;
    same!(running.map_err(said)?.is_none(), true);
    let status = c.wait().map_err(said)?;
    same!((status.success(), status.code()), (false, None));
    Ok(())
}

fn child_apart(program: &str) -> Outcome {
    let all = Command::new(program).args(WORDS).output().map_err(|e| not_started(program, e))?;
    same!(String::from_utf8_lossy(&all.stdout), CHILD_OUT);
    same!(String::from_utf8_lossy(&all.stderr), CHILD_ERR);
    same!(all.status.code(), Some(7));
    Ok(())
}

/// Whether the line arrives where this program's own lines go is for the reader to see.
fn inherit_output(program: &str) -> Outcome {
    let mut c = Command::new(program);
    let mut c = c.args(WORDS).stdin(Stdio::null()).spawn().map_err(|e| not_started(program, e))?;
    same!(c.wait().map_err(said)?.code(), Some(7));
    Ok(())
}

/// std's default, with nothing said about stdin.
fn inherit_input(program: &str) -> Outcome {
    let status = Command::new(program).args(WORDS).status().map_err(|e| not_started(program, e))?;
    same!(status.code(), Some(7));
    Ok(())
}

fn half(program: &str) -> Outcome {
    same!(
        read_child(program, &["0", "half"])?,
        "é\nchild: half refused: true, whole written: true\n"
    );
    Ok(())
}

fn bytes(program: &str) -> Outcome {
    let mut c = child(program, &["0", "bytes"]).spawn().map_err(|e| not_started(program, e))?;
    let mut out = Vec::new();
    c.stdout.take().ok_or("no pipe".to_string())?.read_to_end(&mut out).map_err(said)?;
    let text = String::from_utf8_lossy(&out);
    if let Some(why) = text.strip_prefix("<child: refused: ") {
        return Err(Why::Lacks(why.trim_end().to_string()));
    }
    same!(out, b"<\xff>");
    Ok(())
}

fn random(program: &str) -> Outcome {
    let (a, b) = (read_child(program, &["0", "random"])?, read_child(program, &["0", "random"])?);
    same!(a.trim_end().parse::<u64>().is_ok(), true);
    same!(a == b, false);
    Ok(())
}

fn thread() -> Outcome {
    let t = std::thread::Builder::new().spawn(|| 5).map_err(said)?;
    same!(t.join().ok(), Some(5));
    Ok(())
}

fn net() -> Outcome {
    std::net::TcpListener::bind("127.0.0.1:0").map(drop).map_err(said)
}

fn system_time() -> Outcome {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?;
    same!(now.as_secs() > 1_735_689_600, true);
    Ok(())
}
