// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Checks Rust's std on UnaOS from inside a Rust program: every line compares what std did with what std promises.
//!
//!   PASS   std kept its promise
//!   LACKS  UnaOS cannot do it yet: the check is under a piece in `PIECES` that the kernel does not have, and std
//!          refused with exactly the error known for that
//!   FAIL   anything else, any other "unsupported" too
//!   NOT RUN  there is nothing here to check it on, and why: neither good nor bad
//!
//! The run is good, and the exit code 0, only if nothing failed and exactly the known checks lacked. When the kernel
//! learns a piece, its `false` becomes `true`: until then the check says that it passed against the list.
//!
//!   std-check.ELF [the child program] [what the kernel has]
//!
//! The child is /apps/std-child.ELF if none is named. What the kernel has is `all`, `none`, or the numbers that begin
//! the lines of `PIECES`, such as `82,91,95`; without it the table's own `true` and `false` count.
//!
//! What it writes is in the kernel's folder for temporary files, under names nobody had, and it removes it again. If the
//! kernel names no such folder it is in the home of the user who is signed in. With neither, the checks that write are
//! NOT RUN.

#![feature(dirfd, gethostname, rename_noreplace)]

use std::cell::Cell;
use std::collections::hash_map::RandomState;
use std::fs::{self, Dir, File, OpenOptions, TryLockError};
use std::hash::BuildHasher;
use std::io::{self, BufRead, BufReader, ErrorKind, IsTerminal, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::os::unaos::fs::{MetadataExt, volume_stat};
use std::os::unaos::io::{FromRawHandle, HandleExt, IntoRawHandle, OwnedHandle};
use std::os::unaos::process::{ChildExt, CommandExt};
use std::os::unaos::time::wall_clock_is_set;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Barrier, Condvar, Mutex, OnceLock, RwLock, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The kernel's pieces: its calls, whether the kernel this list is for has them, and the checks that need them.
/// Without `SYS_THREAD_PTR` (90) no program of std starts at all.
const PIECES: &[(&str, bool, &[&str])] = &[
    ("82 how a child ended", false, &[CODE, KILL, EXIT, OUTPUT, LOUD, INHERIT, NULL, TO_FILE, WHERE, STOP, NET_CHILD]),
    ("83 start a program", false, CHILDREN),
    ("83+ and give it more than three handles", false, &[HANDLES]),
    ("84 pipe", false, &[PIPE, NO_PROGRAM, INPUT, KILL, OUTPUT, LOUD, BYTES, RANDOM, WHERE, MANY, HANDLES, STOP, HOLD, NO_WAIT]),
    ("85 be asked to stop", false, &[STOP]),
    ("86 ask a child to stop", false, &[STOP]),
    ("87 rename to a new name only", false, &[RENAME_NEW]),
    ("88 size of the console", false, &[CONSOLE]),
    ("89 wait for several", false, &[OUTPUT, LOUD, WHERE, NET_TIME]),
    ("91 and 93 threads", false, THREADS),
    ("92 wait on a word", false, &[WAIT]),
    ("94 numbers", false, &[CPUS]),
    ("95 to 97 memory", false, &[THREAD, TLS, DETACH, SYNC, CHANNEL, BIG, EXIT]),
    ("99 the machine's name", false, &[HOST]),
    ("100 to 105, 108 files", false, FILES),
    ("104+ and whose a file is", false, &[OWNER]),
    ("106 set the length", false, &[CUT]),
    ("107 to the disk", false, &[TO_DISK]),
    ("109 a second handle", false, &[CLONE, TO_FILE, LOCK, NO_WAIT, NET_CHILD]),
    ("110 list a folder", false, &[LIST, FOLDERS]),
    ("111 and 112 folders", false, &[LIST, RENAME_NEW, FOLDERS, TIMES, DIR, DIR_REMOVE]),
    ("113 rename", false, &[RENAME, REPLACE, DIR]),
    ("114 remove", false, &[FOLDERS, RENAME, RENAME_NEW, NEW, LOCK]),
    ("115 and 116 current folder", false, &[CHDIR, WHERE]),
    ("117 what a program was started with", false, &[EXE, WHERE, MANY]),
    ("118 lock a file", false, &[LOCK, HOLD]),
    ("119 set a file's times", false, &[TIMES]),
    ("120 not wait", false, &[NO_WAIT, NET_TIME]),
    ("121 to 129 sockets", false, NETS),
    ("130 their options", false, &[NET_TIME, NET_OPTIONS]),
    ("131 groups of machines", false, &[NET_GROUP]),
    ("132 names of machines", false, &[NET_NAMES]),
    ("140 open from a folder's handle", false, &[DIR]),
    ("141 look from there", false, &[DIR_STAT]),
    ("142 remove from there", false, &[DIR_REMOVE]),
    ("143 make a folder from there", false, &[DIR_MAKE]),
    ("144 rename from there", false, &[DIR_RENAME]),
    ("145 what a volume holds", false, &[VOLUME]),
];

const NO_CALL: &str = "this kernel does not have the call (os error 38) (Unsupported)";
/// The kernel knows no request of that length.
const NO_REQUEST: &str = "invalid argument (os error 22) (InvalidInput)";
/// A list is refused memory as a whole, without the kernel's reason.
const NO_ROOM: &str = "memory allocation failed because the memory allocator returned an error";
/// What the child itself says when it cannot find out.
const NOT_TOLD: &str = "the child was not told";
const NO_OWNER: &str = "nothing is said of an owner";
/// The reasons not to run a check.
const NO_PLACE: &str = "the kernel names no folder for temporary files, and nobody is signed in";
const NO_TEMP: &str = "the kernel names no folder for temporary files";
const NO_CLOCK: &str = "this machine's clock is not set yet";
const NOT_X86: &str = "this processor is no x86";

fn has(piece: &str, table: bool) -> bool {
    match std::env::args().nth(2).as_deref() {
        None => table,
        Some("all") => true,
        Some(list) => list.split(',').any(|n| piece.split(' ').next() == Some(n)),
    }
}

/// The error this check is known to end with here, if it is.
fn known(check: &str) -> Option<&'static str> {
    let lacks = |n: &str| {
        PIECES.iter().any(|(piece, table, checks)| {
            let named = n.is_empty() || piece.split(' ').next() == Some(n);
            checks.contains(&check) && named && !has(piece, *table)
        })
    };
    let there =
        |n: &str| PIECES.iter().any(|(p, table, _)| p.split(' ').next() == Some(n) && has(p, *table));
    match check {
        _ if !lacks("") => None,
        // `remove_dir_all` takes files away by name only if it cannot do so from the folder's handle.
        FOLDERS if there("140") && there("142") && !["100", "110", "111"].iter().any(|n| lacks(n)) => None,
        BIG => Some(NO_ROOM),
        WHERE if !["82", "83", "84", "89", "100"].iter().any(|n| lacks(n)) => Some(NOT_TOLD),
        HANDLES if !["83", "84", "100"].iter().any(|n| lacks(n)) => Some(NO_REQUEST),
        MANY if !["83", "84", "100"].iter().any(|n| lacks(n)) => Some(NOT_TOLD),
        OWNER if !lacks("100") => Some(NO_OWNER),
        _ => Some(NO_CALL),
    }
}

/// An error in the words that are compared.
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

/// Why a program did not start.
fn not_started(program: &str, e: io::Error) -> String {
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
    format!("{program} did not start: {hint} ({e})")
}

const BIG: &str = "alloc: 100 MiB at once";
const CPUS: &str = "thread: available_parallelism";
const WAIT: &str = "sync: the kernel waits on a word";
const THREAD: &str = "thread: spawn and join";
const TLS: &str = "thread: each has its own thread_local, dropped at its end";
const DETACH: &str = "thread: one that nobody joins";
const SYNC: &str = "sync: Mutex, RwLock, Condvar, Barrier";
const CHANNEL: &str = "sync: channel and park, with a timeout";
const NEW: &str = "fs: create_new refuses a file that is there";
const LIST: &str = "fs: read_dir";
const RENAME: &str = "fs: rename, then remove";
const REPLACE: &str = "fs: rename replaces a file that is there";
const RENAME_NEW: &str = "fs: rename_noreplace, which replaces nothing";
const OWNER: &str = "fs: whose a file is";
const FOLDERS: &str = "fs: make and remove folders";
const DIR: &str = "fs: a folder's handle follows the folder";
const DIR_STAT: &str = "fs: metadata from a folder's handle";
const DIR_REMOVE: &str = "fs: remove from a folder's handle";
const DIR_MAKE: &str = "fs: make a folder from a folder's handle";
const DIR_RENAME: &str = "fs: rename from one folder's handle to another's";
const VOLUME: &str = "fs: how much a volume holds";
const CUT: &str = "fs: cut a file short";
const TO_DISK: &str = "fs: sync_all";
const CLONE: &str = "fs: try_clone shares the position";
const LOCK: &str = "fs: locks, shared and not, and whose they are";
const TIMES: &str = "fs: set the times of a file and a folder";
const TEMP: &str = "env: temp_dir is there and nobody else's";
const READ: &str = "fs: write, read_to_string";
const SEEK: &str = "fs: seek, append, grow, metadata";
const MISSING: &str = "fs: a missing file is NotFound";
const CHDIR: &str = "env: set_current_dir";
const EXE: &str = "env: current_exe, and its file names no system";
const CONSOLE: &str = "io: the size of a terminal, and of a file";
const HOST: &str = "net: the machine has a name";
const PIPE: &str = "io: pipe";
const NO_WAIT: &str = "io: a pipe that does not wait";
const NO_PROGRAM: &str = "process: a missing program is NotFound";
const CODE: &str = "process: child's exit code";
const INPUT: &str = "process: child's input and its end";
const KILL: &str = "process: kill, and how it ended";
const EXIT: &str = "process: exit from a second thread";
const OUTPUT: &str = "process: Command::output, stderr apart";
const LOUD: &str = "process: more output than two pipes hold";
const INHERIT: &str = "process: child inherits all three";
const NULL: &str = "process: child with no outputs";
const TO_FILE: &str = "process: child's outputs in one file";
const WHERE: &str = "process: child's variables, folder and program";
const BYTES: &str = "process: bytes that are not text";
const MANY: &str = "process: more words than a page holds, and too many";
const HANDLES: &str = "process: child gets two more handles, and no others";
const STOP: &str = "process: ask a child to stop";
const HOLD: &str = "process: wait for a lock that a child holds until it ends";
const RANDOM: &str = "random: two programs get different hash seeds";
const TCP4: &str = "net: TCP in this machine, IPv4";
const TCP6: &str = "net: TCP in this machine, IPv6";
const REFUSED: &str = "net: a closed port, a port in use, another machine's address";
const UDP: &str = "net: UDP, datagrams whole, empty, cut short";
const NET_TIME: &str = "net: timeouts, and not waiting";
const NET_OPTIONS: &str = "net: options";
const NET_GROUP: &str = "net: a group, joined and left";
const NET_NAMES: &str = "net: localhost has a name";
const NET_CHILD: &str = "net: a child answers on a connection";

const THREADS: &[&str] = &[THREAD, TLS, DETACH, SYNC, CHANNEL, EXIT];
const FILES: &[&str] = &[
    TEMP, READ, SEEK, NEW, LIST, RENAME, REPLACE, FOLDERS, CUT, TO_DISK, CLONE, MISSING, PIPE, INPUT, OUTPUT, LOUD,
    TO_FILE, WHERE, BYTES, RANDOM, NO_PROGRAM, EXE, MANY, KILL,
    LOCK, TIMES, NO_WAIT, HANDLES, STOP, HOLD, TCP4, TCP6, REFUSED, NET_TIME, NET_OPTIONS,
    NET_CHILD, RENAME_NEW, OWNER, CONSOLE, DIR, DIR_STAT, DIR_REMOVE, DIR_MAKE, DIR_RENAME, VOLUME,
];
const NETS: &[&str] = &[TCP4, TCP6, REFUSED, UDP, NET_TIME, NET_OPTIONS, NET_GROUP, NET_CHILD];
const CHILDREN: &[&str] = &[
    NO_PROGRAM, CODE, INPUT, KILL, EXIT, OUTPUT, LOUD, INHERIT, NULL, TO_FILE, WHERE, BYTES, RANDOM, MANY,
    HANDLES, STOP, HOLD, NET_CHILD,
];

fn main() -> ExitCode {
    let child = std::env::args().nth(1).unwrap_or_else(|| "/apps/std-child.ELF".into());
    println!("std-check: Rust's std on {} {}", std::env::consts::OS, std::env::consts::ARCH);
    match std::env::current_dir() {
        Ok(home) => println!("std-check: in {}", home.display()),
        Err(e) => println!("std-check: NO CURRENT FOLDER, so relative paths will fail: {e}"),
    }

    let checks: &[(&str, &dyn Fn() -> Outcome)] = &[
        ("args: the program has a name", &args),
        ("alloc: grow, move, free", &alloc),
        (BIG, &big),
        ("env: set, read, remove", &env),
        ("time: Instant runs with sleep", &instant),
        (TEMP, &temp_dir),
        (CPUS, &cpus),
        ("arch: AVX2 is detected rightly, and if there, its registers survive a yield", &avx2),
        (WAIT, &word),
        (THREAD, &spawn_join),
        (TLS, &locals),
        (DETACH, &detach),
        (SYNC, &sync),
        (CHANNEL, &channel),
        (READ, &read_back),
        (SEEK, &positions),
        (NEW, &create_new),
        (LIST, &listing),
        (RENAME, &rename_remove),
        (REPLACE, &rename_over),
        (RENAME_NEW, &rename_new),
        (OWNER, &owner),
        (FOLDERS, &folder),
        (DIR, &dir),
        (DIR_STAT, &dir_stat),
        (DIR_REMOVE, &dir_remove),
        (DIR_MAKE, &dir_make),
        (DIR_RENAME, &dir_rename),
        (VOLUME, &volume),
        (CUT, &cut),
        (TO_DISK, &to_disk),
        (CLONE, &clone),
        (LOCK, &locks),
        (TIMES, &times),
        (MISSING, &|| missing(&child)),
        (CHDIR, &chdir),
        (EXE, &exe),
        (CONSOLE, &console),
        (PIPE, &pipe),
        (NO_WAIT, &no_wait),
        (NO_PROGRAM, &|| no_program(&child)),
        (CODE, &|| code(&child)),
        (INPUT, &|| input(&child)),
        (KILL, &|| child_kill(&child)),
        (EXIT, &|| exit(&child)),
        (OUTPUT, &|| output(&child)),
        (LOUD, &|| loud(&child)),
        (INHERIT, &|| inherit(&child)),
        (NULL, &|| null(&child)),
        (TO_FILE, &|| to_file(&child)),
        (WHERE, &|| surroundings(&child)),
        (BYTES, &|| bytes(&child)),
        (MANY, &|| many(&child)),
        (RANDOM, &|| random(&child)),
        (HANDLES, &|| handles(&child)),
        (STOP, &|| stop(&child)),
        (HOLD, &|| hold(&child)),
        (TCP4, &|| tcp(Ipv4Addr::LOCALHOST)),
        (TCP6, &|| tcp(Ipv6Addr::LOCALHOST)),
        (REFUSED, &refused),
        (UDP, &udp),
        (NET_TIME, &net_time),
        (NET_OPTIONS, &net_options),
        (NET_GROUP, &group),
        (HOST, &host),
        (NET_NAMES, &names),
        (NET_CHILD, &|| net_child(&child)),
        ("time: whether the machine's clock is set", &clock_set),
        ("time: SystemTime is after 2025", &system_time),
    ];
    let (mut passed, mut lacks, mut listed, mut failed, mut news, mut not_run) = (0, 0, 0, 0u8, 0u8, 0);
    for (name, check) in checks {
        let outcome = check();
        if let Err(why) = &outcome
            && [NO_PLACE, NO_TEMP, NO_CLOCK, NOT_X86].contains(&why.as_str())
        {
            not_run += 1;
            println!("NOT RUN {name}: {why}");
            continue;
        }
        let known = known(name);
        listed += known.is_some() as u32;
        match (outcome, known) {
            (Ok(()), None) => {
                passed += 1;
                println!("PASS  {name}");
            }
            (Ok(()), Some(_)) => {
                passed += 1;
                news += 1;
                println!("PASS  {name}: NEWS, this was known to lack: change PIECES");
            }
            (Err(why), Some(k)) if why == k => {
                lacks += 1;
                println!("LACKS {name}: {why}");
            }
            (Err(why), Some(k)) => {
                failed += 1;
                println!("FAIL  {name}: {why}; known was: {k}");
            }
            (Err(why), None) => {
                failed += 1;
                println!("FAIL  {name}: {why}");
            }
        }
    }
    let more = if not_run == 0 { String::new() } else { format!(", {not_run} not run") };
    println!("std-check: {passed} passed, {lacks} lacking ({listed} expected), {failed} failed{more}");
    let bad = failed + news;
    println!("std-check: {}", if bad == 0 { "AS EXPECTED" } else { "NOT AS EXPECTED" });
    ExitCode::from(bad)
}

const TEXT: &str = "first line\nzweite Zeile: äöü €\n";

/// What a check makes. It is removed however the check ends.
struct Made {
    place: PathBuf,
    file: PathBuf,
    moved: PathBuf,
    folder: PathBuf,
    made_folder: PathBuf,
    held_folder: PathBuf,
    moved_folder: PathBuf,
}

impl Made {
    fn new() -> Result<Made, &'static str> {
        let place = kernels_temp().or_else(std::env::home_dir).ok_or(NO_PLACE)?;
        let ours = format!("std-check-{:016x}", RandomState::new().hash_one(0));
        let at = |end: &str| place.join(format!("{ours}{end}"));
        Ok(Made {
            file: at(".tmp"),
            moved: at("-2.tmp"),
            folder: at(".dir"),
            made_folder: at("-2.dir"),
            held_folder: at("-3.dir"),
            moved_folder: at("-4.dir"),
            place,
        })
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        for file in [&self.file, &self.moved] {
            let _ = fs::remove_file(file);
        }
        let _ = fs::remove_dir_all(&self.folder);
        // These without a list of what is in them.
        let _ = fs::remove_file(self.moved_folder.join("a"));
        for folder in [&self.made_folder, &self.held_folder, &self.moved_folder] {
            let _ = fs::remove_dir(folder);
        }
    }
}

/// The kernel's folder for temporary files, if it names one. This text is std's word for "none".
fn kernels_temp() -> Option<PathBuf> {
    Some(std::env::temp_dir()).filter(|t| t != Path::new("/var/tmp"))
}

/// It is there, may be written to, stays the same, and is ours alone: what lies beside it cannot be looked into.
fn temp_dir() -> Outcome {
    let temp = kernels_temp().ok_or(NO_TEMP)?;
    println!("      it is {}", temp.display());
    same!((temp.is_absolute(), fs::metadata(&temp).map_err(said)?.is_dir()), (true, true));
    let made = Made::new()?;
    same!(&made.place, &temp);
    fs::write(&made.file, TEXT).map_err(said)?;
    same!(fs::read_to_string(&made.file).map_err(said)?, TEXT);
    let beside = temp.parent().map(fs::read_dir).ok_or("it is the root")?;
    // Whoever may not list them sees none, which is as good.
    for other in beside.into_iter().flatten().flatten().filter(|o| o.path() != temp) {
        if other.file_type().is_ok_and(|t| t.is_dir()) {
            println!("      beside it is {}", other.path().display());
            same!(fs::read_dir(other.path()).map(drop).map_err(|e| e.kind()), Err(ErrorKind::PermissionDenied));
        }
    }
    Ok(())
}

/// A path's name in its folder.
fn name(path: &Path) -> &str {
    path.file_name().and_then(|n| n.to_str()).unwrap_or_default()
}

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
    let mut large: Vec<u8> = vec![1; 3 << 20];
    large.resize(5 << 20, 2);
    same!(large.iter().map(|&b| b as u64).sum::<u64>(), (3u64 << 20) + (4 << 20));
    for v in &all {
        same!(v.iter().enumerate().all(|(i, &x)| i as u32 == x), true);
    }
    same!(all.len(), 100);
    Ok(())
}

/// Several times over: what is given back has to be there again.
fn big() -> Outcome {
    for round in 1..=20 {
        let mut v: Vec<u8> = Vec::new();
        v.try_reserve_exact(100 << 20).map_err(|e| e.to_string())?;
        v.resize(100 << 20, round);
        same!((v[0], v[(100 << 20) - 1]), (round, round));
    }
    Ok(())
}

fn env() -> Outcome {
    // SAFETY: no other thread runs yet.
    unsafe { std::env::set_var("STD_CHECK", "a value") };
    same!(std::env::var("STD_CHECK"), Ok("a value".to_string()));
    // SAFETY: as above.
    unsafe { std::env::remove_var("STD_CHECK") };
    same!(std::env::var_os("STD_CHECK"), None);
    Ok(())
}

fn instant() -> Outcome {
    let start = Instant::now();
    thread::sleep(Duration::from_millis(30));
    same!(start.elapsed() >= Duration::from_millis(30), true);
    Ok(())
}

fn cpus() -> Outcome {
    thread::available_parallelism().map(drop).map_err(said)
}

/// The kernel's own answer.
fn ask(number: u64, a: u64, b: u64, c: u64) -> io::Error {
    let r: i64;
    // SAFETY: all callers pass memory that is theirs or none, and the registers are the ones the kernel does not keep.
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") number => r, inlateout("rdi") a => _, inlateout("rsi") b => _,
            inlateout("rdx") c => _, lateout("rcx") _, lateout("r8") _, lateout("r9") _, lateout("r10") _,
            lateout("r11") _, options(nostack))
    };
    // SAFETY: as above; the kernel keeps all but x0.
    #[cfg(target_arch = "aarch64")]
    unsafe {
        core::arch::asm!("svc #0", in("x8") number, inlateout("x0") a => r, in("x1") b, in("x2") c, options(nostack))
    };
    io::Error::from_raw_os_error(-r as i32)
}

/// Without the call std waits by sleeping, which no other check can tell.
fn word() -> Outcome {
    let word = 1u32;
    // The word does not hold what it is said to.
    let e = ask(92, (&raw const word) as u64, 2, 0);
    if e.kind() == ErrorKind::WouldBlock { Ok(()) } else { Err(said(e)) }
}

/// Both outputs of a child. std's own code panics if it cannot read them, so its two calls are asked for first.
fn outputs(program: &str, c: &mut Command) -> Result<Output, String> {
    for e in [ask(89, 0, 0, 0), ask(101, u64::MAX, 0, 0)] {
        if e.kind() == ErrorKind::Unsupported {
            return Err(said(e));
        }
    }
    c.output().map_err(|e| not_started(program, e))
}

fn start<T: Send + 'static>(
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<thread::JoinHandle<T>, String> {
    thread::Builder::new().spawn(f).map_err(said)
}

fn spawn_join() -> Outcome {
    // One after another, so that what a thread leaves behind would run out.
    for i in 0..300 {
        same!(start(move || i * 2)?.join().ok(), Some(i * 2));
    }
    // And many at a time.
    let mut all = Vec::new();
    for i in 0..32u64 {
        all.push(start(move || (0..10_000).map(|n| n * i).collect::<Vec<u64>>())?);
    }
    for (i, t) in all.into_iter().enumerate() {
        let sum = t.join().map_err(|_| "a thread panicked")?.iter().sum::<u64>();
        same!(sum, 49_995_000 * i as u64);
    }
    Ok(())
}

#[repr(align(64))]
struct Aligned(Cell<u32>);

struct Counted;

static DROPPED: AtomicU32 = AtomicU32::new(0);

impl Drop for Counted {
    fn drop(&mut self) {
        DROPPED.fetch_add(1, SeqCst);
    }
}

thread_local! {
    static NUMBER: Aligned = const { Aligned(Cell::new(7)) };
    static NAME: String = "made when first asked".to_string();
    static COUNTED: Counted = const { Counted };
}

fn locals() -> Outcome {
    let look = || {
        let at = NUMBER.with(|n| (&raw const *n).addr() % 64);
        COUNTED.with(|_| ());
        (at, NUMBER.with(|n| n.0.replace(8)), NAME.with(|n| n.len()))
    };
    DROPPED.store(0, SeqCst);
    let first = (start(look)?.join().ok(), start(look)?.join().ok());
    same!(first, (Some((0, 7, 21)), Some((0, 7, 21))));
    same!(DROPPED.load(SeqCst), 2);
    same!(look(), (0, 7, 21));
    same!(look(), (0, 8, 21));
    Ok(())
}

fn detach() -> Outcome {
    let (tx, rx) = mpsc::channel();
    for i in 0..100u32 {
        let tx = tx.clone();
        drop(start(move || tx.send(i).unwrap())?);
    }
    drop(tx);
    same!(rx.iter().sum::<u32>(), 4950);
    Ok(())
}

fn sync() -> Outcome {
    let count = Arc::new((Mutex::new(0u32), Condvar::new(), RwLock::new(0u32), Barrier::new(8)));
    let once = Arc::new(OnceLock::new());
    let mut all = Vec::new();
    for i in 0..8 {
        let (count, once) = (Arc::clone(&count), Arc::clone(&once));
        all.push(start(move || {
            count.3.wait();
            for _ in 0..2000 {
                *count.0.lock().unwrap() += 1;
                *count.2.write().unwrap() += 1;
                drop(count.2.read().unwrap());
            }
            count.1.notify_all();
            *once.get_or_init(|| i)
        })?);
    }
    let (n, late) = count
        .1
        .wait_timeout_while(count.0.lock().unwrap(), Duration::from_secs(20), |n| *n < 16_000)
        .unwrap();
    same!((*n, late.timed_out()), (16_000, false));
    drop(n);
    let winners: Vec<_> = all.into_iter().map(|t| t.join().ok()).collect();
    same!(winners.iter().all(|w| *w == once.get().copied()), true);
    same!(*count.2.read().unwrap(), 16_000);
    // Nobody wakes this one.
    let began = Instant::now();
    let n = count.0.lock().unwrap();
    let late = count.1.wait_timeout_while(n, Duration::from_millis(30), |_| true).unwrap().1;
    same!((late.timed_out(), began.elapsed() >= Duration::from_millis(30)), (true, true));
    Ok(())
}

fn channel() -> Outcome {
    let (tx, rx) = mpsc::sync_channel(4);
    let t = start(move || {
        thread::park();
        (0..1000u32).try_for_each(|i| tx.send(i)).is_ok()
    })?;
    same!(
        rx.recv_timeout(Duration::from_millis(20)).map_err(|e| e.to_string()),
        Err("timed out waiting on channel".to_string())
    );
    t.thread().unpark();
    same!(rx.iter().sum::<u32>(), 499_500);
    same!(t.join().ok(), Some(true));
    Ok(())
}

fn read_back() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, TEXT).map_err(said)?;
    same!(fs::read_to_string(&made.file).map_err(said)?, TEXT);
    // More than one kernel call's worth.
    let big: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(&made.file, &big).map_err(said)?;
    same!(fs::read(&made.file).map_err(said)? == big, true);
    fs::write(&made.file, TEXT).map_err(said)?;
    same!(fs::read_to_string(&made.file).map_err(said)?, TEXT);
    Ok(())
}

fn positions() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, "0123456789").map_err(said)?;
    let mut f = OpenOptions::new().read(true).write(true).open(&made.file).map_err(said)?;
    f.seek(SeekFrom::Start(4)).map_err(said)?;
    f.write_all(b"XY").map_err(said)?;
    let mut rest = String::new();
    f.read_to_string(&mut rest).map_err(said)?;
    same!(rest, "6789");
    f.seek(SeekFrom::End(2)).map_err(said)?;
    f.write_all(b"!").map_err(said)?;
    same!(fs::read(&made.file).map_err(said)?, b"0123XY6789\0\0!");
    let mut a = OpenOptions::new().append(true).open(&made.file).map_err(said)?;
    a.write_all(b"end").map_err(said)?;
    let m = f.metadata().map_err(said)?;
    same!((m.len(), m.is_file(), m.is_dir()), (16, true, false));
    same!(fs::metadata(".").map_err(said)?.is_dir(), true);
    Ok(())
}

fn create_new() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, TEXT).map_err(said)?;
    same!(File::create_new(&made.file).map(drop).map_err(|e| e.kind()), Err(ErrorKind::AlreadyExists));
    same!(fs::read_to_string(&made.file).map_err(said)?, TEXT);
    fs::remove_file(&made.file).map_err(said)?;
    File::create_new(&made.file).map(drop).map_err(said)?;
    same!(fs::metadata(&made.file).map_err(said)?.len(), 0);
    Ok(())
}

fn listing() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, TEXT).map_err(said)?;
    let mut found = 0;
    for entry in fs::read_dir(&made.place).map_err(said)? {
        let entry = entry.map_err(said)?;
        if entry.file_name() == name(&made.file) {
            found += 1;
            same!(entry.file_type().map_err(said)?.is_file(), true);
            same!(entry.metadata().map_err(said)?.len(), TEXT.len() as u64);
        }
    }
    same!(found, 1);
    // More names than one call of the kernel gives.
    fs::create_dir(&made.folder).map_err(said)?;
    let names: Vec<String> = (0..300).map(|i| format!("a name of some length {i:03}")).collect();
    for n in &names {
        fs::write(made.folder.join(n), "").map_err(said)?;
    }
    let mut got: Vec<String> = Vec::new();
    for entry in fs::read_dir(&made.folder).map_err(said)? {
        got.push(entry.map_err(said)?.file_name().to_string_lossy().into_owned());
    }
    got.sort();
    same!(got == names, true);
    Ok(())
}

fn rename_remove() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, TEXT).map_err(said)?;
    fs::rename(&made.file, &made.moved).map_err(said)?;
    same!(fs::exists(&made.file).map_err(said)?, false);
    same!(fs::read_to_string(&made.moved).map_err(said)?, TEXT);
    fs::remove_file(&made.moved).map_err(said)?;
    same!(fs::exists(&made.moved).map_err(said)?, false);
    Ok(())
}

/// Whole paths, and a file that is there first, so that "not found" can mean only that.
fn missing(there: &str) -> Outcome {
    File::open(there).map(drop).map_err(said)?;
    let name = Path::new(there).with_file_name("no such file");
    same!(File::open(name).map(drop).map_err(|e| e.kind()), Err(ErrorKind::NotFound));
    Ok(())
}

fn rename_over() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, TEXT).map_err(said)?;
    fs::write(&made.moved, "old").map_err(said)?;
    let mut open = File::open(&made.moved).map_err(said)?;
    fs::rename(&made.file, &made.moved).map_err(said)?;
    same!(fs::exists(&made.file).map_err(said)?, false);
    same!(fs::read_to_string(&made.moved).map_err(said)?, TEXT);
    // An open file is the file, not its name.
    let mut old = String::new();
    open.read_to_string(&mut old).map_err(said)?;
    same!(old, "old");
    Ok(())
}

fn rename_new() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.moved, "").map_err(said)?;
    fs::remove_file(&made.moved).map_err(said)?;
    fs::write(&made.file, TEXT).map_err(said)?;
    fs::rename_noreplace(&made.file, &made.moved).map_err(said)?;
    same!(fs::exists(&made.file).map_err(said)?, false);
    fs::write(&made.file, "new").map_err(said)?;
    fs::create_dir(&made.made_folder).map_err(said)?;
    for to in [&made.moved, &made.file, &made.made_folder] {
        let refused = fs::rename_noreplace(&made.file, to).map_err(|e| e.kind());
        same!(refused, Err(ErrorKind::AlreadyExists));
    }
    same!(fs::read_to_string(&made.file).map_err(said)?, "new");
    same!(fs::read_to_string(&made.moved).map_err(said)?, TEXT);
    Ok(())
}

/// A new file is the user's. A volume without owners, such as FAT, says nothing of one: on such a volume what the kernel
/// has must be named without `104+`.
fn owner() -> Outcome {
    let made = Made::new()?;
    let file = File::create_new(&made.file).map_err(said)?;
    let owned = file.metadata().map(|m| m.is_owned());
    same!(owned.map_err(said)?.ok_or(NO_OWNER)?, true);
    Ok(())
}

fn folder() -> Outcome {
    let made = Made::new()?;
    let inner = made.folder.join("a/b");
    fs::create_dir_all(&inner).map_err(said)?;
    same!(fs::metadata(&inner).map_err(said)?.is_dir(), true);
    same!(fs::create_dir(&made.folder).map_err(|e| e.kind()), Err(ErrorKind::AlreadyExists));
    fs::write(inner.join("c\nd"), TEXT).map_err(said)?;
    same!(fs::remove_dir(&inner).map_err(|e| e.kind()), Err(ErrorKind::DirectoryNotEmpty));
    let names: Vec<_> = fs::read_dir(&inner).and_then(|all| all.map(|e| Ok(e?.file_name())).collect()).map_err(said)?;
    same!(names, ["c\nd"]);
    fs::remove_dir_all(&made.folder).map_err(said)?;
    same!(fs::exists(&made.folder).map_err(said)?, false);
    Ok(())
}

fn dir() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, "").map_err(said)?;
    fs::create_dir(&made.held_folder).map_err(said)?;
    let dir = Dir::open(&made.held_folder).map_err(said)?;
    let mut new = OpenOptions::new();
    new.write(true).create_new(true);
    let mut f = dir.open_file_with("a", &new).map_err(said)?;
    f.write_all(TEXT.as_bytes()).map_err(said)?;
    fs::rename(&made.held_folder, &made.moved_folder).map_err(said)?;
    let again = dir.open_file("./x/../a").map_err(said)?;
    same!(io::read_to_string(again).map_err(said)?, TEXT);
    let whole = made.moved_folder.join("a");
    same!(io::read_to_string(dir.open_file(&whole).map_err(said)?).map_err(said)?, TEXT);
    let kind = |name: &str| dir.open_file(name).map(drop).map_err(|e| e.kind());
    same!(kind("b"), Err(ErrorKind::NotFound));
    same!(kind("a/"), Err(ErrorKind::NotADirectory));
    same!(kind("../a"), Err(ErrorKind::InvalidInput));
    same!(dir.open_dir("a").map(drop).map_err(|e| e.kind()), Err(ErrorKind::NotADirectory));
    same!(Dir::open(&whole).map(drop).map_err(|e| e.kind()), Err(ErrorKind::NotADirectory));
    dir.open_dir(".").map_err(said)?.open_file("a").map(drop).map_err(said)?;
    // The handle that lists the folder is one too.
    let list = fs::read_dir(&made.moved_folder).map_err(said)?;
    list.dir().map_err(said)?.open_file("a").map(drop).map_err(said)
}

fn dir_stat() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, TEXT).map_err(said)?;
    let dir = Dir::open(&made.place).map_err(said)?;
    let m = dir.metadata(name(&made.file)).map_err(said)?;
    same!((m.len(), m.is_file()), (TEXT.len() as u64, true));
    same!(m.file_id(), fs::metadata(&made.file).map_err(said)?.file_id());
    let (own, dot) = (dir.self_metadata().map_err(said)?, dir.metadata(".").map_err(said)?);
    same!((own.is_dir(), own.file_id()), (true, dot.file_id()));
    Ok(())
}

fn dir_remove() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, TEXT).map_err(said)?;
    fs::create_dir(&made.made_folder).map_err(said)?;
    let dir = Dir::open(&made.place).map_err(said)?;
    dir.remove_dir(name(&made.made_folder)).map_err(said)?;
    dir.remove_file(name(&made.file)).map_err(said)?;
    same!(fs::exists(&made.made_folder).map_err(said)?, false);
    same!(dir.remove_file(name(&made.file)).map_err(|e| e.kind()), Err(ErrorKind::NotFound));
    Ok(())
}

fn dir_make() -> Outcome {
    let made = Made::new()?;
    let dir = Dir::open(&made.place).map_err(said)?;
    dir.create_dir(name(&made.made_folder)).map_err(said)?;
    same!(fs::metadata(&made.made_folder).map_err(said)?.is_dir(), true);
    same!(dir.create_dir(name(&made.made_folder)).map_err(|e| e.kind()), Err(ErrorKind::AlreadyExists));
    Ok(())
}

fn dir_rename() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, TEXT).map_err(said)?;
    fs::write(&made.moved, "old").map_err(said)?;
    let (from, to) = (Dir::open(&made.place).map_err(said)?, Dir::open(&made.place).map_err(said)?);
    from.rename(name(&made.file), &to, name(&made.moved)).map_err(said)?;
    same!(fs::exists(&made.file).map_err(said)?, false);
    same!(fs::read_to_string(&made.moved).map_err(said)?, TEXT);
    Ok(())
}

fn volume() -> Outcome {
    let here = File::open(".").map_err(said)?;
    let v = volume_stat(&here).map_err(said)?;
    println!("      {v:?}");
    same!(v.volume(), here.metadata().map_err(said)?.volume());
    same!(v.total_space() > 0 && v.free_space() <= v.total_space(), true);
    same!(v.available_space() <= v.free_space(), true);
    same!((v.is_read_only(), v.max_name_len() >= 40), (false, true));
    Ok(())
}

fn cut() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, "0123456789").map_err(said)?;
    let f = OpenOptions::new().write(true).open(&made.file).map_err(said)?;
    f.set_len(4).map_err(said)?;
    f.set_len(6).map_err(said)?;
    same!(fs::read(&made.file).map_err(said)?, b"0123\0\0");
    Ok(())
}

fn to_disk() -> Outcome {
    let made = Made::new()?;
    let mut f = File::create(&made.file).map_err(said)?;
    f.write_all(TEXT.as_bytes()).map_err(said)?;
    f.sync_all().map_err(said)
}

fn clone() -> Outcome {
    let made = Made::new()?;
    fs::write(&made.file, "0123456789").map_err(said)?;
    let mut a = File::open(&made.file).map_err(said)?;
    let mut b = a.try_clone().map_err(said)?;
    let mut four = [0; 4];
    a.read_exact(&mut four).map_err(said)?;
    drop(a);
    b.read_exact(&mut four).map_err(said)?;
    same!(four, *b"4567");
    // The kernel's handle, out of std's file and in another.
    same!(b.is_terminal(), false);
    let mut c = File::from(OwnedHandle::from(b).try_clone().map_err(said)?);
    c.seek(SeekFrom::Start(8)).map_err(said)?;
    // SAFETY: the number is what `into_raw_handle` gave up.
    let mut d = unsafe { File::from_raw_handle(c.into_raw_handle()) };
    let mut rest = String::new();
    d.read_to_string(&mut rest).map_err(said)?;
    same!(rest, "89");
    Ok(())
}

/// Whether a try got the lock.
fn got(r: Result<(), TryLockError>) -> Result<bool, String> {
    match r {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) => Err(said(e)),
    }
}

fn locks() -> Outcome {
    let made = Made::new()?;
    let a = File::create(&made.file).map_err(said)?;
    let b = File::open(&made.file).map_err(said)?;
    same!(got(a.try_lock())?, true);
    same!((got(b.try_lock())?, got(b.try_lock_shared())?), (false, false));
    // A duplicate is the same holder, and keeps the lock.
    let c = a.try_clone().map_err(said)?;
    drop(a);
    same!(got(b.try_lock())?, false);
    c.unlock().map_err(said)?;
    c.unlock().map_err(said)?;
    same!((got(b.try_lock_shared())?, got(c.try_lock_shared())?), (true, true));
    // Two share it, so neither can have it alone; the one that asked keeps its share.
    same!(got(c.try_lock())?, false);
    b.unlock().map_err(said)?;
    same!(got(b.try_lock())?, false);
    same!(got(c.try_lock())?, true);
    // The last handle that closes gives it back. This waits for ever if it does not.
    drop(c);
    b.lock().map_err(said)?;
    // The lock is the file's, not its name's.
    fs::remove_file(&made.file).map_err(said)?;
    File::create(&made.file).map_err(said)?.lock().map_err(said)
}

fn times() -> Outcome {
    let made = Made::new()?;
    // 2001-02-03 04:05:06, an even second, which is as fine as FAT is.
    let then = UNIX_EPOCH + Duration::from_secs(981_173_106);
    let when = |path: &Path| fs::metadata(path).and_then(|m| m.modified()).map_err(said);
    let mut f = File::create(&made.file).map_err(said)?;
    f.set_modified(then).map_err(said)?;
    same!(when(&made.file)?, then);
    f.write_all(b"x").map_err(said)?;
    // Set after the write, it outlives the end of the file's use.
    f.set_modified(then).map_err(said)?;
    drop(f);
    same!(when(&made.file)?, then);
    // One leaves the other as it is, and a file open for reading will do. A day is as fine as FAT is.
    let f = File::open(&made.file).map_err(said)?;
    if f.metadata().map_err(said)?.accessed().is_ok() {
        let day = Duration::from_secs(86_400);
        f.set_times(fs::FileTimes::new().set_accessed(then + 9 * day)).map_err(said)?;
        let m = f.metadata().map_err(said)?;
        let read = m.accessed().map_err(said)?;
        same!((read > then + 8 * day, read <= then + 9 * day), (true, true));
        same!(m.modified().map_err(said)?, then);
    }
    fs::create_dir_all(&made.folder).map_err(said)?;
    File::open(&made.folder).and_then(|f| f.set_modified(then)).map_err(said)?;
    same!(when(&made.folder)?, then);
    Ok(())
}

fn chdir() -> Outcome {
    let before = std::env::current_dir().map_err(said)?;
    std::env::set_current_dir("/apps/../apps").map_err(said)?;
    same!(std::env::current_dir().map_err(said)?, Path::new("/apps"));
    std::env::set_current_dir(before).map_err(said)
}

fn exe() -> Outcome {
    let exe = std::env::current_exe().map_err(said)?;
    same!(exe.is_absolute() && fs::metadata(&exe).map_err(said)?.is_file(), true);
    // The file names no system, as C programs do not (OS/ABI 0 in `readelf -h`). A plain `#[used]` anywhere in the
    // program would make it 3, "GNU": that is `#[used(linker)]`, a flag only GNU has. `#[used(compiler)]` does not.
    let mut start = [0; 8];
    File::open(&exe).and_then(|mut f| f.read_exact(&mut start)).map_err(said)?;
    same!((&start[..4], start[7]), (&b"\x7fELF"[..], 0));
    Ok(())
}

/// Where the output is not the console, a size of it would be a lie.
fn console() -> Outcome {
    let made = Made::new()?;
    let f = File::create(&made.file).map_err(said)?;
    let size = f.terminal_size().map(drop);
    if size.as_ref().is_err_and(|e| e.raw_os_error() != Some(25)) {
        return size.map_err(said);
    }
    same!(size.is_ok(), false);
    let out = io::stdout();
    same!(out.terminal_size().is_ok(), out.is_terminal());
    if let Ok(size) = out.terminal_size() {
        println!("      {size:?}");
    }
    Ok(())
}

fn pipe() -> Outcome {
    let (mut r, mut w) = io::pipe().map_err(said)?;
    let w2 = w.try_clone();
    w.write_all(TEXT.as_bytes()).map_err(said)?;
    drop((w, w2));
    same!(io::read_to_string(&mut r).map_err(said)?, TEXT);
    let (r, mut w) = io::pipe().map_err(said)?;
    drop(r);
    same!(w.write_all(b"x").map_err(|e| e.kind()), Err(ErrorKind::BrokenPipe));
    Ok(())
}

fn no_wait() -> Outcome {
    let (mut r, mut w) = io::pipe().map_err(said)?;
    let mut part = [0; 4096];
    r.set_nonblocking(true).map_err(said)?;
    match r.read(&mut part) {
        Err(e) if e.kind() == ErrorKind::WouldBlock => {}
        Err(e) => return Err(said(e)),
        Ok(n) => return Err(format!("{n} bytes from an empty pipe")),
    }
    w.write_all(b"ab").map_err(said)?;
    // The duplicate waits, but here it need not.
    let mut one = [0];
    r.try_clone().map_err(said)?.read_exact(&mut one).map_err(said)?;
    same!((one[0], r.read(&mut part).map_err(said)?, part[0]), (b'a', 1, b'b'));
    // As much as the pipe holds, and not a byte more or less.
    w.set_nonblocking(true).map_err(said)?;
    let (mut written, mut read) = (0, 0);
    let full = loop {
        match w.write(&part) {
            Ok(n) => written += n,
            Err(e) => break e.kind(),
        }
        if written > 64 << 20 {
            return Err("a pipe that is never full".into());
        }
    };
    let empty = loop {
        match r.read(&mut part) {
            Ok(n) => read += n,
            Err(e) => break e.kind(),
        }
    };
    same!((full, empty), (ErrorKind::WouldBlock, ErrorKind::WouldBlock));
    same!((written > 0, read), (true, written));
    // The end is an end, not a wait.
    drop(w);
    same!(r.read(&mut part).map_err(said)?, 0);
    Ok(())
}

/// The child with `words`, no input, and a pipe for its stdout.
fn one_pipe(program: &str, words: &[&str]) -> Command {
    let mut c = Command::new(program);
    c.args(words).stdin(Stdio::null()).stdout(Stdio::piped());
    c
}

/// What a child with `words` writes on stdout.
fn read_child(program: &str, words: &[&str]) -> Result<Vec<u8>, String> {
    let mut c = one_pipe(program, words).spawn().map_err(|e| not_started(program, e))?;
    let mut out = Vec::new();
    c.stdout.take().ok_or("no pipe")?.read_to_end(&mut out).map_err(said)?;
    Ok(out)
}

/// The same command with a program that is there first, so that "not found" can mean only that.
fn no_program(there: &str) -> Outcome {
    read_child(there, &["0", "random"])?;
    let r = one_pipe("/apps/no-such-program", &["0"]).spawn().map(drop).map_err(|e| e.kind());
    same!(r, Err(ErrorKind::NotFound));
    Ok(())
}

const WORDS: [&str; 3] = ["7", "two words", ""];
const CHILD_OUT: &str = "child: 3 words: [\"7\", \"two words\", \"\"]\n";
const CHILD_ERR: &str = "child: this line is on stderr\n";

/// The child with `words`, no input, and no outputs.
fn quiet(program: &str, words: &[&str]) -> Command {
    let mut c = Command::new(program);
    c.args(words).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

fn code(program: &str) -> Outcome {
    for want in [7, 0] {
        let status = quiet(program, &[&want.to_string()]).status();
        let status = status.map_err(|e| not_started(program, e))?;
        same!((status.success(), status.code()), (want == 0, Some(want)));
    }
    Ok(())
}

fn input(program: &str) -> Outcome {
    let mut c = one_pipe(program, &["0", "repeat"]);
    let mut c = c.stdin(Stdio::piped()).spawn().map_err(|e| not_started(program, e))?;
    let mut input = c.stdin.take().ok_or("no input pipe")?;
    input.write_all("eins\u{4}zwei €\n".as_bytes()).map_err(said)?;
    // Closing the pipe is how the child learns that its input is over.
    drop(input);
    let out = io::read_to_string(c.stdout.take().ok_or("no output pipe")?).map_err(said)?;
    same!(out, "child: input: \"eins\\u{4}zwei €\\n\"\n");
    Ok(())
}

fn child_kill(program: &str) -> Outcome {
    // The child waits by reading: without files it would end by itself, sooner or later than it is killed.
    fs::metadata(".").map_err(said)?;
    let mut c = one_pipe(program, &["0", "repeat"]);
    let mut c = c.stdin(Stdio::piped()).spawn().map_err(|e| not_started(program, e))?;
    let running = c.try_wait();
    c.kill().map_err(said)?;
    same!(running.map_err(said)?.is_none(), true);
    let status = c.wait().map_err(said)?;
    same!((status.success(), status.code()), (false, None));
    Ok(())
}

fn exit(program: &str) -> Outcome {
    let began = Instant::now();
    let status = quiet(program, &["7", "exit"]).status().map_err(|e| not_started(program, e))?;
    // What the child answers when it cannot start a second thread.
    if status.code() == Some(99) {
        return Err(NO_CALL.into());
    }
    same!((status.code(), began.elapsed() < Duration::from_secs(10)), (Some(7), true));
    Ok(())
}

fn output(program: &str) -> Outcome {
    let all = outputs(program, Command::new(program).args(WORDS))?;
    same!(String::from_utf8_lossy(&all.stdout), CHILD_OUT);
    same!(String::from_utf8_lossy(&all.stderr), CHILD_ERR);
    same!(all.status.code(), Some(7));
    Ok(())
}

fn loud(program: &str) -> Outcome {
    let all = outputs(program, Command::new(program).args(["0", "loud"]))?;
    same!((all.stdout.len(), all.stderr.len()), (64 * 4096, 64 * 4096));
    same!(all.stdout.iter().all(|&b| b == b'o') && all.stderr.iter().all(|&b| b == b'e'), true);
    Ok(())
}

/// Whether the lines arrive where this program's own lines go is for the reader to see.
fn inherit(program: &str) -> Outcome {
    let status = Command::new(program).args(WORDS).status().map_err(|e| not_started(program, e))?;
    same!(status.code(), Some(7));
    Ok(())
}

fn null(program: &str) -> Outcome {
    let status = quiet(program, &["3", "loud"]).status().map_err(|e| not_started(program, e))?;
    same!(status.code(), Some(3));
    Ok(())
}

fn to_file(program: &str) -> Outcome {
    let made = Made::new()?;
    let mut f = File::create(&made.file).map_err(said)?;
    f.write_all(b"before\n").map_err(said)?;
    let mut c = quiet(program, &WORDS);
    c.stdout(f.try_clone().map_err(said)?).stderr(f);
    let status = c.status().map_err(|e| not_started(program, e))?;
    same!(status.code(), Some(7));
    same!(fs::read_to_string(&made.file).map_err(said)?, format!("before\n{CHILD_OUT}{CHILD_ERR}"));
    Ok(())
}

fn surroundings(program: &str) -> Outcome {
    let mut c = Command::new(program);
    c.args(["0", "where"]).env("STD_CHECK", "a=b c").env_remove("STD_CHECK_2").current_dir("/apps");
    let all = outputs(program, &mut c)?;
    let out = String::from_utf8_lossy(&all.stdout).into_owned();
    if out.contains("program: Err(Unsupported)") || !out.contains("folder: Ok(\"/apps\")") {
        return Err(NOT_TOLD.into());
    }
    let want = format!(
        "var: Ok(\"a=b c\")\nother: Err(NotPresent)\nfolder: Ok(\"/apps\")\nprogram: Ok({program:?})\n"
    );
    same!(out, want);
    Ok(())
}

fn bytes(program: &str) -> Outcome {
    same!(read_child(program, &["0", "bytes"])?, b"<\xff\x04>\n");
    Ok(())
}

fn many(program: &str) -> Outcome {
    let long = "w".repeat(1000);
    let mut words = vec!["0", "count"];
    words.extend([&*long; 500]);
    let out = read_child(program, &words)?;
    if out.starts_with(b"child: 0 words") {
        return Err(NOT_TOLD.into());
    }
    same!(String::from_utf8_lossy(&out), "502 500006\n");
    words.extend([&*long; 2000]);
    let e = Command::new(program).args(&words).spawn().map(drop).map_err(|e| e.kind());
    same!(e, Err(ErrorKind::ArgumentListTooLong));
    Ok(())
}

fn random(program: &str) -> Outcome {
    let (a, b) = (read_child(program, &["0", "random"])?, read_child(program, &["0", "random"])?);
    same!(a.len() > 5, true);
    same!(a == b, false);
    Ok(())
}

fn handles(program: &str) -> Outcome {
    let (theirs, mut to) = io::pipe().map_err(said)?;
    let (from, back) = io::pipe().map_err(said)?;
    let mut c = one_pipe(program, &["0", "handles", "9", "5"]);
    let mut child = c.handle(9, theirs).handle(5, back).spawn().map_err(|e| not_started(program, e))?;
    // The command has the child's ends still.
    drop(c);
    to.write_all(b"through two pipes").map_err(said)?;
    drop(to);
    same!(io::read_to_string(from).map_err(said)?, "through two pipes");
    let out = io::read_to_string(child.stdout.take().ok_or("no pipe")?).map_err(said)?;
    same!(out, "open: [5, 9]\n");
    Ok(())
}

fn stop(program: &str) -> Outcome {
    // One that has not said that it wants to know. It waits by reading, see `child_kill`.
    fs::metadata(".").map_err(said)?;
    let mut c = one_pipe(program, &["0", "repeat"]);
    let mut c = c.stdin(Stdio::piped()).spawn().map_err(|e| not_started(program, e))?;
    if let Err(e) = c.stop() {
        let _ = c.kill();
        return Err(said(e));
    }
    let status = c.wait().map_err(said)?;
    same!((status.success(), status.code()), (false, None));
    // One that has.
    let mut c = one_pipe(program, &["7", "stop"]).spawn().map_err(|e| not_started(program, e))?;
    let mut out = BufReader::new(c.stdout.take().ok_or("no pipe")?).lines();
    let mut line = || out.next().unwrap_or(Ok("nothing".into())).map_err(said);
    let first = line()?;
    if first != "ready" {
        let _ = c.kill();
        return Err(first);
    }
    c.stop().map_err(said)?;
    same!(line()?, "asked: 1");
    c.stop().map_err(said)?;
    same!(line()?, "asked: 2");
    same!(c.wait().map_err(said)?.code(), Some(7));
    // And one that has ended.
    c.stop().map_err(said)
}

fn hold(program: &str) -> Outcome {
    let made = Made::new()?;
    let f = File::create(&made.file).map_err(said)?;
    f.unlock().map_err(said)?;
    let mut c = one_pipe(program, &["0", "lock", made.file.to_str().ok_or("a home that is no text")?]);
    let mut c = c.stdin(Stdio::piped()).spawn().map_err(|e| not_started(program, e))?;
    let mut line = String::new();
    BufReader::new(c.stdout.take().ok_or("no pipe")?).read_line(&mut line).map_err(said)?;
    same!(line, "locked\n");
    same!(got(f.try_lock())?, false);
    // It ends when its input does, without unlocking.
    drop(c.stdin.take());
    f.lock().map_err(said)
}

/// Both ends of a connection in this program, after a byte has gone through it. No second thread: a connection waits
/// for `accept`.
fn connected(ip: impl Into<std::net::IpAddr>) -> io::Result<(TcpListener, TcpStream, TcpStream)> {
    let l = TcpListener::bind((ip.into(), 0))?;
    let mut ours = TcpStream::connect(l.local_addr()?)?;
    let (mut theirs, from) = l.accept()?;
    assert_eq!(from, ours.local_addr()?);
    ours.write_all(b"!")?;
    theirs.read_exact(&mut [0])?;
    Ok((l, ours, theirs))
}

fn tcp(ip: impl Into<std::net::IpAddr>) -> Outcome {
    let ip = ip.into();
    let (l, mut ours, mut theirs) = connected(ip).map_err(said)?;
    let at = l.local_addr().map_err(said)?;
    same!((at.ip(), at.port() != 0), (ip, true));
    same!(ours.peer_addr().map_err(said)?, at);
    ours.write_all(b"a question").map_err(said)?;
    ours.shutdown(Shutdown::Write).map_err(said)?;
    same!(io::read_to_string(&theirs).map_err(said)?, "a question");
    theirs.write_all(b"an answer").map_err(said)?;
    let mut two = [0; 2];
    same!((ours.peek(&mut two).map_err(said)?, &two), (2, b"an"));
    drop(theirs);
    let mut text = String::new();
    ours.read_to_string(&mut text).map_err(said)?;
    same!(text, "an answer");
    Ok(())
}

fn refused() -> Outcome {
    let (l, ..) = connected(Ipv4Addr::LOCALHOST).map_err(said)?;
    let at = l.local_addr().map_err(said)?;
    let kind = |r: io::Result<TcpListener>| r.map(drop).map_err(|e| e.kind());
    same!(kind(TcpListener::bind(at)), Err(ErrorKind::AddrInUse));
    // An address that is given to nobody, for texts.
    same!(kind(TcpListener::bind("192.0.2.1:0")), Err(ErrorKind::AddrNotAvailable));
    drop(l);
    same!(TcpStream::connect(at).map(drop).map_err(|e| e.kind()), Err(ErrorKind::ConnectionRefused));
    Ok(())
}

fn udp() -> Outcome {
    let a = UdpSocket::bind("127.0.0.1:0").map_err(said)?;
    let b = UdpSocket::bind("127.0.0.1:0").map_err(said)?;
    let (at, from) = (b.local_addr().map_err(said)?, a.local_addr().map_err(said)?);
    let long = vec![7; 1472];
    for text in [&b"one"[..], b"", b"three", &long] {
        same!(a.send_to(text, at).map_err(said)?, text.len());
    }
    let mut buf = [0; 2000];
    same!(b.peek_from(&mut buf).map_err(said)?, (3, from));
    same!(b.recv_from(&mut buf).map_err(said)?, (3, from));
    same!(b.recv_from(&mut buf).map_err(said)?, (0, from));
    // The rest of this one is gone.
    same!(b.recv_from(&mut buf[..2]).map_err(said)?, (2, from));
    same!(&buf[..2], b"th");
    b.connect(from).map_err(said)?;
    same!(b.peer_addr().map_err(said)?, from);
    let n = b.recv(&mut buf).map_err(said)?;
    same!(buf[..n] == long[..], true);
    same!(b.send(b"back").map_err(said)?, 4);
    same!(a.recv_from(&mut buf).map_err(said)?, (4, at));
    Ok(())
}

fn net_time() -> Outcome {
    let (l, ours, _theirs) = connected(Ipv4Addr::LOCALHOST).map_err(said)?;
    let limit = Duration::from_millis(100);
    ours.set_read_timeout(Some(limit)).map_err(said)?;
    same!(ours.read_timeout().map_err(said)?, Some(limit));
    let (start, r) = (Instant::now(), (&ours).read(&mut [0]));
    same!(r.map_err(|e| e.kind()), Err(ErrorKind::WouldBlock));
    same!(start.elapsed() >= limit, true);
    l.set_nonblocking(true).map_err(said)?;
    same!(l.accept().map(drop).map_err(|e| e.kind()), Err(ErrorKind::WouldBlock));
    let at = l.local_addr().map_err(said)?;
    let third = TcpStream::connect_timeout(&at, Duration::from_secs(10)).map_err(said)?;
    same!(l.accept().map_err(said)?.1, third.local_addr().map_err(said)?);
    drop(l);
    let r = TcpStream::connect_timeout(&at, Duration::from_secs(10)).map(drop);
    same!(r.map_err(|e| e.kind()), Err(ErrorKind::ConnectionRefused));
    Ok(())
}

fn net_options() -> Outcome {
    let (_l, s, _theirs) = connected(Ipv4Addr::LOCALHOST).map_err(said)?;
    s.set_nodelay(true).map_err(said)?;
    same!(s.nodelay().map_err(said)?, true);
    s.set_ttl(9).map_err(said)?;
    same!(s.ttl().map_err(said)?, 9);
    same!(s.take_error().map_err(said)?.is_none(), true);
    let u = UdpSocket::bind("127.0.0.1:0").map_err(said)?;
    same!(u.broadcast().map_err(said)?, false);
    u.set_broadcast(true).map_err(said)?;
    same!(u.broadcast().map_err(said)?, true);
    u.set_multicast_ttl_v4(3).map_err(said)?;
    same!((u.multicast_ttl_v4().map_err(said)?, u.multicast_loop_v4().map_err(said)?), (3, true));
    Ok(())
}

fn group() -> Outcome {
    let (all, here) = (Ipv4Addr::new(224, 0, 0, 251), Ipv4Addr::LOCALHOST);
    let s = UdpSocket::bind("127.0.0.1:0").map_err(said)?;
    s.join_multicast_v4(&all, &here).map_err(said)?;
    s.leave_multicast_v4(&all, &here).map_err(said)?;
    let again = s.leave_multicast_v4(&all, &here).map_err(|e| e.kind());
    same!(again, Err(ErrorKind::AddrNotAvailable));
    Ok(())
}

fn host() -> Outcome {
    let name = std::net::hostname().map_err(said)?;
    println!("      {name:?}");
    same!((1..=253).contains(&name.len()), true);
    same!(name.to_str().is_some(), true);
    Ok(())
}

fn names() -> Outcome {
    let mut all = ("localhost", 80).to_socket_addrs().map_err(said)?;
    same!(all.any(|a| a == (Ipv4Addr::LOCALHOST, 80).into()), true);
    Ok(())
}

fn net_child(program: &str) -> Outcome {
    let (_l, ours, theirs) = connected(Ipv4Addr::LOCALHOST).map_err(said)?;
    let back = theirs.try_clone().map_err(said)?;
    let mut c = Command::new(program);
    c.args(["7", "repeat"]).stdin(OwnedHandle::from(theirs)).stdout(OwnedHandle::from(back));
    let mut child = c.spawn().map_err(|e| not_started(program, e))?;
    // The command has the child's end still.
    drop(c);
    (&ours).write_all(b"over there").map_err(said)?;
    ours.shutdown(Shutdown::Write).map_err(said)?;
    same!(io::read_to_string(&ours).map_err(said)?, "child: input: \"over there\"\n");
    same!(child.wait().map_err(said)?.code(), Some(7));
    Ok(())
}

#[cfg(not(target_arch = "x86_64"))]
fn avx2() -> Outcome {
    Err(NOT_X86.into())
}

/// Good either way: it says which. The processor has it if cpuid says so, and a program may use it if the kernel keeps
/// the registers: that is what xgetbv tells.
#[cfg(target_arch = "x86_64")]
fn avx2() -> Outcome {
    use std::arch::x86_64::{__cpuid, __cpuid_count, _xgetbv};
    #[target_feature(enable = "xsave")]
    fn xcr0() -> u64 {
        // SAFETY: asked for only where cpuid says that the kernel has turned it on.
        unsafe { _xgetbv(0) }
    }
    let one = __cpuid(1).ecx;
    let (xsave_on, avx) = (one >> 27 & 1 == 1, one >> 28 & 1 == 1);
    // SAFETY: as in `xcr0`.
    let kept = xsave_on && unsafe { xcr0() } & 6 == 6;
    let by_hand = kept && avx && __cpuid(0).eax >= 7 && __cpuid_count(7, 0).ebx >> 5 & 1 == 1;
    same!(is_x86_feature_detected!("avx2"), by_hand);
    println!("      avx2 is {}", if by_hand { "there" } else { "NOT there: only the detection was checked" });
    if by_hand {
        // Several at once, each with numbers of its own, where there are threads: they get in each other's way.
        let more: Vec<_> = (1..4).map_while(|n| thread::Builder::new().spawn(move || ymm_over_yields(n)).ok()).collect();
        println!("      {} threads at it", more.len() + 1);
        ymm_over_yields(0)?;
        for t in more {
            t.join().map_err(|_| "a thread panicked")??;
        }
    }
    Ok(())
}

/// Sixteen registers of eight numbers each. All but the last are added to in every round, with the kernel's yield
/// between. It is one piece of assembly, because compiled code keeps nothing in these registers over a call.
#[cfg(target_arch = "x86_64")]
fn ymm_over_yields(who: u32) -> Outcome {
    const ROUNDS: u32 = 2000;
    let mut all = [[0_u32; 8]; 16];
    for (i, n) in all.as_flattened_mut().iter_mut().enumerate() {
        *n = (who * 1000 + i as u32) * 0x0101_0101;
    }
    let add = all[15];
    let mut want = all;
    for reg in &mut want[..15] {
        for (n, a) in reg.iter_mut().zip(add) {
            *n = n.wrapping_add(a.wrapping_mul(ROUNDS));
        }
    }
    // SAFETY: called only where avx2 is there; reads and writes `all`, and SYS_YIELD has no pointers.
    unsafe {
        std::arch::asm!(
            ".irp n, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15",
            "vmovdqu ymm\\n, ymmword ptr [{all} + 32 * \\n]",
            ".endr",
            "2:",
            "mov eax, 4", // SYS_YIELD
            "syscall",
            ".irp n, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14",
            "vpaddd ymm\\n, ymm\\n, ymm15",
            ".endr",
            "dec {rounds:e}",
            "jnz 2b",
            ".irp n, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15",
            "vmovdqu ymmword ptr [{all} + 32 * \\n], ymm\\n",
            ".endr",
            "vzeroupper",
            all = in(reg) all.as_mut_ptr(),
            rounds = inout(reg) ROUNDS => _,
            out("rax") _, out("rcx") _, out("rdx") _, out("rsi") _, out("rdi") _,
            out("r8") _, out("r9") _, out("r10") _, out("r11") _,
            out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _,
            out("xmm6") _, out("xmm7") _, out("xmm8") _, out("xmm9") _, out("xmm10") _, out("xmm11") _,
            out("xmm12") _, out("xmm13") _, out("xmm14") _, out("xmm15") _,
            options(nostack),
        );
    }
    same!(all, want);
    Ok(())
}

fn since_1970() -> Result<Duration, String> {
    SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())
}

/// Good either way: it says which. Not set, the time is that since the start, and goes on.
fn clock_set() -> Outcome {
    if wall_clock_is_set() {
        println!("      it is set: {} s since 1970", since_1970()?.as_secs());
        return Ok(());
    }
    let first = since_1970()?;
    println!("      it is NOT SET: {} s since the start", first.as_secs());
    thread::sleep(Duration::from_millis(20));
    let then = since_1970()?;
    // Somebody may set it just now.
    same!(wall_clock_is_set() || then >= first + Duration::from_millis(20) && then.as_secs() < 365 * 86_400, true);
    Ok(())
}

fn system_time() -> Outcome {
    if !wall_clock_is_set() {
        return Err(NO_CLOCK.into());
    }
    same!(since_1970()?.as_secs() > 1_735_689_600, true);
    Ok(())
}
