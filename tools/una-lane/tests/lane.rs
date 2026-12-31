// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The lane against its own table: a static program with no libc asks, and is told what the table says; with the rule waived it
//! is told something else.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use una_lane::{names, read};

#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;

const LANE: &str = env!("CARGO_BIN_EXE_una-lane");

fn table() -> read::Table {
    let m = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = m.join("../../unaos/crates/kernel/src/arch/x86_64/linuxabi").canonicalize().unwrap();
    read::table(&dir, &std::fs::read_to_string(m.join("hand.tsv")).unwrap()).unwrap_or_else(|p| panic!("{}", p.join("\n")))
}

/// The folder with the probe in it, or why there is none.
fn probe() -> Result<&'static PathBuf, &'static String> {
    static P: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    P.get_or_init(|| {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("lane-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/probe/probe.rs");
        for (out, base) in [("probe", "0x400000"), ("high.elf", "0x5000000")] {
            let r = Command::new(std::env::var("RUSTC").unwrap_or("rustc".into()))
                .args(["--edition", "2024", "-O", "-Cpanic=abort", "-Crelocation-model=static", "-Clink-args=-nostdlib -nostartfiles -static"])
                .arg(format!("-Clink-arg=-Wl,--image-base={base}"))
                .arg("-o").arg(d.join(out)).arg(&src).output();
            match r {
                Ok(o) if o.status.success() => {}
                Ok(o) => panic!("the probe does not build: {}", String::from_utf8_lossy(&o.stderr)),
                Err(e) => return Err(format!("no rustc: {e}")),
            }
        }
        let r = lane_in(&d, &d, "ok", &[], &[]);
        if r.0 == 4 { Err(r.2) } else { Ok(d) }
    })
    .as_ref()
}

/// `(exit code, name=value lines, all it printed)`
fn lane_in(bin: &Path, home: &Path, case: &str, args: &[String], opts: &[&str]) -> (i32, BTreeMap<String, i64>, String) {
    // `reuse` hands out process numbers: in a space of its own
    let mut c = Command::new(if case == "reuse" { "unshare" } else { LANE });
    if case == "reuse" {
        c.args(["--pid", "--fork", "--mount-proc", LANE]);
    }
    let o = c.arg("run").arg("--home").arg(home).args(opts).arg("--").arg(bin.join("probe")).arg(case).args(args)
        .current_dir(home).stdin(Stdio::null()).output().unwrap();
    let s = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let v = s.lines().filter_map(|l| l.split_once('=')).filter(|(k, _)| k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .filter_map(|(k, v)| Some((k.to_string(), v.parse().ok()?))).collect();
    (o.status.code().unwrap_or(-1), v, s)
}

struct Told(BTreeMap<String, i64>, String);
impl Told {
    #[track_caller]
    fn is(&self, k: &str, v: i64) {
        assert_eq!(self.0.get(k), Some(&v), "{k}\n{}", self.1);
    }
    fn at(&self, k: &str) -> i64 {
        *self.0.get(k).unwrap_or_else(|| panic!("no {k}\n{}", self.1))
    }
}

/// Run a case in a folder of its own. `None` = the lane cannot run here (said on one line).
fn ask(case: &str, args: &[String], opts: &[&str]) -> Option<Told> {
    let bin = match probe() {
        Ok(d) => d,
        Err(e) => {
            test_fetch::skipped(e.lines().next().unwrap_or("?"));
            return None;
        }
    };
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let home = bin.join(format!("{case}-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&home).unwrap();
    for (n, body, mode) in [("run.sh", "#!/bin/sh\n", 0o755), ("plain", "x", 0o644)] {
        std::fs::write(home.join(n), body).unwrap();
        std::fs::set_permissions(home.join(n), PermissionsExt::from_mode(mode)).unwrap();
    }
    std::fs::copy(bin.join("high.elf"), home.join("high.elf")).unwrap();
    std::fs::copy(bin.join("probe"), home.join("noexec.elf")).unwrap();
    std::fs::set_permissions(home.join("noexec.elf"), PermissionsExt::from_mode(0o644)).unwrap();
    let (code, v, all) = lane_in(bin, &home, case, args, opts);
    assert_eq!(code, 0, "{case}\n{all}");
    let _ = std::fs::remove_dir_all(&home);
    Some(Told(v, all))
}

#[test]
fn a_call_with_no_arm_is_enosys() {
    let t = table();
    let gone: Vec<String> = (0..=names::LAST).filter(|n| !t.acts.contains_key(n))
        .filter(|n| !matches!(n, 335 | 336)) // Linux's own probe traps: it takes them before any filter, and ends the caller
        .map(|n| n.to_string()).collect();
    assert!(gone.len() > 300, "{}", gone.len());
    for some in gone.chunks(200) {
        // over 256 arguments the program would not even start (`exec.args`)
        let Some(r) = ask("absent", some, &[]) else { return };
        for n in some {
            r.is(n, -38);
        }
    }
    // the four a build misses, by name, and what Linux says when one is waived
    for n in ["137", "265", "280", "439"] {
        assert!(gone.iter().any(|g| g == n), "{n}");
    }
    let w = ask("absent", &["137".into(), "265".into()], &["--waive", "statfs"]).unwrap();
    assert_ne!(w.at("137"), -38);
    w.is("265", -38);
}

#[test]
fn ioctl_knows_a_terminal_and_nothing_else() {
    let Some(r) = ask("ioctl", &[], &[]) else { return };
    let no = table().sub_default[&16].0;
    r.is("fionbio", no);
    r.is("tcgets_pipe", no);
    r.is("tcgets_console", 0);
    r.is("winsize", 0);
    r.is("cols", 80);
    let w = ask("ioctl", &[], &["--waive", "ioctl.FIONBIO"]).unwrap();
    w.is("fionbio", 0);
    let w = ask("ioctl", &[], &["--set", "rung7"]).unwrap();
    w.is("fionbio", 0);
    w.is("tcgets_console", 0);
}

#[test]
fn requests_with_no_arm_get_the_tables_default() {
    let t = table();
    let Some(r) = ask("fcntl", &[], &[]) else { return };
    r.is("setlk", t.sub_default[&72].0);
    r.is("dupfd", 1);
    r.is("getfd", 0);
    r.is("setfl", 0);
    ask("fcntl", &[], &["--waive", "fcntl.*"]).unwrap().is("setlk", 0);
    let r = ask("prctl", &[], &[]).unwrap();
    r.is("setname", 0);
    r.is("getname", 0);
    r.is("name0", b'l' as i64);
    r.is("dumpable", t.sub_default[&157].0);
    r.is("arch", t.sub_default[&158].0);
    assert!(ask("prctl", &[], &["--waive", "prctl.0x3"]).unwrap().at("dumpable") >= 0);
    let r = ask("futex", &[], &[]).unwrap();
    r.is("wake", 0);
    r.is("wait", -11);
    r.is("lock_pi", t.sub_default[&202].0);
    ask("futex", &[], &["--waive", "futex.0x6"]).unwrap().is("lock_pi", -1);
}

#[test]
fn a_file_has_no_execute_bit_and_no_time_by_descriptor() {
    let Some(r) = ask("stat", &[], &[]) else { return };
    for (k, v) in [("stat", 0), ("mode", 0o100644), ("mtime", 0), ("nlink", 1), ("fmtime", 0), ("fxmtime", 0), ("xnsec", 0), ("missing", -2)] {
        r.is(k, v);
    }
    assert!(r.at("xmtime") > 1_700_000_000, "{}", r.1);
    assert!(r.at("inode") & 1 == 1);
    r.is("access_x", 0);
    r.is("access_w", -13);
    let w = ask("stat", &[], &["--waive", "stat.fdtime,stat.mode"]).unwrap();
    w.is("mode", 0o100755);
    w.is("mtime", 0);
    assert_eq!(w.at("fxmtime"), w.at("xmtime"));
    assert!(ask("stat", &[], &["--waive", "stat.time"]).unwrap().at("mtime") > 1_700_000_000);
    ask("stat", &[], &["--waive", "access.*"]).unwrap().is("access_x", -13);
}

#[test]
fn there_is_no_dev_proc_or_sys() {
    let Some(r) = ask("paths", &[], &[]) else { return };
    for k in ["null", "maps", "cgroup", "dotdot", "statproc", "chdir", "nolink"] {
        r.is(k, -2);
    }
    r.is("exe", 1);
    r.is("exe0", b'/' as i64);
    r.is("link", -22);
    let w = ask("paths", &[], &["--waive", "path./dev/null"]).unwrap();
    assert!(w.at("null") >= 0);
    w.is("maps", -2);
}

#[test]
fn writing_is_for_the_home_and_a_rename_never_replaces() {
    let Some(r) = ask("write", &[], &[]) else { return };
    r.is("inside", 1);
    for k in ["outside", "existing", "mkdir", "unlink", "onto"] {
        r.is(k, -13);
    }
    r.is("fresh", 0);
    assert!(!Path::new("/etc/una-lane-probe").exists());
    ask("write", &[], &["--waive", "rename.exists"]).unwrap().is("onto", 0);
}

#[test]
fn a_file_ends_at_the_layers_limits() {
    let t = table();
    let Some(r) = ask("files", &[], &[]) else { return };
    let mib = t.limits.rw_clamp as i64;
    for (k, v) in [("limit", 0), ("over", -27), ("back", 0), ("write", mib), ("at", mib), ("read", mib), ("last", 7), ("sync", 0), ("punch", -95), ("whence", -22)] {
        r.is(k, v);
    }
    r.is("fds", t.limits.fds as i64);
    let w = ask("files", &[], &["--waive", "write.clamp,file.size,fds"]).unwrap();
    w.is("over", 0);
    w.is("write", 3 * mib);
    assert!(w.at("fds") > t.limits.fds as i64);
}

#[test]
fn memory_is_never_writable_and_executable() {
    let Some(r) = ask("memory", &[], &[]) else { return };
    for (k, v) in [("mmap_wx", -13), ("mmap", 1), ("protect_wx", -13), ("protect", 0), ("hint", 0), ("dontneed", 0)] {
        r.is(k, v);
    }
    let w = ask("memory", &[], &["--waive", "m*"]).unwrap();
    assert!(w.at("mmap_wx") > 0);
    w.is("protect_wx", 0);
    w.is("hint", -22);
}

#[test]
fn the_machine_is_one_core_and_its_clock_is_uptime() {
    let t = table();
    let Some(r) = ask("machine", &[], &[]) else { return };
    r.is("release0", t.uname[2].as_bytes()[0] as i64);
    r.is("sys_u", 1);
    r.is("affinity", 8);
    r.is("mask", 1);
    r.is("files", t.limits.fds as i64);
    r.is("setlimit", 0);
    r.is("dup_after", 1);
    r.is("usage", 0);
    let r = ask("clock", &[], &[]).unwrap();
    r.is("call", 0);
    r.is("rest", 0);
    r.is("vrest", 0);
    for k in ["sec", "vsec"] {
        assert!((0..1_000_000_000).contains(&r.at(k)), "{k}\n{}", r.1);
    }
    let w = ask("clock", &[], &["--waive", "clock"]).unwrap();
    assert!(w.at("sec") > 1_700_000_000 && w.at("vsec") > 1_700_000_000, "{}", w.1);
}

#[test]
fn threads_and_processes_stop_at_the_layers_number() {
    let t = table();
    let Some(r) = ask("threads", &[], &[]) else { return };
    r.is("started", t.limits.threads as i64);
    r.is("last", -11);
    ask("threads", &[], &["--set", "rung7"]).unwrap().is("started", 64);
    let r = ask("procs", &[], &[]).unwrap();
    r.is("running", t.limits.procs as i64);
    r.is("last", -11);
}

#[test]
fn a_spawned_child_shares_no_memory() {
    let Some(r) = ask("spawn", &[], &[]) else { return };
    r.is("child", 1);
    r.is("seen", 0);
    ask("spawn", &[], &["--waive", "clone.vfork"]).unwrap().is("seen", 5);
}

#[test]
fn a_program_is_started_as_the_layer_starts_it() {
    let Some(r) = ask("exec", &[], &[]) else { return };
    for (k, v) in [("script", -8), ("args257", -7), ("window", -8), ("missing", -2), ("nobit", 0)] {
        r.is(k, v);
    }
    let w = ask("exec", &[], &["--waive", "exec.args,exec.nobit"]).unwrap();
    w.is("args257", -2);
    w.is("nobit", 9);
}

#[test]
fn no_socket_but_a_pair_and_nothing_left_of_the_network() {
    let Some(r) = ask("socket", &[], &[]) else { return };
    r.is("inet", -38);
    r.is("pair_inet", -97);
    r.is("pair", 0);
    r.is("name", -88);
    assert!(r.1.contains("socketpair-stream           1"), "{}", r.1);
    // The seal, from outside, while a program runs: the lane's process holds no socket, and neither it nor the program sees
    // an interface but loopback, although this test was started where others may be seen.
    let bin = probe().unwrap();
    let mut p = Command::new(LANE).arg("run").arg("--home").arg(bin).arg("--").arg(bin.join("probe")).arg("wait").stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
    let kids = format!("/proc/{0}/task/{0}/children", p.id());
    let (mut seen, end) = (None, std::time::Instant::now() + std::time::Duration::from_secs(20));
    while seen.is_none() && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(20));
        let k = std::fs::read_to_string(&kids).unwrap_or_default();
        seen = k.split_whitespace().next().map(String::from).filter(|k| std::fs::read_link(format!("/proc/{k}/exe")).is_ok_and(|e| e.ends_with("probe")));
    }
    let kid = seen.expect("the program starts");
    let mut fds = 0;
    for f in std::fs::read_dir(format!("/proc/{}/fd", p.id())).unwrap().flatten() {
        let l = std::fs::read_link(f.path()).unwrap_or_default().to_string_lossy().into_owned();
        assert!(!l.starts_with("socket:"), "the supervisor holds {l}");
        fds += 1;
    }
    assert!(fds > 3, "the check looked at nothing");
    for who in [p.id().to_string(), kid] {
        let dev = std::fs::read_to_string(format!("/proc/{who}/net/dev")).unwrap();
        let other: Vec<&str> = dev.lines().skip(2).filter(|l| !l.trim_start().starts_with("lo:")).collect();
        assert!(dev.lines().count() > 2 && other.is_empty(), "{who} sees {other:?}");
    }
    assert!(p.wait().unwrap().success());
}

#[test]
fn small_bounds_hold() {
    let Some(r) = ask("poll", &[], &[]) else { return };
    for (k, v) in [("many", -22), ("few", 1), ("random", 4096), ("waitid", -22)] {
        r.is(k, v);
    }
    ask("poll", &[], &["--waive", "getrandom.clamp"]).unwrap().is("random", 5000);
}

#[test]
fn what_is_not_judged_is_counted_on_the_last_line() {
    for opts in [&[][..], &["--off"][..]] {
        let Some(r) = ask("unshaped", &[], opts) else { return };
        for (k, v) in [("done", 1), ("syncs", if opts.is_empty() { 0 } else { 1 })] {
            r.is(k, v);
        }
        let last = r.1.lines().rfind(|l| l.starts_with("una-lane: exit=")).unwrap();
        for k in ["futex-shared=1", "dir-order=1", "renamed-open=1", "unlinked-open=1", "signal-mask=0", "fsync=2", "msync=1", "o-sync=1"] {
            assert!(last.contains(k), "{opts:?} {k}: {last}");
        }
        for (k, _, _) in una_lane::report::UNSHAPED {
            assert!(last.contains(&format!(" {k}=")), "{k}: {last}");
        }
    }
}

/// This tree's copy with the calls of the bench's added and its answers named: the shapes of hand-bench.tsv are asked, though
/// the bench's source is not here. `(folder, hand file)`
fn like_the_benchs(open_is_replaced: bool) -> (PathBuf, PathBuf) {
    let m = Path::new(env!("CARGO_MANIFEST_DIR"));
    let crates = m.join("../../unaos/crates").canonicalize().unwrap();
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("like-bench-{}-{open_is_replaced}", std::process::id()));
    let abi = "kernel/src/arch/x86_64/linuxabi";
    let mut files: Vec<String> = std::fs::read_dir(crates.join(abi)).unwrap().flatten().map(|e| format!("{abi}/{}", e.file_name().to_string_lossy())).collect();
    files.extend(["kernel/src/shell.rs", "kernel/src/fs/vfs.rs", "kernel/src/fs/bootdisk.rs", "una-abi/src/lib.rs"].map(String::from));
    for f in files {
        let mut b = std::fs::read_to_string(crates.join(&f)).unwrap();
        for (n, from, with) in [
            ("sys3.rs", "332 => statx(p, a),", "332 => statx(p, a),\n        86 | 265 | 137 | 138 | 235 | 261 | 280 | 160 | 92 | 439 => statx(p, a),"),
            ("sys.rs", "        72 => do_fcntl(", "        72 if (5..=7).contains(&a[1]) => locks(p, a),\n        72 => do_fcntl("),
            ("fd.rs", "/// A fresh pipe:", "pub const NULL: &str = \"/dev/null\";\n/// A fresh pipe:"),
        ] {
            if f == format!("{abi}/{n}") {
                assert!(b.contains(from), "{f} has no {from:?}: this test's edit is stale");
                b = b.replacen(from, with, 1);
            }
        }
        let p = to.join(&f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap();
    }
    let mut h = String::new();
    let hand = std::fs::read_to_string(m.join("hand.tsv")).unwrap();
    let print = |k: &str| hand.lines().find(|l| l.starts_with(&format!("{k}\t"))).unwrap().split('\t').nth(4).unwrap().to_string();
    for l in hand.lines() {
        let mut c: Vec<&str> = l.split('\t').collect();
        if c.len() == 7 {
            c[1] = match (c[0], c[1]) {
                ("91,93", _) => "chmod+rw",
                ("229", k) => k,
                (_, "stat") => "stat+kept",
                (_, "open") => "open+place",
                (_, "mkdir") => "mkdir+seen",
                (_, "unlink") => "unlink+seen",
                (_, "rename") => if open_is_replaced { "rename+open" } else { "rename+over" },
                (_, "chmod") => "chmod+rw",
                (_, "clock") => "clock+wall",
                (_, "access") => "access+mode",
                (_, "execve") => "execve+mode",
                (_, "ioctl") => "ioctl+con",
                (_, "fsync") => "fsync+flush",
                (_, "sleep") => "linux",
                ("302", _) => "rlimit+fixed",
                (_, k) => k,
            };
        }
        h.push_str(&c.join("\t"));
        h.push('\n');
    }
    let (statx, fcntl, pipe) = (print("332"), print("72"), print("pipe"));
    for (k, s) in [("86,265", "link"), ("137,138", "statfs"), ("235,261,280", "utimens"), ("160", "rlimit+fixed"), ("92", "chown"), ("439", "access+mode")] {
        h.push_str(&format!("{k}\t{s}\tsys3.rs:1\tstatx\t{statx}\tread\tasked by a test\n"));
    }
    h.push_str(&format!("72/5,72/6,72/7\tlinux\tsys.rs:1\tdo_fcntl\t{fcntl}\t-\tlocks\npath:/dev/null\tlinux\tfd.rs:1\tnew_pipe\t{pipe}\tread\tthere\n"));
    let why = read::table(&to.join(abi), &h).unwrap_err();
    assert_eq!(why.len(), 1, "{why:#?}");
    let g = why[0].rsplit('(').next().unwrap().trim_end_matches(')');
    h.push_str(&format!("72-if\tnote\tsys.rs:1\tguard\t{g}\tread\tlocks\n"));
    std::fs::write(to.join("hand.tsv"), h).unwrap();
    (to.join(abi), to.join("hand.tsv"))
}

#[test]
fn a_layer_that_keeps_times_dates_and_open_files() {
    let (dir, hand) = like_the_benchs(false);
    let base = ["--linuxabi", dir.to_str().unwrap(), "--hand", hand.to_str().unwrap()];
    let Some(r) = ask("kept", &[], &base) else { return };
    let (s, d) = (0o100755, 1_100_000_000);
    for (k, v) in [
        ("mode_script", s), ("mode_plain", 0o100644), ("mode_noexec", s), ("utimens", 0), ("stat", 0), ("lstat", 0), ("fstat", 0), ("newfstatat", 0), ("statx", 0),
        ("utimes", 0), ("futimesat", 0), ("us_mtime", 1_300_000_000), ("us_mtime_ns", 123_456_000),
        ("mtime", d), ("mtime_ns", 987_654_321), ("atime", 1_000_000_000), ("atime_ns", 123_456_789), ("xmtime", d), ("xmtime_ns", 987_654_321),
        ("utimens_out", -1), ("utimens_none", -2), ("utimens_flag", -22), ("mkdir_there", -17), ("mkdir_out", -13), ("unlink_none", -2), ("unlink_out", -13),
        ("onto", 0), ("onto_open", -16), ("onto_folder", -13), ("chmod", 0), ("chmod_ro", -1), ("fchmod_ro", -1), ("chown", 0), ("chown_other", -1),
        ("link", -1), ("link_there", -17), ("link_none", -2), ("statfs", 0), ("volume", 0x554e_4146), ("free", 1), ("fstatfs", 0), ("access2", 0),
        ("limit", -1), ("limit_same", 0), ("clock_bad", -22), ("rest", 0), ("null", 1), ("null_mode", 0o020666), ("tty", -2), ("onto_null", -13),
        ("new_dev", -13), ("setlk", 0), ("ofd", -22),
        ("access_x", 0), ("access_x_plain", -13), ("access_x_elf", 0), ("access_x_null", -13), ("access_bad", -22), ("exec_plain", -13), ("exec_folder", -13),
        ("exec_script", 0), ("exec_elf", 0), ("winsize_pipe", -25), ("winsize_pipe0", -25), ("winsize", 0), ("sync_folder", 0), ("sync_file", 0), ("sync_pipe", -22),
        ("cwd64", 0), ("cwd32", 0), ("sleep_until_past", 0), ("sleep_until_now", 0), ("slept_s", 0), ("futimes", 0), ("rmdir_dev", -13), ("unlink_dev", -13), ("mkdir_dev", -13),
    ] {
        r.is(k, v);
    }
    // each of the four that tell a time tells the same one: the names repeat, once a call
    for k in ["mtime=1100000000", "mtime_ns=987654321", "atime=1000000000", "atime_ns=123456789"] {
        assert_eq!(r.1.lines().filter(|l| *l == k).count(), 4, "{k}\n{}", r.1);
    }
    assert_eq!(r.1.lines().filter(|l| *l == "us_mtime_ns=123456000").count(), 2, "{}", r.1);
    for k in ["date", "vdate", "vcoarse", "time"] {
        assert!(r.at(k) > 1_700_000_000, "{k}\n{}", r.1);
    }
    for k in ["uptime", "vuptime"] {
        assert!((0..1_000_000_000).contains(&r.at(k)), "{k}\n{}", r.1);
    }
    r.is("vbad", -22);
    assert!(!Path::new("/dev/una-lane-probe").exists());
    // waived, Linux answers
    let w = ask("kept", &[], &[&base[..], &["--waive", "link,chmod.refused,rlimit.set"]].concat()).unwrap();
    for k in ["link", "chmod_ro", "limit"] {
        w.is(k, 0);
    }
    ask("kept", &[], &[&base[..], &["--waive", "rename.open"]].concat()).unwrap().is("onto_open", 0);
    assert!(r.1.contains(" fsync=3 fsync-folder=1 ") && r.1.contains("      by probe 3") && Path::new("/dev/null").exists(), "{}", r.1);
    // a later copy replaces a file that is open
    let (dir, hand) = like_the_benchs(true);
    ask("kept", &[], &["--linuxabi", dir.to_str().unwrap(), "--hand", hand.to_str().unwrap()]).unwrap().is("onto_open", 0);
    // the filter lets a lock through without asking, and the last line names no loss of an open file
    assert!(r.1.contains("unlinked-open=0 renamed-open=0") && !r.1.contains("fcntl.F_SETLK "), "{}", r.1);
}

#[test]
fn off_shapes_nothing() {
    let Some(r) = ask("ioctl", &[], &["--off"]) else { return };
    r.is("fionbio", 0);
    assert!(r.1.contains("SHAPING OFF: Linux answered") && r.1.contains("ioctl.FIONBIO"), "{}", r.1);
    assert!(ask("clock", &[], &["--off"]).unwrap().at("vsec") > 1_700_000_000);
    assert_eq!(ask("threads", &[], &["--off"]).unwrap().at("started"), 80);
}

/// The bench's next file times (57), (58): one rising sequence, in the order of the writes and not of the questions.
#[test]
fn stamps_rise_in_the_order_of_the_writes() {
    if let Ok(bin) = probe() {
        // a file of another volume, dated a little ahead: the home's sequence does not go on from it
        let f = std::fs::File::create(bin.join("elsewhere")).unwrap();
        f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_millis(1900)).unwrap();
    }
    let Some(r) = ask("stamps", &[], &["--set", "stamps-ns"]) else { return };
    r.is("below_given", 1);
    assert!(r.1.contains("; 0 answers lay ahead of the clock"), "{}", r.1);
    for (k, v) in [("rising", 1), ("again", 1), ("by_fd", 1), ("set", 0), ("given", 1_000_000_000_000_000_007), ("omitted", 1_000_000_000_000_000_007), ("fresh", 1), ("odd", -22)] {
        r.is(k, v);
    }
    assert_ne!((r.at("a_ns"), r.at("b_ns")), (0, 0));
    // b keeps no nanoseconds: the next whole second, and c, written after it, stays above it
    for opts in [["--no-room", "*/b"], ["--no-room-every", "2"]] {
        let r = ask("stamps", &[], &["--set", "stamps-ns", opts[0], opts[1]]).unwrap();
        for (k, v) in [("rising", 1), ("b_ns", 0), ("c_above_b", 1), ("by_fd", 1)] {
            r.is(k, v);
        }
        assert!(r.1.contains("1 files with no room for nanoseconds"), "{}", r.1);
        assert!(!r.1.contains(" 0 answers lay ahead"), "{}", r.1);
    }
}

#[test]
fn stamps_on_fat_are_whole_seconds_and_say_so() {
    let Some(r) = ask("stamps", &[], &["--set", "stamps-fat"]) else { return };
    for (k, v) in [("a_ns", 0), ("b_ns", 0), ("set", 0), ("given", 1_000_000_000_000_000_000)] {
        r.is(k, v);
    }
    assert_eq!(r.1.matches("within two seconds of a build is not built again").count(), 1, "{}", r.1);
    assert_eq!(r.at("a_sec") % 2, 0);
    // and neither set is on by itself
    ask("stamps", &[], &[]).unwrap().is("set", -38);
}

/// A long build passes the end of the host's process numbers, and they begin again: what the lane knew of a number is of somebody else.
#[test]
fn a_number_used_again_is_another_process() {
    let Some(r) = ask("reuse", &[], &["--waive", "path.*,open.write"]) else { return };
    for (k, v) in [("same_number", 1), ("fstat", 0), ("size", 1)] {
        r.is(k, v);
    }
}

/// Two runs on one volume, the second with the clock two hours back (rule 3 at d3440535e): the stamps go on, and it is said once.
#[test]
fn a_clock_set_back_between_two_runs_keeps_the_order_and_is_said_once() {
    let bin = match probe() {
        Ok(d) => d,
        Err(e) => return test_fetch::skipped(e.lines().next().unwrap_or("?")),
    };
    let home = bin.join("clockback");
    std::fs::create_dir_all(&home).unwrap();
    let first = lane_in(bin, &home, "stamps", &[], &["--set", "stamps-ns"]);
    let second = lane_in(bin, &home, "stamps", &[], &["--set", "stamps-ns", "--clock-shift", "-7200"]);
    for r in [&first, &second] {
        assert_eq!((r.0, r.1["rising"]), (0, 1), "{}", r.2);
    }
    assert!(second.1["a_sec"] >= first.1["a_sec"], "{}", second.2);
    let said = |s: &str| s.matches("behind the last file time of this volume").count();
    assert_eq!((said(&first.2), said(&second.2)), (0, 1), "{}", second.2);
    assert!(second.2.contains("the clock is 7199 s behind") || second.2.contains("the clock is 7200 s behind"), "{}", second.2);
}

/// The sets of file times over a copy that keeps times itself (the bench's shapes): its checks, the set's stamps.
#[test]
fn the_sets_of_file_times_stand_over_a_copy_that_keeps_times() {
    let (dir, hand) = like_the_benchs(false);
    let base = ["--linuxabi", dir.to_str().unwrap(), "--hand", hand.to_str().unwrap()];
    let Some(r) = ask("stamps", &[], &[&base[..], &["--set", "stamps-ns", "--no-room", "*/b"]].concat()) else { return };
    for (k, v) in [
        ("rising", 1), ("b_ns", 0), ("c_above_b", 1), ("by_fd", 1), ("set", 0), ("given", 1_000_000_000_000_000_007), ("omitted", 1_000_000_000_000_000_007), ("below_given", 1),
        ("odd", -22), ("utimes", 0), ("by_utimes", 1_000_000_000_000_008_000), ("futimesat", 0), ("by_futimesat", 1_000_000_001_000_009_000), ("utimes_odd", -22), ("over", 0), ("over_kept", 1),
    ] {
        r.is(k, v);
    }
    assert!(r.1.contains("1 files with no room") && r.1.contains("times set by a program, by path"), "{}", r.1);
    let f = ask("stamps", &[], &[&base[..], &["--set", "stamps-fat"]].concat()).unwrap();
    for (k, v) in [("a_ns", 0), ("given", 1_000_000_000_000_000_000), ("by_futimesat", 1_000_000_000_000_000_000)] {
        f.is(k, v);
    }
    // the copy's own refusals stay: `kept` sets a time outside the home, on nothing, and with a flag that is none
    let k = ask("kept", &[], &[&base[..], &["--set", "stamps-ns"]].concat()).unwrap();
    for (n, v) in [("utimens", 0), ("utimens_out", -1), ("utimens_none", -2), ("utimens_flag", -22), ("mtime", 1_100_000_000), ("mtime_ns", 987_654_321)] {
        k.is(n, v);
    }
    // and in our own copy the two are still refused
    let o = ask("stamps", &[], &["--set", "stamps-ns"]).unwrap();
    o.is("utimes", -38);
    o.is("futimesat", -38);
}
