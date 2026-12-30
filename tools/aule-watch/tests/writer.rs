// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! The writer (the BUILDWATCH block of `unaos/arroyo`, cut out of it as it stands) and the reader, one against the other: what a run did
//! is what `--once` says, and a run does and returns the same with its record, without it, and with a folder that cannot be written.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const ARROYO: &str = include_str!("../../../unaos/arroyo");

/// What arroyo has where the block stands, and a `check` of three steps. `$CASE` says what happens in the second.
const BEFORE: &str = "#!/bin/bash\nset -e\nWORKSPACE_DIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n_sha_base=0123abcd; _sha_suffix=; KERNEL_FEATURES='--features wc'\n";
const AFTER: &str = r#"
two() {
    case "${CASE:-}" in
        red) echo "error: two is red"; return 7 ;;
        slow) echo begun; sleep 30 ;;
        left) echo leaves; (sleep 30 & echo $! > "$WORKSPACE_DIR/left.pid") ;;
        exec) [ -n "${AGAIN:-}" ] || AGAIN=1 exec "$0" "$@" ;;
        nested) CASE=red "$0" check || echo "inner $?" ;;
        *) echo "two is well" ;;
    esac
}
unset two_rc
_run_open "$@" || :
case "${1:-}" in
    check)
        [ "${CASE:-}" != exec ] || two check
        _run_plan one two three
        _step_run one echo "one is well"
        two_rc=0; _step_run two two || two_rc=$?
        [ "$two_rc" -eq 0 ] || { echo "two gave $two_rc"; exit "$two_rc"; }
        [ "${CASE:-}" != errexit ] || { _step three; false; }
        _step_run three cat ;;
    test) echo serial; rm -f "$WORKSPACE_DIR/target/serial.log"; _run_boot_log "$WORKSPACE_DIR/target/serial.log"
        printf ':: A: -> PASS ::\n:: B: -> SKIP(no card) ::\n' > "$WORKSPACE_DIR/target/serial.log"
        exit_with="${2:-0}"; [ "$exit_with" -eq 0 ] || exit "$exit_with" ;;
    *) _run_drop; exit 1 ;;
esac
_run_done
"#;
/// The same script with no block: the build as it was before there was a record.
const NONE: &str = "_run_open() { :; }; _run_plan() { :; }; _step() { :; }; _run_drop() { :; }; _run_done() { :; }; _run_boot_log() { :; }; _step_run() { shift; \"$@\"; }\n";

struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str) -> Fixture {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("unaos/target")).unwrap();
        let from = ARROYO.find("# --- BUILDWATCH: the record of a run").expect("the block is in arroyo");
        let to = ARROYO.find("# --- Entry Point ---").unwrap();
        for (file, block) in [("arroyo", &ARROYO[from..to]), ("bare", NONE)] {
            let path = root.join("unaos").join(file);
            fs::write(&path, [BEFORE, block, AFTER].concat()).unwrap();
            assert!(Command::new("chmod").arg("+x").arg(path).status().unwrap().success());
        }
        Fixture(root)
    }
    fn unaos(&self) -> PathBuf {
        self.0.join("unaos")
    }
    fn cmd(&self, file: &str, case: &str, args: &[&str]) -> Command {
        let mut c = Command::new(self.unaos().join(file));
        c.args(args).env("CASE", case).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        for v in ["ARROYO_RUN", "ARROYO_RUN_PID", "ARROYO_RUN_VERB"] {
            c.env_remove(v); // this test may itself be a step of a recorded run
        }
        c
    }
    fn run(&self, file: &str, case: &str, args: &[&str]) -> Output {
        self.cmd(file, case, args).output().unwrap()
    }
    fn once(&self) -> String {
        let o = Command::new(env!("CARGO_BIN_EXE_aule-watch")).arg("--once").arg(self.unaos()).output().unwrap();
        assert!(o.status.success());
        String::from_utf8(o.stdout).unwrap()
    }
    fn only_run(&self) -> PathBuf {
        let mut d = fs::read_dir(self.unaos().join("target/runs")).unwrap();
        let one = d.next().unwrap().unwrap().path();
        assert!(d.next().is_none());
        one
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = Command::new("chmod").args(["-R", "u+w"]).arg(&self.0).status();
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wait(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn signal(name: &str, pid: impl std::fmt::Display) {
    Command::new("bash").arg("-c").arg(format!("kill -{name} {pid}")).status().unwrap();
}
fn in_step_two(t: &Path) -> bool {
    fs::read_dir(t.join("target/runs")).into_iter().flatten().flatten().any(|d| fs::read_to_string(d.path().join("two.log")).is_ok_and(|s| s.contains("begun")))
}

#[test]
fn what_a_run_does_is_the_same_with_and_without_its_record() {
    for (case, code, word) in [("", 0, "passed"), ("red", 7, "failed"), ("errexit", 1, "failed")] {
        let t = Fixture::new(&format!("same{case}"));
        let bare = t.run("bare", case, &["check"]);
        let on = t.run("arroyo", case, &["check"]);
        let said = t.once();
        assert!(said.lines().nth(1).is_some_and(|l| l.contains(word)), "{case}: {said}");
        // No folder can be made: a file is in its place; then a folder that may not be written.
        let runs = t.unaos().join("target/runs");
        fs::remove_dir_all(&runs).unwrap();
        fs::write(&runs, "").unwrap();
        let no_folder = t.run("arroyo", case, &["check"]);
        fs::remove_file(&runs).unwrap();
        fs::create_dir(&runs).unwrap();
        assert!(Command::new("chmod").arg("555").arg(&runs).status().unwrap().success());
        let read_only = t.run("arroyo", case, &["check"]);
        for o in [&bare, &on, &no_folder, &read_only] {
            assert_eq!(o.status.code(), Some(code), "{case}");
            assert_eq!(String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&bare.stdout), "{case}");
            assert_eq!(String::from_utf8_lossy(&o.stderr), "", "{case}");
        }
    }
}

#[test]
fn a_record_that_is_taken_away_in_the_middle_changes_nothing() {
    let t = Fixture::new("away");
    let c = t.cmd("arroyo", "slow", &["check"]).spawn().unwrap();
    wait("step two", || in_step_two(&t.unaos()));
    fs::remove_dir_all(t.unaos().join("target/runs")).unwrap();
    let sleep = child_of(c.id());
    signal("KILL", sleep); // the step's command dies of its own; the build goes on to say so
    let o = c.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(137));
    assert!(String::from_utf8_lossy(&o.stdout).contains("two gave 137"));
}

fn child_of(pid: u32) -> String {
    let mut out = String::new();
    wait("the child", || {
        let all = Command::new("ps").args(["-o", "pid=", "--ppid", &pid.to_string()]).output().unwrap();
        out = String::from_utf8_lossy(&all.stdout).trim().to_string();
        !out.is_empty() && !out.contains('\n')
    });
    out
}

fn stopped_by(name: &str, group: bool) {
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    let t = Fixture::new(&format!("stop{name}{group}"));
    let mut c: Child = t.cmd("arroyo", "slow", &["check"]).process_group(0).spawn().unwrap();
    wait("step two", || in_step_two(&t.unaos()));
    assert!(t.once().contains("1 running"), "{}", t.once());
    let sleep = child_of(c.id());
    signal(name, if group { format!("-- -{}", c.id()) } else { c.id().to_string() });
    if name == "INT" && !group {
        signal("INT", &sleep); // bash waits for its command before it acts on an INT that only it got
    }
    let status = c.wait().unwrap();
    signal("KILL", &sleep);
    assert!(status.signal().is_some() || status.code() != Some(0), "{status:?}");
    let said = t.once();
    let row = said.lines().nth(1).unwrap();
    let word = if name == "KILL" { "died" } else { "stopped" };
    assert!(row.contains(word) && row.contains("two"), "{name}: {said}");
}

#[test]
fn a_killed_run_is_stopped_or_died_and_never_passed() {
    for name in ["TERM", "HUP", "KILL"] {
        stopped_by(name, false);
    }
    for name in ["TERM", "INT", "HUP"] {
        stopped_by(name, true);
    }
}

#[test]
fn a_process_a_step_leaves_behind_does_not_hold_the_build() {
    let t = Fixture::new("left");
    let from = Instant::now();
    let o = t.run("arroyo", "left", &["check"]); // `output` reads the pipe to its end
    let took = from.elapsed();
    signal("KILL", fs::read_to_string(t.unaos().join("left.pid")).unwrap().trim());
    assert!(o.status.success() && took < Duration::from_secs(15), "{took:?}");
    assert!(t.once().contains("passed"));
}

#[test]
fn an_exec_goes_on_with_its_run_and_a_nested_arroyo_does_not_end_it() {
    let t = Fixture::new("exec");
    assert!(t.run("arroyo", "exec", &["check"]).status.success());
    let record = fs::read_to_string(t.only_run().join("record")).unwrap();
    assert_eq!(record.lines().filter(|l| l.starts_with("run\t")).count(), 1);
    assert_eq!(record.lines().filter(|l| l.starts_with("end\t")).count(), 1, "{record}");
    drop(t);
    let t = Fixture::new("nested");
    let o = t.run("arroyo", "nested", &["check"]);
    assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("inner 7"));
    let record = fs::read_to_string(t.only_run().join("record")).unwrap();
    assert_eq!(record.lines().filter(|l| l.starts_with("end\t")).count(), 1, "{record}");
    assert!(t.once().contains("passed"));
}

#[test]
fn a_boot_verb_keeps_its_serial_log_and_counts_its_skipped_lines() {
    for (args, word) in [(&["test"][..], "passed in part"), (&["test", "4"], "no result"), (&["test", "1"], "failed")] {
        let t = Fixture::new(&format!("boot{}", args.len() + args.last().unwrap().len()));
        // The caller sends the output to a file: that file is the step's log, by a second name.
        let out = t.0.join("mine.txt");
        t.cmd("arroyo", "", args).stdout(fs::File::create(&out).unwrap()).status().unwrap();
        let run = t.only_run();
        assert!(fs::read_to_string(run.join("boot.log")).unwrap().contains("SKIP"));
        assert_eq!(fs::read_to_string(run.join("output.log")).unwrap(), "serial\n");
        let said = t.once();
        assert!(said.contains(word), "{args:?}: {said}");
        fs::remove_file(t.unaos().join("target/serial.log")).unwrap(); // the next run does; this one's stays
        assert!(run.join("boot.log").exists());
        let _ = fs::remove_dir_all(&t.0);
    }
}

#[test]
fn no_run_for_an_unknown_verb_and_only_old_runs_are_tidied() {
    let t = Fixture::new("tidy");
    assert_eq!(t.run("arroyo", "", &["nonsense"]).status.code(), Some(1));
    let runs = t.unaos().join("target/runs");
    assert_eq!(fs::read_dir(&runs).unwrap().count(), 0);
    for i in 0..25 {
        let d = runs.join(format!("20200101T0000{i:02}Z-1"));
        fs::create_dir(&d).unwrap();
        fs::write(d.join("record"), if i == 0 { "una-run\t1\n" } else { "una-run\t1\nend\t1\t1\trc=0\tdone=1\t.\n" }).unwrap();
    }
    fs::create_dir(runs.join("mine")).unwrap();
    assert!(t.run("arroyo", "", &["check"]).status.success());
    // The new one and 19 before it; the oldest has no end and is not a week old by its folder; `mine` is nobody's run.
    assert_eq!(fs::read_dir(&runs).unwrap().count(), 20 + 1 + 1);
    assert!(runs.join("20200101T000000Z-1").exists() && !runs.join("20200101T000001Z-1").exists());
}
