// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! What a run counted, and how it is printed.

use crate::names;
use crate::read::{Kind, Table};
use std::collections::BTreeMap;
use std::fmt::Write;

/// Where the lane cannot give UnaOS's answer. `(kind, what a count counts, what is not judged)`. Printed at every run.
pub const UNSHAPED: &[(&str, &str, &str)] = &[
    ("loader", "programs started that ask for an interpreter", "the host's own ld.so loads them; UnaOS's ldso_core refuses a glibc program by name (SR2144) and carries its own bounds"),
    ("mmap-address", "mmap calls that hint an address", "UnaOS ignores the hint and places maps in its two windows"),
    ("resident-budget", "sysinfo calls", "UnaOS bounds resident pages by its heap share and frame pool; see the peak below"),
    ("signal-mask", "mask changes in a process of more than one thread", "UnaOS keeps one mask for the whole process (signal.rs)"),
    ("signal-delivery", "handlers that ran and returned", "UnaOS enters a handler at a system call's end only; a fault is never delivered to one"),
    ("dir-order", "directory reads", "the order of names is the volume's"),
    ("unlinked-open", "unlinks of a file some process has open or mapped", "UnaOS names an open file by its path: later reads find nothing"),
    ("renamed-open", "renames of a file some process has open or mapped", "the same"),
    ("pipe-partial-write", "writes over 4096 bytes into a pipe", "UnaOS takes what fits and returns; Linux waits until all is written"),
    ("futex-shared", "futex calls without the private flag", "UnaOS keys a futex by address space: one shared by two processes never wakes"),
    ("futex-realtime", "futex waits with a deadline on the real-time clock", "UnaOS compares it with its uptime; Linux with the date"),
    ("vfork-memory", "vfork, or clone with CLONE_VM and CLONE_VFORK", "UnaOS gives a plain fork: the child cannot tell the parent of a failed execve through memory"),
    ("socketpair-stream", "socketpairs that are not SOCK_STREAM", "UnaOS serves them as a byte stream, without message bounds"),
    ("iov-clamp", "readv and writev calls", "UnaOS stops at the first element over 1 MiB"),
    ("wait4-rusage", "wait4 calls that ask for resource use", "UnaOS does not write it"),
    ("sleep-absolute", "clock_nanosleep calls with a flag", "UnaOS reads the time as a span"),
    ("fsync", "fsync and fdatasync calls", "whether the disk wrote its cache out, and what a power cut would lose, cannot be shown here"),
    ("fsync-folder", "of these, on a folder", "the same"),
    ("msync", "msync calls", "UnaOS writes the pages and flushes no device"),
    ("o-sync", "opens with O_SYNC or O_DSYNC", "UnaOS drops the flag"),
    ("exec-self", "execve of /proc/self/exe", "answered by Linux, as UnaOS answers it"),
];

#[derive(Debug, Clone)]
pub struct First {
    pub at: f64,
    pub pid: u32,
    pub program: String,
    pub call: String,
    pub answer: String,
    pub cite: String,
}

#[derive(Debug, Default, Clone)]
pub struct Stat {
    pub count: u64,
    pub by_program: BTreeMap<String, u64>,
    pub first: Option<First>,
}

#[derive(Debug, Default, Clone)]
pub struct Proc {
    pub pid: u32,
    pub program: String,
    pub label: String,
    pub hwm_kib: u64,
    pub vm_kib: u64,
    pub threads: u64,
    pub code: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Stats {
    /// Answers that differ from Linux's, given.
    pub ruled: BTreeMap<String, Stat>,
    /// The same, waived: Linux answered.
    pub waived: BTreeMap<String, Stat>,
    pub unshaped: BTreeMap<String, Stat>,
    pub procs: Vec<Proc>,
    pub execs: u64,
    pub vdso: u64,
    pub asked: u64,
    pub peak_threads: u64,
    pub peak_not_first: u64,
    pub peak_procs: u64,
    pub peak_rss_kib: u64,
    pub wall: f64,
    pub code: i32,
    /// The file-time set's own words, if one was asked for.
    pub stamps: String,
}

fn table(out: &mut String, title: &str, m: &BTreeMap<String, Stat>) {
    let _ = writeln!(out, "\n{title}: {} kinds, {} calls", m.len(), m.values().map(|s| s.count).sum::<u64>());
    let mut v: Vec<_> = m.iter().collect();
    v.sort_by(|a, b| a.1.first.as_ref().map(|f| f.at).partial_cmp(&b.1.first.as_ref().map(|f| f.at)).unwrap());
    for (id, s) in v {
        let who: Vec<String> = s.by_program.iter().map(|(p, n)| format!("{p} {n}")).collect();
        let _ = writeln!(out, "  {id:<24} {:>8}  {}", s.count, who.join(", "));
        if let Some(f) = &s.first {
            let _ = writeln!(out, "      first at {:.3} s, {}[{}]: {} -> {}   ({})", f.at, f.program, f.pid, f.call, f.answer, f.cite);
        }
    }
}

pub fn render(t: &Table, s: &Stats, off: bool) -> String {
    let mut o = String::new();
    table(&mut o, "ANSWERED AS UNAOS DOES, where Linux would answer otherwise (in order of first use)", &s.ruled);
    table(&mut o, if off { "SHAPING OFF: Linux answered, where UnaOS would answer otherwise" } else { "WAIVED: Linux answered, where UnaOS would answer otherwise" }, &s.waived);
    let _ = writeln!(o, "\nPROCESSES: {} programs started; at once at most {} processes, {} threads ({} not the first of their process)", s.execs, s.peak_procs, s.peak_threads, s.peak_not_first);
    let mut p = s.procs.clone();
    p.sort_by_key(|p| std::cmp::Reverse(p.hwm_kib));
    for p in p.iter().take(12) {
        let _ = writeln!(o, "  {:>7} MiB resident {:>7} MiB mapped {:>3} threads  exit {:<4} {} {}", p.hwm_kib / 1024, p.vm_kib / 1024, p.threads,
            p.code.map_or("-".into(), |c| c.to_string()), p.program, p.label);
    }
    let _ = writeln!(o, "  sum of all at one moment (sampled): {} MiB resident", s.peak_rss_kib / 1024);
    o += &s.stamps;
    let _ = writeln!(o, "\nUNSHAPED, not judged by this run:");
    for (k, what, why) in UNSHAPED {
        let n = s.unshaped.get(*k).map_or(0, |s| s.count);
        let _ = writeln!(o, "  {k:<20} {n:>8}  {what}; {why}");
        if let (true, Some(s)) = (k.starts_with("fsync"), s.unshaped.get(*k)) {
            let _ = writeln!(o, "      by {}", s.by_program.iter().map(|(p, n)| format!("{p} {n}")).collect::<Vec<_>>().join(", "));
        }
        if let (true, Some(f)) = (k.ends_with("-open"), s.unshaped.get(*k).and_then(|s| s.first.as_ref())) {
            let _ = writeln!(o, "      first at {:.3} s, {}[{}]: {}", f.at, f.program, f.pid, f.call);
        }
    }
    let _ = writeln!(o, "\nHAND-WRITTEN: {} lines of hand.tsv stand for {} of the {} calls served; {} say the answer is not Linux's",
        t.hand.len(), t.acts.values().filter(|e| !matches!(e.kind, Kind::Const(_))).count(), t.acts.len(), t.hand.iter().filter(|h| h.basis != "-").count());
    let _ = writeln!(o, "RUN: exit {} after {:.1} s; {} calls asked, {} vDSO images patched", s.code, s.wall, s.asked, s.vdso);
    let l: Vec<String> = UNSHAPED.iter().map(|(k, _, _)| format!("{k}={}", s.unshaped.get(*k).map_or(0, |s| s.count))).collect();
    let _ = writeln!(o, "una-lane: exit={} NOT JUDGED: {}", s.code, l.join(" "));
    o
}

/// `una-lane table`: the whole table, one line a call.
pub fn table_text(t: &Table) -> String {
    let mut o = String::new();
    let k = |k: &Kind| match k {
        Kind::Const(v) => format!("answers {}", if *v < 0 { names::errno(*v) } else { v.to_string() }),
        Kind::Linux => "as Linux".into(),
        Kind::Shape(s) => format!("shape {s}"),
    };
    for (n, e) in &t.acts {
        let _ = writeln!(o, "{n:>4} {:<18} {:<18} {:<14} {:<8} {}", names::name(*n), k(&e.kind), e.cite, e.basis, e.note);
        for (_, (c, g)) in t.guards.iter().filter(|(k, _)| k.split('-').next() == Some(n.to_string().as_str())) {
            let _ = writeln!(o, "       first, if {g}: {c}");
        }
        for ((_, s), e) in t.sub.range((*n, 0)..=(*n, u64::MAX)) {
            let _ = writeln!(o, "       request {s:<#8x}   {:<18} {:<14} {:<8} {}", k(&e.kind), e.cite, e.basis, e.note);
        }
        if let Some((v, c)) = t.sub_default.get(n) {
            let _ = writeln!(o, "       any other request {} {c}", names::errno(*v));
        }
    }
    let _ = writeln!(o, "every other number: ENOSYS");
    for (_, (c, g)) in t.guards.iter().filter(|(k, _)| !k.starts_with(|c: char| c.is_ascii_digit())) {
        let _ = writeln!(o, "before the table, if {g}: {c}");
    }
    for (w, e) in &t.extra {
        let _ = writeln!(o, "{w}: {} {} {}", e.cite, e.basis, e.note);
    }
    let l = &t.limits;
    let exec = if l.exec_joint { format!("{} bytes for all strings, {} more for each,", l.exec_bytes, l.exec_each) } else { format!("{} strings {} bytes", l.exec_args, l.exec_bytes) };
    let _ = writeln!(o, "limits: fds {} threads {} processes {} file {} execve {exec} {} each, read/write {}, poll {}, fixed image {:#x}..{:#x}",
        l.fds, l.threads, l.procs, l.max_file, l.exec_str, l.rw_clamp, l.poll, l.window_lo, l.window_hi);
    let _ = writeln!(o, "limit cites: {:?}", t.limit_cites);
    let _ = writeln!(o, "rlimits: {:?}\nuname: {:?}\npaths: {:?}\nsocketpair: domain {} types {:?}; a thread needs flags {:#x}",
        t.rlimits, t.uname, t.special, t.sock_domain, t.sock_types, t.thread_flags);
    let _ = writeln!(o, "hand-written lines: {}", t.hand.len());
    o
}
