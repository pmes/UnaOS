// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The supervisor: starts the program under the filter, answers what the filter hands over, and counts. It stands outside the
//! program's process tree and opens no socket; if the host's network is visible it first leaves it (`unshare`).

use crate::filter;
use crate::names;
use crate::read::Table;
use crate::report::{First, Proc, Stat, Stats};
use crate::stamps;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::CString;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::time::Instant;

/// `SECCOMP_IOWR(0, struct seccomp_notif)` and its answer.
const NOTIF_RECV: u64 = 0xc050_2100;
const NOTIF_SEND: u64 = 0xc018_2101;
const FLAG_NEW_LISTENER: u64 = 1 << 3;
const FLAG_WAIT_KILLABLE_RECV: u64 = 1 << 5;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Notif {
    id: u64,
    pid: u32,
    flags: u32,
    nr: i32,
    arch: u32,
    ip: u64,
    args: [u64; 6],
}

#[repr(C)]
struct Resp {
    id: u64,
    val: i64,
    error: i32,
    flags: u32,
}

pub struct Config {
    /// The one place the session may write: `/home/<user>/`.
    pub home: String,
    pub waive: BTreeSet<String>,
    /// `--waive threads:64` raises a limit instead of dropping it.
    pub raised: BTreeMap<String, u64>,
    /// Measure only: every answer is Linux's.
    pub off: bool,
    /// File times as the bench's next kernel gives them (`stamps.rs`).
    pub stamps: Option<stamps::Set>,
    pub room: stamps::Room,
    /// How far the volume's clock is off the host's, in ns, and whether somebody set it (not a battery clock alone).
    pub shift: i64,
    pub sure: bool,
    pub log: Option<std::fs::File>,
}

/// One call the filter handed over.
#[derive(Clone, Copy)]
pub struct Call {
    pub nr: u32,
    pub tid: u32,
    pub a: [u64; 6],
}

pub enum Reply {
    Linux,
    Value(i64),
}

pub struct Sup<'t> {
    pub t: &'t Table,
    pub cfg: Config,
    pub st: Stats,
    t0: Instant,
    me: u32,
    tgid: HashMap<u32, u32>,
    label: HashMap<u32, (String, String)>,
    stdio: Vec<(u64, u64)>,
    pub patches: Vec<(u64, Vec<u8>)>,
    peaks: BTreeMap<u32, Proc>,
    pub clock: stamps::Clock,
    pub fat_warned: bool,
}

/// A session process as `/proc` shows it.
pub struct Live {
    pub pid: u32,
    pub threads: u64,
}

pub fn status(pid: u32) -> HashMap<String, String> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    s.lines().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.to_string(), v.trim().to_string())).collect()
}

fn kib(m: &HashMap<String, String>, k: &str) -> u64 {
    m.get(k).and_then(|v| v.split(' ').next()).and_then(|v| v.parse().ok()).unwrap_or(0)
}

impl Sup<'_> {
    // ---- the program's memory ----
    pub fn peek(&self, c: &Call, va: u64, out: &mut [u8]) -> bool {
        std::fs::File::open(format!("/proc/{}/mem", c.tid)).is_ok_and(|f| f.read_exact_at(out, va).is_ok())
    }

    pub fn poke(&self, c: &Call, va: u64, data: &[u8]) -> bool {
        std::fs::OpenOptions::new().write(true).open(format!("/proc/{}/mem", c.tid)).is_ok_and(|f| f.write_all_at(data, va).is_ok())
    }

    pub fn u64_at(&self, c: &Call, va: u64) -> Option<u64> {
        let mut b = [0u8; 8];
        self.peek(c, va, &mut b).then(|| u64::from_le_bytes(b))
    }

    /// A string of at most `max` bytes. `None` = a bad pointer, or no end within `max` (the layer's `read_cstr`).
    pub fn cstr(&self, c: &Call, va: u64, max: usize) -> Option<Vec<u8>> {
        let f = std::fs::File::open(format!("/proc/{}/mem", c.tid)).ok()?;
        let (mut v, mut at) = (Vec::new(), va);
        while v.len() < max {
            let n = (4096 - (at & 4095)) as usize;
            let mut b = vec![0u8; n];
            f.read_exact_at(&mut b, at).ok()?;
            if let Some(i) = b.iter().position(|x| *x == 0) {
                v.extend(&b[..i]);
                return (v.len() < max).then_some(v);
            }
            v.extend(&b);
            at += n as u64;
        }
        None
    }

    // ---- who asks ----
    pub fn tgid(&mut self, tid: u32) -> u32 {
        // the host gives a dead thread's number out again: remembered only while that thread is there
        if let Some(p) = self.tgid.get(&tid).filter(|p| std::fs::metadata(format!("/proc/{p}/task/{tid}")).is_ok()) {
            return *p;
        }
        let p = status(tid).get("Tgid").and_then(|v| v.parse().ok()).unwrap_or(tid);
        self.tgid.insert(tid, p);
        p
    }

    pub fn threads_of(&self, tgid: u32) -> u64 {
        std::fs::read_dir(format!("/proc/{tgid}/task")).map_or(0, |d| d.count() as u64)
    }

    fn who(&mut self, tid: u32) -> (u32, String) {
        let p = self.tgid(tid);
        if let Some((n, _)) = self.label.get(&p) {
            return (p, n.clone());
        }
        // a fork that has not started its own program yet
        let exe = std::fs::read_link(format!("/proc/{p}/exe")).unwrap_or_default();
        (p, format!("{}*", exe.file_name().map_or("?".into(), |n| n.to_string_lossy().into_owned())))
    }

    pub fn session(&self) -> Vec<Live> {
        let mut out = Vec::new();
        let mut todo = vec![self.me];
        while let Some(p) = todo.pop() {
            let Ok(d) = std::fs::read_dir(format!("/proc/{p}/task")) else { continue };
            for t in d.flatten() {
                let s = std::fs::read_to_string(t.path().join("children")).unwrap_or_default();
                for c in s.split_whitespace().filter_map(|x| x.parse::<u32>().ok()) {
                    todo.push(c);
                    let stat = std::fs::read_to_string(format!("/proc/{c}/stat")).unwrap_or_default();
                    let f: Vec<&str> = stat.rsplit(')').next().unwrap_or("").split_whitespace().collect();
                    if f.first().is_some_and(|s| *s != "Z" && *s != "X") {
                        out.push(Live { pid: c, threads: f.get(17).and_then(|v| v.parse().ok()).unwrap_or(1) });
                    }
                }
            }
        }
        out
    }

    // ---- what is counted ----
    fn count(&mut self, m: u8, id: &str, c: &Call, call: String, answer: String, cite: &str) {
        let (pid, program) = self.who(c.tid);
        let at = self.t0.elapsed().as_secs_f64();
        let m = match m {
            0 => &mut self.st.ruled,
            1 => &mut self.st.waived,
            _ => &mut self.st.unshaped,
        };
        let s: &mut Stat = m.entry(id.to_string()).or_default();
        s.count += 1;
        *s.by_program.entry(program.clone()).or_default() += 1;
        let first = s.first.is_none();
        if first {
            s.first = Some(First { at, pid, program: program.clone(), call: call.clone(), answer: answer.clone(), cite: cite.into() });
        }
        if s.count <= 400 {
            if let Some(f) = &mut self.cfg.log {
                let _ = writeln!(f, "{at:.6}\t{pid}\t{program}\t{id}\t{call}\t{answer}");
            }
        }
    }

    /// The layer's answer differs from Linux's under the name `id`. `true` = give it; `false` = waived, Linux answers.
    pub fn rule(&mut self, id: &str, c: &Call, call: String, v: i64, cite: &str) -> bool {
        let waived = self.cfg.off || self.cfg.waive.iter().any(|w| w == id || w.strip_suffix('*').is_some_and(|p| id.starts_with(p)));
        let said = if v < 0 { names::errno(v) } else { v.to_string() };
        self.count(waived as u8, id, c, call, said, cite);
        !waived
    }

    pub fn unshaped(&mut self, kind: &str, c: &Call, call: String) {
        debug_assert!(crate::report::UNSHAPED.iter().any(|u| u.0 == kind), "{kind}");
        self.count(2, kind, c, call, "Linux answers".into(), "-");
    }

    pub fn note(&mut self, tid: u32, what: &str) {
        let (pid, program) = self.who(tid);
        let at = self.t0.elapsed().as_secs_f64();
        if let Some(f) = &mut self.cfg.log {
            let _ = writeln!(f, "{at:.6}\t{pid}\t{program}\t-\t{what}\t");
        }
    }

    /// Does `dev`/`ino` name the lane's own stdin, stdout or stderr? They stand for the shell window.
    pub fn is_console(&self, m: &std::fs::Metadata) -> bool {
        self.stdio.contains(&(m.dev(), m.ino()))
    }

    /// A process is about to become another program: close the record of the one it was.
    pub fn started(&mut self, tgid: u32, program: String, args: String) {
        self.st.execs += 1;
        self.peak(tgid, None);
        if let Some(p) = self.peaks.remove(&tgid).filter(|p| !p.program.is_empty()) {
            self.st.procs.push(p);
        }
        self.label.insert(tgid, (program, args));
    }

    pub fn peak(&mut self, pid: u32, code: Option<u64>) {
        let m = status(pid);
        if m.is_empty() {
            return;
        }
        let l = self.label.get(&pid).cloned();
        let p = self.peaks.entry(pid).or_default();
        p.pid = pid;
        if let Some((a, b)) = l {
            (p.program, p.label) = (a, b);
        }
        p.hwm_kib = p.hwm_kib.max(kib(&m, "VmHWM"));
        p.vm_kib = p.vm_kib.max(kib(&m, "VmPeak"));
        p.threads = p.threads.max(kib(&m, "Threads"));
        p.code = code.or(p.code);
    }

    fn sample(&mut self) {
        let mut rss = 0;
        let live = self.session();
        self.at_once(live.len() as u64, live.iter().map(|l| l.threads).sum());
        for l in live {
            self.peak(l.pid, None);
            let s = std::fs::read_to_string(format!("/proc/{}/statm", l.pid)).unwrap_or_default();
            rss += s.split(' ').nth(1).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 4;
        }
        self.st.peak_rss_kib = self.st.peak_rss_kib.max(rss);
    }

    pub fn at_once(&mut self, procs: u64, threads: u64) {
        self.st.peak_procs = self.st.peak_procs.max(procs);
        self.st.peak_threads = self.st.peak_threads.max(threads);
        self.st.peak_not_first = self.st.peak_not_first.max(threads.saturating_sub(procs));
    }

    /// A limit of the table, unless raised or waived on the command line.
    pub fn limit(&self, name: &str, v: u64) -> u64 {
        if self.cfg.off { u64::MAX } else { self.cfg.raised.get(name).copied().unwrap_or(v) }
    }

    /// A duplicate of the program's descriptor `fd` (the same open file: the same offset).
    pub fn dup_fd(&mut self, c: &Call, fd: u64) -> Option<OwnedFd> {
        let p = self.tgid(c.tid);
        unsafe {
            let pf = libc::syscall(libc::SYS_pidfd_open, p, 0) as i32;
            if pf < 0 {
                return None;
            }
            let pf = OwnedFd::from_raw_fd(pf);
            let d = libc::syscall(libc::SYS_pidfd_getfd, pf.as_raw_fd(), fd as i32, 0) as i32;
            (d >= 0).then(|| OwnedFd::from_raw_fd(d))
        }
    }
}

fn os(what: &str) -> String {
    format!("{what}: {}", std::io::Error::last_os_error())
}

/// Leave any network but loopback. No socket: `/proc/self/net/dev` is read.
pub fn seal() -> Result<(), String> {
    let dev = std::fs::read_to_string("/proc/self/net/dev").map_err(|e| format!("/proc/self/net/dev: {e}"))?;
    let other = dev.lines().skip(2).filter_map(|l| l.split(':').next()).any(|n| n.trim() != "lo");
    if other && unsafe { libc::unshare(libc::CLONE_NEWNET) } != 0 {
        return Err(os("unshare the network"));
    }
    Ok(())
}

/// Run `argv` as UnaOS would answer it. Returns the program's exit code and everything counted.
pub fn run(t: &Table, cfg: Config, argv: &[String]) -> Result<Stats, String> {
    seal()?;
    let prog = filter::program(t);
    let args: Vec<CString> = argv.iter().map(|a| CString::new(a.as_str()).map_err(|e| e.to_string())).collect::<Result<_, _>>()?;
    let exe = which(&argv[0]).ok_or(format!("{}: not found", argv[0]))?;
    let exe = CString::new(exe).map_err(|e| e.to_string())?;
    let mut ptrs: Vec<*const libc::c_char> = args.iter().map(|a| a.as_ptr()).collect();
    ptrs.push(std::ptr::null());
    let envs: Vec<CString> = std::env::vars().filter_map(|(k, v)| CString::new(format!("{k}={v}")).ok()).collect();
    let mut envp: Vec<*const libc::c_char> = envs.iter().map(|a| a.as_ptr()).collect();
    envp.push(std::ptr::null());
    let one_core = !cfg.off && !cfg.waive.contains("cores");
    let fds = if cfg.off || cfg.waive.contains("fds") { None } else { Some(cfg.raised.get("fds").copied().unwrap_or(t.limits.fds)) };
    let patches = if cfg.off || cfg.waive.contains("clock") { Vec::new() } else { crate::vdso::patches(t.acts.get(&228).is_some_and(|e| e.kind == crate::read::Kind::Shape("clock+wall".into())))? };
    let stdio = (0..3).filter_map(|n| std::fs::metadata(format!("/proc/self/fd/{n}")).ok()).map(|m| (m.dev(), m.ino())).collect();

    let (mut up, mut down) = ([0i32; 2], [0i32; 2]);
    unsafe {
        if libc::pipe2(up.as_mut_ptr(), libc::O_CLOEXEC) != 0 || libc::pipe2(down.as_mut_ptr(), libc::O_CLOEXEC) != 0 {
            return Err(os("pipe"));
        }
        // orphans of the session come to the lane, as they go to process 1 there
        libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1);
    }
    let child = unsafe { libc::fork() };
    if child < 0 {
        return Err(os("fork"));
    }
    if child == 0 {
        // only async-signal-safe calls from here to execve
        unsafe {
            if let Some(n) = fds {
                let r = libc::rlimit { rlim_cur: n, rlim_max: n };
                libc::setrlimit(libc::RLIMIT_NOFILE, &r);
            }
            if one_core {
                let mut s: libc::cpu_set_t = std::mem::zeroed();
                libc::CPU_SET(0, &mut s);
                libc::sched_setaffinity(0, std::mem::size_of_val(&s), &s);
            }
            libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
            let p = libc::sock_fprog { len: prog.len() as u16, filter: prog.as_ptr() as *mut _ };
            let l = libc::syscall(libc::SYS_seccomp, libc::SECCOMP_SET_MODE_FILTER, FLAG_NEW_LISTENER | FLAG_WAIT_KILLABLE_RECV, &p) as i32;
            let l = if l < 0 { -*libc::__errno_location() } else { l };
            libc::write(up[1], &l as *const i32 as *const _, 4);
            let mut go = 0u8;
            libc::read(down[0], &mut go as *mut u8 as *mut _, 1);
            libc::close(l);
            libc::execve(exe.as_ptr(), ptrs.as_ptr(), envp.as_ptr());
            let m = b"una-lane: execve of the program failed\n";
            libc::write(2, m.as_ptr() as *const _, m.len());
            libc::_exit(127);
        }
    }
    let child = child as u32;
    let (up_r, down_w) = unsafe {
        libc::close(up[1]);
        libc::close(down[0]);
        (OwnedFd::from_raw_fd(up[0]), OwnedFd::from_raw_fd(down[1]))
    };
    let mut b = [0u8; 4];
    std::fs::File::from(up_r).read_exact(&mut b).map_err(|e| format!("the child: {e}"))?;
    let l = i32::from_le_bytes(b);
    if l < 0 {
        return Err(format!("this kernel refuses a filter with a listener: {}", std::io::Error::from_raw_os_error(-l)));
    }
    let mut s = Sup {
        t, cfg, st: Stats::default(), t0: Instant::now(), me: std::process::id(), tgid: HashMap::new(), label: HashMap::new(), stdio, patches, peaks: BTreeMap::new(),
        clock: stamps::Clock::default(), fat_warned: false,
    };
    s.stamps_begin()?;
    let listener = s.dup_fd(&Call { nr: 0, tid: child, a: [0; 6] }, l as u64).ok_or_else(|| os("take the listener"))?;
    std::fs::File::from(down_w).write_all(&[1]).map_err(|e| e.to_string())?;
    let code = s.serve(&listener, child);
    s.st.code = code;
    s.stamps_end();
    s.st.stamps = s.stamps_report();
    s.st.wall = s.t0.elapsed().as_secs_f64();
    // the session is its first program's lifetime (mod.rs run_inner): end what is left
    for p in s.session() {
        unsafe { libc::kill(p.pid as i32, libc::SIGKILL) };
    }
    s.st.procs.extend(std::mem::take(&mut s.peaks).into_values().filter(|p| !p.program.is_empty()));
    Ok(s.st)
}

impl Sup<'_> {
    fn serve(&mut self, l: &OwnedFd, root: u32) -> i32 {
        let mut code = None;
        let mut next = Instant::now();
        loop {
            if Instant::now() >= next {
                self.sample();
                next = Instant::now() + std::time::Duration::from_millis(100);
                let mut st = 0;
                loop {
                    let p = unsafe { libc::waitpid(-1, &mut st, libc::WNOHANG) };
                    if p <= 0 {
                        break;
                    }
                    if p as u32 == root {
                        code = Some(if libc::WIFEXITED(st) { libc::WEXITSTATUS(st) } else { 128 + libc::WTERMSIG(st) });
                    }
                }
                if let Some(c) = code {
                    return c;
                }
            }
            let mut pf = libc::pollfd { fd: l.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            let n = unsafe { libc::poll(&mut pf, 1, 20) };
            if n <= 0 || pf.revents & libc::POLLIN == 0 {
                if pf.revents & libc::POLLHUP != 0 {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                continue;
            }
            let mut q = Notif::default();
            if unsafe { libc::ioctl(l.as_raw_fd(), NOTIF_RECV as _, &mut q) } != 0 {
                continue; // the asker died meanwhile
            }
            self.st.asked += 1;
            let c = Call { nr: q.nr as u32, tid: q.pid, a: q.args };
            let r = match self.answer(&c) {
                Reply::Linux => Resp { id: q.id, val: 0, error: 0, flags: 1 },
                Reply::Value(v) if (-4095..0).contains(&v) => Resp { id: q.id, val: 0, error: v as i32, flags: 0 },
                Reply::Value(v) => Resp { id: q.id, val: v, error: 0, flags: 0 },
            };
            unsafe { libc::ioctl(l.as_raw_fd(), NOTIF_SEND as _, &r) };
        }
    }
}

pub fn which(name: &str) -> Option<String> {
    if name.contains('/') {
        return std::fs::canonicalize(name).ok().map(|p| p.to_string_lossy().into_owned());
    }
    std::env::var("PATH").ok()?.split(':').map(|d| format!("{d}/{name}")).find(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file()))
}
