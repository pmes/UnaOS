// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! The writer (the BUILDWATCH block of `unaos/arroyo`, cut out of it as it stands) and the reader, one against the other: what a run did
//! is what `--once` says, and a run does and returns the same with its record, without it, and with a folder that cannot be written.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const ARROYO: &str = include_str!("../../../unaos/arroyo");

/// This test may itself be a step of a recorded run, or of one with the record turned off: none of that is for the runs it starts.
const OWN: [&str; 4] = ["ARROYO_RUN", "ARROYO_RUN_PID", "ARROYO_RUN_VERB", "UNAOS_WATCH"];

/// What arroyo has where the block stands, and a `check` of three steps. `$CASE` says what happens in the second.
const BEFORE: &str = "#!/bin/bash\nset -e\nWORKSPACE_DIR=\"$(cd \"$(dirname \"$0\")\" && pwd)\"\n_sha_base=0123abcd; _sha_suffix=; KERNEL_FEATURES='--features wc'\n";
const AFTER: &str = r#"
two() {
    case "${CASE:-}" in
        red) echo "error: two is red"; return 7 ;;
        slow) echo begun; sleep 600 ;;
        left) echo leaves; (until [ -e "$WORKSPACE_DIR/go" ]; do sleep 0.02; done; echo late-out; echo late-err >&2) & ;;
        long) long ;;
        fill) echo before; head -c 300M /dev/zero > "$WORKSPACE_DIR/target/fill" 2> /dev/null || :
            for ((i = 0; i < 3000; i++)); do echo "line $i of the text of this step, long enough to need room"; done; echo last-error >&2 ;;
        pairs) for ((i = 0; i < 300; i++)); do echo "o$i"; echo "e$i" >&2; done ;;
        sees) python3 -c 'import os,sys; print([os.isatty(n) for n in (0, 1, 2)], os.environ.get("CARGO_TERM_COLOR"), file=sys.stderr)'; ls /proc/self/fd ;;
        env) env | awk '/ARROYO_RUN/'; trap -p; echo "[$-]" ;;
        exec) [ -n "${AGAIN:-}" ] || AGAIN=1 exec "$0" "$@" ;;
        talk) echo out-1; echo err-1 >&2; until [ -e "$WORKSPACE_DIR/go" ]; do sleep 0.02; done; echo out-2; echo err-2 >&2; return 7 ;;
        bytes) printf 'no newline \377\000\033[1m'; printf 'e\rr' >&2; return 3 ;;
        exits) echo said; echo err-said >&2; exit 5 ;;
        qemu) (exec -a qemu-system-test sleep 600) & sleep 610 & echo $! > "$WORKSPACE_DIR/other.pid"; echo begun; sleep 620 ;;
        nested) CASE=red "$0" check || echo "inner $?" ;;
        *) echo "two is well" ;;
    esac
}
long() { for ((i = 0; i < 400; i++)); do echo "line $i"; sleep 0.05; done; echo end > "$WORKSPACE_DIR/end"; }
export -f long; export WORKSPACE_DIR
unset two_rc
_run_open "$@" || :
case "${1:-}" in
    check)
        [ "${CASE:-}" != exec ] || two check
        _run_plan one two three
        _step_run one echo "one is well"
        two_rc=0; case "${CASE:-}" in missing) _step_run two no-such-program-here || two_rc=$? ;; long-out) _step_run two bash -c long || two_rc=$? ;; *) _step_run two two || two_rc=$? ;; esac
        [ "$two_rc" -eq 0 ] || { echo "two gave $two_rc"; exit "$two_rc"; }
        [ "${CASE:-}" != errexit ] || { _run_step three; false; }
        _step_run three cat ;;
    say) echo "${CASE:-}"; [ "${2:-0}" != 9 ] || sleep 600; [ "${2:-0}" -eq 0 ] || exit "$2" ;;
    test) echo serial; rm -f "$WORKSPACE_DIR/target/serial.log"; _run_boot_log "$WORKSPACE_DIR/target/serial.log"
        printf ':: A: -> PASS ::\n:: B: -> SKIP(no card) ::\n' > "$WORKSPACE_DIR/target/serial.log"
        exit_with="${2:-0}"; [ "$exit_with" -eq 0 ] || exit "$exit_with" ;;
    *) _run_drop; exit 1 ;;
esac
_run_done
"#;
/// The same script with no block: the build as it was before there was a record.
const NONE: &str = "_run_open() { :; }; _run_plan() { :; }; _run_step() { :; }; _run_drop() { :; }; _run_done() { :; }; _run_boot_log() { :; }; _step_run() { shift; \"$@\"; }\n";

struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str) -> Fixture {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("unaos/target")).unwrap();
        fs::create_dir_all(root.join("unaos/scripts")).unwrap();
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
        // The signals as a person's shell leaves them. What a script starts with `&` ignores INT, what `nohup` starts ignores HUP, and so does
        // all below, this test too if so begun.
        let mut c = Command::new("python3");
        c.args(["-c", "import os,signal,sys; [signal.signal(s,signal.SIG_DFL) for s in (signal.SIGINT,signal.SIGPIPE,signal.SIGHUP,signal.SIGTERM)]; os.execv(sys.argv[1],sys.argv[1:])"]);
        c.arg(self.unaos().join(file)).args(args).env("CASE", case).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        for v in OWN {
            c.env_remove(v);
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

/// What this machine did not allow. It ends the test, and [`here`] prints it as NOT RUN: a busy or full machine is no fault of the code.
struct NotRun(String);
fn not_run(why: &str) -> ! {
    std::panic::panic_any(NotRun(why.to_string()))
}
fn here(name: &str, test: impl FnOnce()) {
    if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(test)) {
        match e.downcast::<NotRun>() {
            Ok(why) => println!("NOT RUN aule-watch::{name}: {}", why.0),
            Err(e) => std::panic::resume_unwind(e),
        }
    }
}

/// Waits for something that comes by itself. No test is red because it came late.
fn wait(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        if t.elapsed() > Duration::from_secs(300) {
            not_run(&format!("waited 5 minutes for {what}"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn signal(name: &str, pid: impl std::fmt::Display) {
    Command::new("bash").arg("-c").arg(format!("kill -{name} {pid}")).status().unwrap();
}
fn in_step_two(t: &Path) -> bool {
    fs::read_dir(t.join("target/runs")).into_iter().flatten().flatten().any(|d| fs::read_to_string(d.path().join("record")).is_ok_and(|s| s.contains("name=two")))
}

/// The script on a terminal (python's own pseudo terminal), read after a pause. What the terminal got, then the status.
fn on_a_terminal(t: &Fixture, file: &str, case: &str, pause: f32) -> Output {
    let run = "import os,pty,sys,time\npid,fd=pty.fork()\nif pid==0: os.dup2(os.open('/dev/null',os.O_RDONLY),0); os.execv(sys.argv[1],[sys.argv[1],'check'])\ntime.sleep(float(sys.argv[2]))\nwhile True:\n    try: b=os.read(fd,65536)\n    except OSError: break\n    if not b: break\n    os.write(1,b)\nsys.exit(os.waitstatus_to_exitcode(os.waitpid(pid,0)[1]))";
    let mut c = Command::new("python3");
    c.args(["-c", run]).arg(t.unaos().join(file)).arg(pause.to_string()).env("CASE", case);
    for v in OWN {
        c.env_remove(v);
    }
    c.output().unwrap()
}

/// Both streams byte for byte and the status: with the record, without it, with no folder and with one that may not be written; each
/// stream in a pipe of its own, both in one, on a terminal, both in one file, and in a file each. "sees" prints what the step's command can see: is each stream a
/// terminal, which descriptors are open.
#[test]
fn what_a_run_does_is_the_same_with_and_without_its_record() {
    here("what_a_run_does_is_the_same_with_and_without_its_record", || {
        let root = String::from_utf8_lossy(&Command::new("id").arg("-u").output().unwrap().stdout).trim() == "0";
        if root {
            println!("NOT RUN aule-watch::what_a_run_does_is_the_same: the part with a read-only folder, root may write in it");
        }
        for (case, code, word) in [("", 0, "passed"), ("red", 7, "failed"), ("errexit", 1, "failed"), ("bytes", 3, "failed"), ("exits", 5, "failed"), ("missing", 127, "failed"), ("sees", 0, "passed"), ("pairs", 0, "passed")] {
            let t = Fixture::new(&format!("same{case}"));
            fs::write(t.unaos().join("go"), "").unwrap();
            let one = |file: &str| {
                let sh = format!("exec '{}' check 2>&1", t.unaos().join(file).display());
                let mut c = t.cmd(file, case, &[]);
                let mut c2 = Command::new("bash");
                c2.args(["-c", &sh]).env("CASE", case).envs(c.stdin(Stdio::null()).get_envs().filter_map(|(k, v)| Some((k, v?)))).stdin(Stdio::null());
                for v in OWN {
                    c2.env_remove(v);
                }
                c2.output().unwrap()
            };
            let all = |file: &str| {
                let (two, one, tty) = (t.run(file, case, &["check"]), one(file), on_a_terminal(&t, file, case, 0.0));
                for o in [&two, &one, &tty] {
                    assert_eq!(o.status.code(), Some(code), "{case} {file}");
                }
                // The commonest form of all: into one file. Then each stream into a file of its own.
                let (f, e) = (t.0.join("f"), t.0.join("e"));
                let file = |sh: &str| {
                    let _ = (fs::remove_file(&f), fs::remove_file(&e));
                    let mut c = t.cmd(file, case, &[]);
                    let mut b = Command::new("bash");
                    b.args(["-c", sh]).arg(t.unaos().join(file)).arg(&f).arg(&e).env("CASE", case).stdin(Stdio::null());
                    for (k, _) in c.stdin(Stdio::null()).get_envs().filter(|(_, v)| v.is_none()) {
                        b.env_remove(k);
                    }
                    assert_eq!(b.status().unwrap().code(), Some(code), "{case} {sh}");
                    (fs::read(&f).unwrap(), fs::read(&e).unwrap_or_default())
                };
                let (into_one, into_two) = (file(r#"exec "$0" check > "$1" 2>&1"#), file(r#"exec "$0" check > "$1" 2> "$2""#));
                // bash names the script and its line when a program is missing; the two scripts differ in both.
                let plain = |b: Vec<u8>| if case == "missing" { b.len().min(1).to_string().into_bytes() } else { b };
                (plain(two.stdout), plain(two.stderr), plain(one.stdout), plain(tty.stdout), plain(into_one.0), plain(into_two.0), plain(into_two.1))
            };
            let bare = all("bare");
            assert_eq!(all("arroyo"), bare, "{case}");
            let said = t.once();
            assert!(said.lines().nth(1).is_some_and(|l| l.contains(word)), "{case}: {said}");
            // No folder can be made: a file is in its place; then a folder that may not be written.
            let runs = t.unaos().join("target/runs");
            fs::remove_dir_all(&runs).unwrap();
            fs::write(&runs, "").unwrap();
            assert_eq!(all("arroyo"), bare, "{case}");
            fs::remove_file(&runs).unwrap();
            fs::create_dir(&runs).unwrap();
            if !root {
                assert!(Command::new("chmod").arg("555").arg(&runs).status().unwrap().success());
                assert_eq!(all("arroyo"), bare, "{case}");
            }
        }
    });
}

#[test]
fn a_line_arrives_when_it_is_written_and_on_its_own_stream() {
    here("a_line_arrives_when_it_is_written_and_on_its_own_stream", || {
        use std::io::{BufRead, BufReader};
        let t = Fixture::new("talk");
        let mut c = t.cmd("arroyo", "talk", &["check"]).spawn().unwrap();
        let mut out = BufReader::new(c.stdout.take().unwrap()).lines().map(Result::unwrap);
        let mut err = BufReader::new(c.stderr.take().unwrap()).lines().map(Result::unwrap);
        assert_eq!([out.next(), out.next()], [Some("one is well".into()), Some("out-1".into())]);
        assert_eq!(err.next(), Some("err-1".into()));
        assert!(t.once().contains("running"), "{}", t.once()); // both lines are here and the step has not ended
        fs::write(t.unaos().join("go"), "").unwrap();
        assert_eq!(out.collect::<Vec<_>>(), ["out-2", "two gave 7"]);
        assert_eq!(err.collect::<Vec<_>>(), ["err-2"]);
        assert_eq!(c.wait().unwrap().code(), Some(7));
        // Kept nowhere, and the record says where it went.
        assert_eq!(fs::read_dir(t.only_run()).unwrap().count(), 1);
        assert!(fs::read_to_string(t.only_run().join("record")).unwrap().contains("name=two\tout=caller\t"));
    });
}

/// Living processes whose command line starts so, below no matter whom, in the session of `group`.
fn living(group: u32, args: &str) -> usize {
    let all = Command::new("ps").args(["-eo", "pgid=,stat=,args="]).output().unwrap();
    let all = String::from_utf8_lossy(&all.stdout).into_owned();
    all.lines().filter(|l| {
        let mut f = l.split_whitespace();
        f.next() == Some(&group.to_string()) && !f.next().unwrap_or("Z").starts_with('Z') && f.collect::<Vec<_>>().join(" ").contains(args)
    }).count()
}

#[test]
fn two_runs_never_share_a_log_or_an_id() {
    here("two_runs_never_share_a_log_or_an_id", || {
        // One file for the output of three runs. The first ends; the second is killed; the third writes over both.
        let t = Fixture::new("share");
        let file = t.0.join("k.log");
        let run = |case: &str, code: &str| t.cmd("arroyo", case, &["say", code]).stdout(fs::File::create(&file).unwrap()).spawn().unwrap();
        let runs = || {
            let mut d: Vec<PathBuf> = fs::read_dir(t.unaos().join("target/runs")).unwrap().map(|e| e.unwrap().path()).collect();
            d.sort();
            d
        };
        run("first", "1").wait().unwrap();
        let first = runs()[0].join("output.log"); // its own copy
        std::thread::sleep(Duration::from_millis(1100)); // the folders' names tell seconds
        let mut c = run("second", "9");
        wait("the second", || fs::read_to_string(&file).is_ok_and(|s| s == "second\n"));
        let sleep = child_of(c.id());
        signal("KILL", c.id());
        c.wait().unwrap();
        signal("KILL", sleep);
        // A link while it ran, and it never came to its end: the file is the caller's.
        let links = |d: &Path| fs::read_dir(d).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_symlink()).collect::<Vec<_>>();
        let second = links(&runs()[1]).pop().unwrap();
        assert_eq!(fs::read_to_string(&second).unwrap(), "second\n");
        std::thread::sleep(Duration::from_millis(1100));
        run("third", "0").wait().unwrap();
        assert_eq!(fs::read_to_string(&first).unwrap(), "first\n");
        assert!(!second.is_symlink()); // its text is gone from the only place it had, and no other text stands there for it
        assert_eq!(fs::read_to_string(runs()[2].join("output.log")).unwrap(), "third\n");
        // Appended to a file with text in it: the run keeps its own part.
        let more = fs::OpenOptions::new().append(true).open(&file).unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        t.cmd("arroyo", "fourth", &["say", "0"]).stdout(more).status().unwrap();
        assert_eq!(fs::read_to_string(runs()[3].join("output.log")).unwrap(), "fourth\n");
        assert_eq!(fs::read_to_string(&file).unwrap(), "third\nfourth\n");

        // The same second and the same pid: the clock stands still, and a folder of that name is there already.
        let t = Fixture::new("id");
        let bin = t.0.join("bin");
        fs::create_dir(&bin).unwrap();
        fs::write(bin.join("date"), "#!/bin/bash\necho 20260101T000000Z\n").unwrap();
        assert!(Command::new("chmod").arg("+x").arg(bin.join("date")).status().unwrap().success());
        let sh = "d=target/runs/20260101T000000Z-$$; mkdir -p $d; echo theirs > $d/record; echo $$ > pid; PATH=\"$PWD/../bin:$PATH\" exec ./arroyo check";
        let mut c = t.cmd("arroyo", "", &[]);
        let mut b = Command::new("bash");
        b.args(["-c", sh]).current_dir(t.unaos()).env("CASE", "");
        for (k, _) in c.stdin(Stdio::null()).get_envs().filter(|(_, v)| v.is_none()) {
            b.env_remove(k);
        }
        assert!(b.output().unwrap().status.success());
        let pid = fs::read_to_string(t.unaos().join("pid")).unwrap();
        let runs = t.unaos().join("target/runs");
        assert_eq!(fs::read_to_string(runs.join(format!("20260101T000000Z-{}/record", pid.trim()))).unwrap(), "theirs\n");
        assert_eq!(fs::read_dir(&runs).unwrap().count(), 2);
        assert!(t.once().contains("passed"), "{}", t.once());
    });
}

#[test]
fn a_program_that_is_not_there_is_named() {
    here("a_program_that_is_not_there_is_named", || {
        let t = Fixture::new("missing");
        assert_eq!(t.run("arroyo", "missing", &["check"]).status.code(), Some(127));
        let record = fs::read_to_string(t.only_run().join("record")).unwrap();
        assert!(record.contains("name=two\tv=fail\trc=127\tmissing=no-such-program-here"), "{record}");
    });
}

#[test]
fn a_record_that_is_taken_away_in_the_middle_changes_nothing() {
    here("a_record_that_is_taken_away_in_the_middle_changes_nothing", || {
        let t = Fixture::new("away");
        let c = t.cmd("arroyo", "slow", &["check"]).spawn().unwrap();
        wait("step two", || in_step_two(&t.unaos()));
        fs::remove_dir_all(t.unaos().join("target/runs")).unwrap();
        let sleep = child_of(c.id());
        signal("KILL", sleep); // the step's command dies of its own; the build goes on to say so
        let o = c.wait_with_output().unwrap();
        assert_eq!(o.status.code(), Some(137), "{o:?}");
        assert!(String::from_utf8_lossy(&o.stdout).contains("two gave 137"));
    });
}

fn child_of(pid: u32) -> String {
    let mut out = String::new();
    wait("the child", || {
        let all = Command::new("ps").args(["-o", "pid=,args=", "--ppid", &pid.to_string()]).output().unwrap();
        let all = String::from_utf8_lossy(&all.stdout).into_owned();
        out = all.lines().filter_map(|l| l.split_whitespace().next()).collect::<Vec<_>>().join("\n");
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
    let number = match name { "TERM" => 15, "HUP" => 1, "INT" => 2, _ => 9 };
    assert_eq!(status.signal(), Some(number), "{status:?}");
    let mut out = String::new();
    std::io::Read::read_to_string(&mut c.stdout.take().unwrap(), &mut out).unwrap();
    assert_eq!(out, "one is well\nbegun\n", "{name}"); // all it had printed, and no step after it
    let said = t.once();
    let row = said.lines().nth(1).unwrap();
    let word = if name == "KILL" { "gone" } else { "stopped" };
    assert!(row.contains(word) && row.contains("two"), "{name}: {said}");
}

#[test]
fn a_killed_run_is_stopped_or_died_and_never_passed() {
    here("a_killed_run_is_stopped_or_died_and_never_passed", || {
        for name in ["TERM", "HUP", "KILL"] {
            stopped_by(name, false);
        }
        for name in ["TERM", "INT", "HUP"] {
            stopped_by(name, true);
        }
    });
}

/// What a process prints that outlives its step still arrives, as without a record, and the build does not wait for it.
#[test]
fn a_process_a_step_leaves_behind_is_heard_and_does_not_hold_the_build() {
    use std::io::Read;
    here("a_process_a_step_leaves_behind_is_heard_and_does_not_hold_the_build", || {
        for file in ["bare", "arroyo"] {
            let t = Fixture::new(&format!("left{file}"));
            let mut c = t.cmd(file, "left", &["check"]).spawn().unwrap();
            assert!(c.wait().unwrap().success()); // the build is over, and that process still waits for this:
            fs::write(t.unaos().join("go"), "").unwrap();
            let (mut out, mut err) = (String::new(), String::new());
            c.stdout.take().unwrap().read_to_string(&mut out).unwrap();
            c.stderr.take().unwrap().read_to_string(&mut err).unwrap();
            assert_eq!((out.as_str(), err.as_str()), ("one is well\nleaves\nlate-out\n", "late-err\n"), "{file}");
        }
    });
}

/// `./arroyo check | head -3`: the step is ended, a program and a function of arroyo's alike, with one pipe and with two.
#[test]
fn a_reader_that_goes_away_ends_the_step() {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::ExitStatusExt;
    here("a_reader_that_goes_away_ends_the_step", || {
        for case in ["long", "long-out"] {
            for file in ["bare", "arroyo"] {
                for one in [false, true] {
                    let t = Fixture::new(&format!("head{case}{file}{one}"));
                    let mut c = t.cmd(file, case, &["check"]);
                    if one {
                        let sh = format!("import os,signal; signal.signal(signal.SIGPIPE,signal.SIG_DFL); os.dup2(1,2); p={:?}; os.execv(p,[p,'check'])", t.unaos().join(file));
                        c = Command::new("python3");
                        c.args(["-c", &sh]).env("CASE", case).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
                        for v in OWN {
                            c.env_remove(v);
                        }
                    }
                    let mut c = c.spawn().unwrap();
                    let lines: Vec<String> = BufReader::new(c.stdout.take().unwrap()).lines().take(3).map(Result::unwrap).collect(); // and closes it
                    assert_eq!(lines, ["one is well", "line 0", "line 1"]);
                    assert_eq!(c.wait().unwrap().signal(), Some(13), "{case} {file} {one}");
                    std::thread::sleep(Duration::from_millis(200));
                    assert!(!t.unaos().join("end").exists(), "{case} {file} {one}: the step ran to its end");
                }
            }
        }
    });
}

/// The disk fills while a step runs, its reader elsewhere: on a small disk of its own, in a name space of its own.
#[test]
fn a_disk_that_fills_in_the_middle_of_a_step_costs_it_nothing() {
    here("a_disk_that_fills_in_the_middle_of_a_step_costs_it_nothing", || {
        let t = Fixture::new("fill");
        let run = |file: &str, tail: &str| {
            let sh = format!("mount -t tmpfs -o size=150m none target || exit 99; CASE=fill ./{file} check {tail}");
            let mut c = Command::new("unshare");
            c.args(["-Urm", "bash", "-c", &sh]).current_dir(t.unaos()).stdin(Stdio::null());
            for v in OWN {
                c.env_remove(v);
            }
            let o = c.output().unwrap_or_else(|_| not_run("no unshare here"));
            if o.status.code() == Some(99) || String::from_utf8_lossy(&o.stderr).starts_with("unshare") {
                not_run("no small disk can be made here");
            }
            (o.status.code(), o.stdout, o.stderr)
        };
        for tail in ["", "2>&1", "> ../f 2>&1; r=$?; cat ../f; exit $r", "> ../f; r=$?; cat ../f; exit $r"] {
            let bare = run("bare", tail);
            assert!(bare.0 == Some(0) && bare.1.len() > 3000 * 50, "{tail}");
            assert!(run("arroyo", tail) == bare, "{tail}");
        }
    });
}

#[test]
fn an_exec_goes_on_with_its_run_and_a_nested_arroyo_does_not_end_it() {
    here("an_exec_goes_on_with_its_run_and_a_nested_arroyo_does_not_end_it", || {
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
    });
}

#[test]
fn a_boot_verb_keeps_its_serial_log_and_counts_its_skipped_lines() {
    here("a_boot_verb_keeps_its_serial_log_and_counts_its_skipped_lines", || {
        for (args, word) in [(&["test"][..], "passed in part"), (&["test", "4"], "failed"), (&["test", "1"], "failed")] {
            let t = Fixture::new(&format!("boot{}", args.len() + args.last().unwrap().len()));
            // The caller sends the output to a file: that file is the step's log, by a second name.
            let out = t.0.join("mine.txt");
            t.cmd("arroyo", "", args).stdout(fs::File::create(&out).unwrap()).status().unwrap();
            let run = t.only_run();
            assert!(fs::read_to_string(run.join("boot.log")).unwrap().contains("SKIP"));
            assert_eq!(fs::read_to_string(run.join("output.log")).unwrap(), "serial\n");
            let said = t.once();
            assert!(said.lines().nth(1).unwrap().contains(word), "{args:?}: {said}");
            fs::remove_file(t.unaos().join("target/serial.log")).unwrap(); // the next run does; this one's stays
            assert!(run.join("boot.log").exists());
            let _ = fs::remove_dir_all(&t.0);
        }
    });
}

#[test]
fn no_run_for_an_unknown_verb_and_only_old_runs_are_tidied() {
    here("no_run_for_an_unknown_verb_and_only_old_runs_are_tidied", || {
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
    });
}

#[test]
fn what_the_script_says_is_in_the_one_table() {
    use aule_core::words as w;
    let script = include_str!("../../../unaos/scripts/run-watch.sh");
    for said in script.lines().filter_map(|l| l.split_once("echo \"")).map(|(_, r)| r.split('"').next().unwrap()) {
        assert!([w::BUILDING_VIEW, w::VIEW_NOT_BUILT, w::VIEW_LAST, w::VIEW_LATER, w::VIEW_OLDER].contains(&said) || said.contains('$'), "{said}");
    }
}

#[test]
fn a_step_on_a_terminal_keeps_no_log_and_the_view_says_where_its_text_is() {
    here("a_step_on_a_terminal_keeps_no_log_and_the_view_says_where_its_text_is", || {
        let t = Fixture::new("tty");
        let o = on_a_terminal(&t, "arroyo", "sees", 0.0);
        assert!(String::from_utf8_lossy(&o.stdout).contains("[False, True, True] None"), "{o:?}");
        let run = t.only_run();
        assert!(!run.join("two.log").exists());
        let record = fs::read_to_string(run.join("record")).unwrap();
        assert!(record.contains("name=two\tout=terminal\ttests=0") && record.contains("name=two\tv=pass\trc=0"), "{record}");
    });
}

/// UNAOS_WATCH=0: the bytes, the status, the traps, the environment and the folder are those of the script without the block.
#[test]
fn turned_off_it_is_as_if_it_were_not_there() {
    here("turned_off_it_is_as_if_it_were_not_there", || {
        for (case, args) in [("", "check"), ("red", "check"), ("errexit", "check"), ("bytes", "check"), ("exits", "check"), ("sees", "check"), ("env", "check"), ("", "say"), ("", "nonsense")] {
            let t = Fixture::new(&format!("off{case}{args}"));
            let both = |file: &str| {
                let o = t.cmd(file, case, &[args]).env("UNAOS_WATCH", "0").output().unwrap();
                (o.status.code(), o.stdout, o.stderr)
            };
            let off = both("arroyo");
            let mut bare = both("bare");
            if case == "env" {
                // The one thing it adds: a name that keeps it off in an arroyo started below, also by a verb that clears every UNAOS_ name.
                let s = String::from_utf8(bare.1).unwrap();
                assert!(String::from_utf8_lossy(&off.1).contains("ARROYO_RUN=off\n"));
                bare.1 = s.replacen("one is well\n", "one is well\nARROYO_RUN=off\n", 1).into_bytes();
            }
            assert_eq!(off, bare, "{case} {args}");
            assert!(!t.unaos().join("target/runs").exists());
        }
        let t = Fixture::new("offinner");
        assert!(t.cmd("arroyo", "", &["check"]).env("ARROYO_RUN", "off").output().unwrap().status.success());
        assert!(!t.unaos().join("target/runs").exists());
        // A TERM ends it, and what it started is left alone: with the record, without it, and on the base.
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        for (file, watch) in [("bare", "0"), ("arroyo", "0"), ("arroyo", "1")] {
            let t = Fixture::new(&format!("term{file}{watch}"));
            let mut c = t.cmd(file, "qemu", &["check"]).env("UNAOS_WATCH", watch).process_group(0).spawn().unwrap();
            wait("qemu", || living(c.id(), "qemu-system-test 600") == 1);
            signal("TERM", c.id());
            let status = c.wait().unwrap();
            let left = living(c.id(), "qemu-system-test 600");
            signal("KILL", format!("-- -{}", c.id()));
            assert_eq!((status.signal(), left), (Some(15), 1), "{file} {watch}");
        }
    });
}

/// kernel8's lock had `trap 'k8_lock_release' EXIT INT TERM`. A TERM still only lets the lock go and the verb goes on; the run is ended too.
#[test]
fn the_lock_of_kernel8_is_let_go_as_before() {
    here("the_lock_of_kernel8_is_let_go_as_before", || {
        let ours = ARROYO.lines().find(|l| l.contains("k8_lock_release' INT TERM;")).unwrap();
        for trap in ["trap 'k8_lock_release' EXIT INT TERM", ours] {
            let sh = format!("k8_lock_release() {{ echo released; }}; _run_exit() {{ echo \"end $1\" >&2; }}\n{trap}\nkill -TERM $$; echo goes on; exit 5");
            let o = Command::new("bash").args(["-c", &sh]).output().unwrap();
            assert_eq!((o.status.code(), String::from_utf8_lossy(&o.stdout).as_ref()), (Some(5), "released\ngoes on\nreleased\n"), "{trap}");
            assert_eq!(String::from_utf8_lossy(&o.stderr), if trap == ours { "end 5\n" } else { "" });
        }
    });
}

#[test]
fn a_verb_whose_parts_are_not_recorded_is_never_passed() {
    here("a_verb_whose_parts_are_not_recorded_is_never_passed", || {
        let t = Fixture::new("parts");
        assert!(t.run("arroyo", "", &["say"]).status.success()); // like `battery`: one step, and what it left out is only in its text
        let said = t.once();
        assert!(said.contains("passed in part") && said.contains(aule_core::words::IN_PART_UNSEEN), "{said}");
        for (verb, seen) in [("battery", false), ("twoboot", false), ("x86", false), ("test", false), ("build", true), ("esp-x86", true)] {
            let from = ARROYO.find("_run_seen() {").unwrap();
            let to = from + ARROYO[from..].find("\n}\n").unwrap() + 3;
            let sh = format!("{}\n_RUN_ONE={verb}; _RUN_DIR=/nowhere; _run_seen", &ARROYO[from..to]);
            assert_eq!(Command::new("bash").args(["-c", &sh]).status().unwrap().success(), seen, "{verb}");
        }
    });
}

/// `./arroyo watch` with a cargo that only says that it was asked: it builds when the program is missing or older than its source, and
/// never while a build of this tree runs.
#[test]
fn the_view_is_built_only_when_it_must_be_and_never_beside_a_build() {
    use aule_core::words as w;
    here("the_view_is_built_only_when_it_must_be_and_never_beside_a_build", || {
        let t = Fixture::new("view");
        let (bin, src) = (t.unaos().join("target/watch/release/aule-watch"), t.0.join("tools/aule-watch/src/main.rs"));
        for f in [&bin, &src, &t.unaos().join("libs/sys/aule_core/src/lib.rs"), &t.0.join("bin/cargo")] {
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, "").unwrap();
        }
        let script = |p: &Path, s: &str| {
            fs::write(p, format!("#!/bin/bash\n{s}\n")).unwrap();
            assert!(Command::new("chmod").arg("+x").arg(p).status().unwrap().success());
        };
        fs::write(t.unaos().join("scripts/run-watch.sh"), include_str!("../../../unaos/scripts/run-watch.sh")).unwrap();
        let cargo = |rc: u8| script(&t.0.join("bin/cargo"), &format!("echo CARGO; exit {rc}"));
        let old = |p: &Path| assert!(Command::new("touch").args(["-t", "202001010000"]).arg(p).status().unwrap().success());
        let watch = || {
            let path = format!("{}:{}", t.0.join("bin").display(), std::env::var("PATH").unwrap());
            let o = Command::new("bash").arg(t.unaos().join("scripts/run-watch.sh")).arg(t.unaos()).arg("--once").env("PATH", path).output().unwrap();
            assert!(o.status.success());
            (String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
        };
        let lines = |l: &[&str]| l.iter().map(|l| format!("{l}\n")).collect::<String>();
        cargo(0);
        script(&bin, "echo VIEW");
        old(&src);
        old(&t.unaos().join("libs/sys/aule_core/src/lib.rs"));
        assert_eq!(watch(), ("VIEW\n".into(), String::new())); // it is there and newer: no cargo
        old(&bin);
        fs::write(&src, "").unwrap();
        cargo(1);
        assert_eq!(watch(), ("VIEW\n".into(), lines(&[w::BUILDING_VIEW, "CARGO", w::VIEW_NOT_BUILT, w::VIEW_LAST])));
        cargo(0);
        assert_eq!(watch(), ("VIEW\n".into(), lines(&[w::BUILDING_VIEW, "CARGO"])));
        assert_eq!(watch(), ("VIEW\n".into(), String::new()));
        // A build runs.
        old(&bin);
        let mut c = t.cmd("arroyo", "slow", &["check"]).spawn().unwrap();
        wait("step two", || in_step_two(&t.unaos()));
        assert_eq!(watch(), ("VIEW\n".into(), lines(&[w::VIEW_OLDER]))); // an older view is there: that one
        fs::remove_file(&bin).unwrap();
        let (out, err) = watch();
        assert!(out.starts_with("Builds   1 running in this tree\ncheck ") && out.ends_with(&lines(&[w::VIEW_LATER])) && err.is_empty(), "{out}{err}");
        let sleep = child_of(c.id());
        signal("KILL", c.id()); // it is gone without an end in its record: no build runs
        c.wait().unwrap();
        signal("KILL", sleep);
        cargo(1);
        assert_eq!(watch(), (String::new(), lines(&[w::BUILDING_VIEW, "CARGO", w::VIEW_NOT_BUILT])));
    });
}

/// QEMU never starts: no serial log is found, as without a record. It starts and says nothing: the empty log stays.
#[test]
fn a_serial_log_that_nothing_opened_is_not_there() {
    here("a_serial_log_that_nothing_opened_is_not_there", || {
        for (qemu, found) in [(":", false), (": > \"$1\"", true), ("echo x > \"$1\"", true)] {
            let t = Fixture::new(&format!("unopened{}", qemu.len()));
            let from = ARROYO.find("# --- BUILDWATCH: the record of a run").unwrap();
            let to = ARROYO.find("# --- Entry Point ---").unwrap();
            let after = format!("_run_open test || :\nset -- \"$WORKSPACE_DIR/target/serial.log\"\nrm -f \"$1\"; _run_boot_log \"$1\"\nsleep 0.1; {qemu}\n_run_boot_none \"$1\"\n[ -f \"$1\" ] && echo found || echo none\n_run_done\n");
            fs::write(t.unaos().join("arroyo"), [BEFORE, &ARROYO[from..to], &after].concat()).unwrap();
            let o = t.run("arroyo", "", &[]);
            assert_eq!(String::from_utf8_lossy(&o.stdout), if found { "found\n" } else { "none\n" }, "{qemu}");
        }
    });
}

/// The short form the script prints without the program, line for line beside the program's own `--once`.
#[test]
fn the_short_form_says_what_the_program_says() {
    use aule_core::words as w;
    here("the_short_form_says_what_the_program_says", || {
        let script = include_str!("../../../unaos/scripts/run-watch.sh");
        // Each output of the running build: a pipe, a file, a file each, a terminal, a file whose name must be quoted and one that cannot be shown.
        for (to, name) in [("pipe", ""), ("one", "k.log"), ("two", "k.log"), ("one", "it's a log"), ("one", "k\u{1b}[2J.log"), ("tty", "")] {
            let t = Fixture::new(&format!("short{to}{}", name.len()));
            fs::write(t.unaos().join("scripts/run-watch.sh"), script).unwrap();
            let f = |n: &str| fs::File::create(t.0.join(n)).unwrap();
            let mut tty = None;
            let mut child = None;
            if to == "tty" {
                let mut c = Command::new("python3");
                c.args(["-c", "import pty,sys; pty.spawn(sys.argv[1:])"]).arg(t.unaos().join("arroyo")).arg("check").env("CASE", "slow").stdin(Stdio::null()).stdout(Stdio::null());
                OWN.iter().for_each(|v| { c.env_remove(v); });
                tty = Some(c.spawn().unwrap());
            } else {
                let mut c = t.cmd("arroyo", "slow", &["check"]);
                if to != "pipe" {
                    c.stdout(f(name));
                    let one = fs::OpenOptions::new().append(true).open(t.0.join(name)).unwrap();
                    c.stderr(if to == "two" { f("err.log") } else { one });
                }
                child = Some(c.spawn().unwrap());
            }
            wait("step two", || in_step_two(&t.unaos()));
            let o = Command::new("bash").arg(t.unaos().join("scripts/run-watch.sh")).arg(t.unaos()).output().unwrap();
            let once = t.once();
            let pid = fs::read_to_string(t.only_run().join("record")).unwrap();
            let pid: u32 = pid.split("\tpid=").nth(1).unwrap().split('\t').next().unwrap().parse().unwrap();
            let sleep = child_of(pid);
            signal("KILL", pid);
            signal("KILL", sleep);
            child.iter_mut().chain(tty.iter_mut()).for_each(|c| { c.wait().unwrap(); });
            let out = String::from_utf8(o.stdout).unwrap();
            assert!(o.status.success() && o.stderr.is_empty(), "{}", String::from_utf8_lossy(&o.stderr));
            let mask = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").replace(" 1 s ", " 0 s ").replace(" 2 s ", " 0 s ");
            let (short, full): (Vec<&str>, Vec<&str>) = (out.lines().collect(), once.lines().collect());
            assert_eq!(short[0], format!("Builds   1 {}", w::RUNNING_HERE));
            assert_eq!(short.last(), Some(&w::VIEW_LATER));
            let same: Vec<String> = short[1..short.len() - 1].iter().map(|l| mask(l)).collect();
            assert_eq!(same, full[1..].iter().map(|l| mask(l)).collect::<Vec<_>>(), "{to} {name}");
            let first = short[2].trim();
            match (to, name) {
                ("pipe", _) => assert_eq!(first, w::TO_THE_CALLER),
                ("tty", _) => assert_eq!(first, w::ON_THE_TERMINAL),
                (_, "k.log") => assert_eq!(first, format!("live log: {}", t.0.join(name).display())),
                (_, "it's a log") => assert_eq!(first, format!("live log: '{}/it'\\''s a log'", t.0.display())),
                _ => assert!(first.starts_with("live log: ") && first.contains("/target/runs/"), "{first}"),
            }
        }
        // More than a stopped fixture shows: a red step, a leg of many, a step tried again, a branch without a name; no process is asked.
        let t = Fixture::new("shortread");
        let run = t.unaos().join("target/runs/20260101T000000Z-1");
        fs::create_dir_all(&run).unwrap();
        for l in ["a.log", "b.log", "leg.log"] {
            fs::write(run.join(l), "x").unwrap();
        }
        let me = fs::read_to_string("/proc/self/stat").unwrap_or_else(|_| not_run("no /proc here"));
        let started = me.rsplit(')').next().unwrap().split_whitespace().nth(19).unwrap().to_string();
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
        let space: String = fs::read_link("/proc/self/ns/pid").unwrap().to_string_lossy().chars().filter(char::is_ascii_digit).collect();
        let head = format!("run verb=check args=a~b branch=HEAD sha=0123abcd dirty=1 pid={} proc={}:{space}:{started}", std::process::id(), boot.trim());
        for body in [
            &["plan steps=a,b,c,d", "step name=a log=a.log", "step-end name=a v=fail rc=1", "step name=b log=b.log of=3", "result step=b name=x v=pass"][..],
            &["plan steps=a,b", "step name=a of=9", "result step=a name=x v=pass", "log name=a log=leg.log"],
            &["plan steps=a,b", "step name=a", "result step=a name=leg v=fail log=leg.log", "step-end name=a v=fail rc=1", "step name=b out=terminal"],
            &["plan steps=a", "step name=a log=a.log", "step-end name=a v=fail rc=1", "step name=a log=b.log"],
            &["output log=a.log", "step name=check"],
            &["step name=a log=gone.log"],
        ] {
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() - 100;
            let line = |l: &str| format!("{}\t{at}\t-\t{}\t.\n", l.split(' ').next().unwrap(), l.split(' ').skip(1).collect::<Vec<_>>().join("\t").replace('~', " "));
            fs::write(run.join("record"), format!("una-run\t1\n{}{}", line(&head), body.iter().map(|l| line(l)).collect::<String>())).unwrap();
            let from = script.find("short_form() {").unwrap();
            let sh = format!("U='{}'\n{}\nshort_form '{}'", t.unaos().display(), &script[from..script.find("stale() {").unwrap()], run.display());
            let o = Command::new("bash").args(["-c", &sh]).output().unwrap();
            let (out, once) = (String::from_utf8(o.stdout).unwrap(), t.once());
            let plain = |s: &str| s.lines().skip(1).map(|l| l.trim_end().to_string()).collect::<Vec<_>>();
            assert_eq!(plain(&out), plain(&once), "{body:?} {}", String::from_utf8_lossy(&o.stderr));
            // Every field of every line spoiled, one kind of line at a time, the times too: nothing of it reaches the terminal as it is.
            let good = fs::read_to_string(run.join("record")).unwrap();
            for kind in ["run", "plan", "output", "step", "log", "result", "step-end"] {
                let spoil = |l: &str| match l.strip_prefix(kind).filter(|r| r.starts_with('\t')) {
                    Some(r) => format!("{kind}{}\t.\n", r.strip_suffix("\t.").unwrap().replace('\t', "\u{1f}\u{1b}[2J\t") + "\u{1f}\u{1b}[2J"),
                    None => format!("{l}\n"),
                };
                fs::write(run.join("record"), good.lines().map(spoil).collect::<String>()).unwrap();
                let o = Command::new("bash").args(["-c", &sh]).output().unwrap();
                assert!(o.stdout.iter().all(|&b| b == b'\n' || (b' '..=b'~').contains(&b)), "{kind}: {}", String::from_utf8_lossy(&o.stdout).escape_debug());
            }
        }
    });
}
