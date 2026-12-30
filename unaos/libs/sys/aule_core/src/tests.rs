// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

use crate::board::{RUNS, run_name_ok};
use crate::clean::{clean, counted, field};
use crate::host::*;
use crate::keys::{Act, KEYS, Key, act};
use crate::log::{LINE, LOOKS_RED, Log, MARKS, STEP, Source, looks_red};
use crate::model::{Run, State, last_time, state};
use crate::record::{HEAD, log_name_ok, parse};
use crate::view::{Tone, View};
use crate::words;
use std::collections::BTreeMap;

// ---- a record, written as arroyo writes it ----

struct Rec(String, u64);
impl Rec {
    fn new(verb: &str) -> Rec {
        Rec("una-run\t1\n".into(), 1000).add(&format!("run verb={verb} args= branch=main sha=3f9a1c2e dirty=0 feats=wc pid=7 proc=boot:1:99"))
    }
    fn at(mut self, t: u64) -> Rec {
        self.1 = t;
        self
    }
    /// `kind key=value…`, a space between them, `~` for a space in a value. A second passes with each.
    fn add(mut self, l: &str) -> Rec {
        let mut f = l.split(' ');
        let t = self.1;
        self.0 += &format!("{}\t{}\t{}.50", f.next().unwrap(), 1_798_570_000 + t, t);
        f.for_each(|kv| self.0 += &format!("\t{}", kv.replace('~', " ")));
        self.0 += "\t.\n";
        self.1 += 1;
        self
    }
    fn all(self, lines: &[&str]) -> Rec {
        lines.iter().fold(self, |r, l| r.add(l))
    }
    fn run(&self) -> Run {
        parse(self.0.as_bytes(), None)
    }
}

fn of(lines: &[&str]) -> Run {
    Rec::new("check").all(lines).run()
}
fn end(lines: &[&str]) -> State {
    state(&of(lines), Alive::No)
}

const A: [&str; 3] = ["plan steps=a", "step name=a log=a.log", "step-end name=a v=pass rc=0"];
fn green() -> Vec<&'static str> {
    [&A[..], &["end rc=0 done=1"]].concat()
}

// ---- the table of states ----

#[test]
fn passed_is_every_planned_step_passed_and_said_so() {
    assert_eq!(end(&green()), State::Passed);
}

#[test]
fn each_state_has_its_row() {
    let b = "plan steps=a,b";
    let pass = "step-end name=a v=pass rc=0";
    let cases: &[(State, &[&str])] = &[
        // passed in part
        (State::InPart, &[A[0], A[1], "step-end name=a v=pass rc=0 notrun=2 pass=5", "end rc=0 done=1"]),
        (State::InPart, &[A[0], A[1], "step-end name=a v=notrun rc=0", "end rc=0 done=1"]),
        (State::InPart, &[A[0], A[1], "step-end name=a v=pass rc=0 skips=1", "end rc=0 done=1"]),
        (State::InPart, &[A[1], pass, "end rc=0 done=1"]), // the plan was lost
        (State::InPart, &["plan steps=", A[1], pass, "end rc=0 done=1"]),
        (State::InPart, &[A[0], "step name=a tests=1", pass, "end rc=0 done=1"]),
        (State::InPart, &[A[0], "step name=a of=2", "result step=a name=x v=pass", pass, "end rc=0 done=1"]),
        (State::InPart, &[A[0], "step name=a", "result step=a name=x v=notrun", pass, "end rc=0 done=1"]),
        (State::InPart, &[A[0], A[1], "step-end name=a v=pass rc=0 skips=0 parts=unseen", "end rc=0 done=1"]),
        // incomplete
        (State::Incomplete, &[b, A[1], pass, "end rc=0 done=1"]),
        (State::Incomplete, &[b, A[1], pass, "step name=b", "end rc=0 done=1"]),
        (State::Incomplete, &["end rc=0 done=1"]),
        (State::Incomplete, &[A[0], A[1], pass, "end rc=0 done=1", "end rc=0 done=1"]),
        // stopped: the three signals, and a bash that a TERM ended with status 0
        (State::Stopped, &[b, A[1], "end rc=0 done=0"]),
        (State::Stopped, &[b, A[1], "end rc=129 done=0"]),
        (State::Stopped, &[b, A[1], "end rc=130 done=0"]),
        (State::Stopped, &[b, A[1], "end rc=143 done=0"]),
        (State::Stopped, &[b, A[1], pass, "end rc=0 done=0"]),
        // failed; before "stopped", and whatever rc says
        (State::Failed, &[A[0], A[1], "step-end name=a v=fail rc=1", "end rc=1 done=0"]),
        (State::Failed, &[A[0], A[1], "step-end name=a v=fail rc=1", "end rc=143 done=0"]),
        (State::Failed, &[A[0], A[1], "step-end name=a v=fail rc=1", "end rc=0 done=1"]),
        (State::Failed, &[A[0], A[1], "result step=a name=x v=fail", "step-end name=a v=pass rc=0", "end rc=0 done=1"]),
        (State::Failed, &[A[0], A[1], "step-end name=a v=pass rc=0 pass=3 fail=1", "end rc=0 done=1"]),
        (State::Failed, &[A[0], A[1], "end rc=1 done=0"]),
        (State::Failed, &["end rc=1 done=0"]),
        (State::Failed, &["end rc=x done=1"]),
        // the build says that it did not go well, and no step is red
        (State::Failed, &[A[0], A[1], "step-end name=a v=truncated rc=1", "end rc=1 done=0"]),
        (State::Failed, &[A[0], A[1], "step-end name=a v=noverdict rc=2", "end rc=2 done=0"]),
        // no result
        (State::NoResult, &[A[0], A[1], "step-end name=a v=noverdict rc=0", "end rc=0 done=1"]),
        (State::NoResult, &[A[0], A[1], "step-end name=a v=truncated rc=137", "end rc=0 done=1"]),
        (State::NoResult, &[A[0], A[1], "step-end name=a v=a-new-word rc=0", "end rc=0 done=1"]),
    ];
    for (want, lines) in cases {
        assert_eq!(end(lines), *want, "{lines:?}");
    }
}

#[test]
fn without_an_end_the_process_decides() {
    let r = of(&A);
    assert_eq!(state(&r, Alive::Yes), State::Running);
    assert_eq!(state(&r, Alive::No), State::Died);
    assert_eq!(state(&r, Alive::Unknown), State::NotKnown);
}

#[test]
fn another_form_is_not_read() {
    for first in ["una-run\t2\n", "", "una-run", "una-run\t1", "\n", "hello\n", "una-run\t1 \n"] {
        let text = first.to_string() + "end\t1\t1.0\trc=0\tdone=1\t.\n";
        let run = parse(if first.ends_with('\n') { text.as_bytes() } else { first.as_bytes() }, None);
        assert_eq!(state(&run, Alive::Yes), State::Unreadable, "{first:?}");
    }
}

#[test]
fn a_second_try_counts_and_the_first_is_kept() {
    let r = of(&["plan steps=a", "step name=a", "step-end name=a v=fail rc=1", "step name=a", "step-end name=a v=pass rc=0", "end rc=0 done=1"]);
    assert_eq!((state(&r, Alive::No), r.steps.len(), r.tally().passed), (State::Passed, 2, 1));
}

#[test]
fn a_record_cut_at_any_byte_is_not_passed() {
    let r = Rec::new("check").all(&green()).0;
    for n in 0..r.len() {
        for alive in [Alive::Yes, Alive::No, Alive::Unknown] {
            assert_ne!(state(&parse(&r.as_bytes()[..n], None), alive), State::Passed, "cut at {n}");
        }
    }
    assert_eq!(state(&parse(r.as_bytes(), None), Alive::No), State::Passed);
}

#[test]
fn any_line_lost_or_spoiled_is_not_passed() {
    let r = Rec::new("check").all(&green()).0;
    let lines: Vec<&str> = r.lines().collect();
    for i in 0..lines.len() {
        let name = lines[i].split('\t').next().unwrap();
        let mut l = lines.clone();
        l.remove(i);
        assert_ne!(state(&parse((l.join("\n") + "\n").as_bytes(), None), Alive::No), State::Passed, "without {name}");
        let half = &lines[i][..lines[i].len() / 2];
        l.insert(i, half);
        assert_ne!(state(&parse((l.join("\n") + "\n").as_bytes(), None), Alive::No), State::Passed, "half of {name}");
    }
}

#[test]
fn a_line_still_being_written_is_no_damage_until_the_run_is_over() {
    let r = Rec::new("check").all(&A).0;
    let run = parse((r.clone() + "end\t17985").as_bytes(), None);
    assert!(run.partial && run.damaged == 0 && state(&run, Alive::Yes) == State::Running);
    let done = Rec::new("check").all(&green()).0 + "x";
    assert_eq!(state(&parse(done.as_bytes(), None), Alive::No), State::Incomplete);
}

#[test]
fn unknown_kinds_and_keys_are_passed_over_and_damaged_lines_counted() {
    let good = Rec::new("check").all(&["news x=1", "plan steps=a", "step name=a colour=red", A[2], "end rc=0 done=1"]);
    assert_eq!(state(&good.run(), Alive::No), State::Passed);
    for bad in ["step\t1\t1.0\tname\t.", "step\tx\t1.0\tname=a\t.", "step\t1\tx\tname=a\t.", "step\t1\t1.0\tname=a", "", "\t\t\t.", &"y".repeat(9000)] {
        let text = Rec::new("check").all(&green()).0 + bad + "\n";
        let run = parse(text.as_bytes(), None);
        assert_eq!((run.damaged, state(&run, Alive::No)), (1, State::Incomplete), "{bad:.40}");
    }
}

#[test]
fn a_long_record_is_read_at_both_ends_and_never_passed() {
    let mut r = Rec::new("check").add(A[0]).add(A[1]);
    while r.0.len() < HEAD + 50_000 {
        r = r.add("news x=1");
    }
    let r = r.add(A[2]).add("end rc=0 done=1").0;
    let run = parse(&r.as_bytes()[..HEAD], Some(&r.as_bytes()[r.len() - 8192..]));
    assert!(run.too_long && run.end.is_some());
    assert_eq!(state(&run, Alive::No), State::Incomplete);
    assert_eq!(state(&parse(&r.as_bytes()[..HEAD], Some(b"")), Alive::No), State::Died);
}

// ---- clocks, order, last time ----

#[test]
fn a_clock_that_was_set_back_hurts_nothing() {
    let head = "una-run\t1\nrun\t5000\t";
    let t = |a: &str, b: &str| parse(format!("{head}{a}\tverb=x\t.\nend\t{b}\trc=0\tdone=1\t.\n").as_bytes(), None).elapsed(&Now::default());
    assert_eq!(t("10.00", "1\t70.25"), Some(60)); // the wall clock went back; the machine's did not
    assert_eq!(t("-", "5009\t-"), Some(9));
    assert_eq!(t("-", "1\t-"), None);
    assert_eq!(t("90.00", "5007\t1.00"), Some(7)); // the machine was started again
    assert_eq!(words::time_or(None), "time not known");
}

#[test]
fn times_and_days_read_well() {
    assert_eq!([0, 40, 60, 3599, 3600, 11_100, 7259].map(words::time), ["0 s", "40 s", "1 min", "59 min", "1 h", "3 h 5 min", "2 h"]);
    let t = 1_798_570_931; // 2026-12-29 19:02:11 UTC
    assert_eq!(words::when(t, Some(t + 60), 0), "19:02");
    assert_eq!(words::when(t, Some(t + 86_400), 0), "12-29 19:02");
    assert_eq!(words::when(t, Some(t), 6 * 3600), "01:02");
    assert_eq!(words::when(951_782_400, None, 0), "02-29 00:00");
    assert_eq!(words::when(u64::MAX, Some(1), i32::MIN), "time not known");
}

#[test]
fn last_time_is_of_a_run_like_this_one() {
    let run = |verb: &str, at: u64, took: u64, v: &str| {
        Rec::new(verb).at(at).add(&format!("run verb={verb} args= feats=wc")).add("step name=a").at(at + 1 + took).add(&format!("step-end name=a v={v} rc=0")).run()
    };
    let all = [run("check", 100, 9, "pass"), run("check", 200, 50, "pass"), run("check", 300, 1, "fail"), run("gates", 400, 2, "pass"), run("check", 900, 7, "pass")];
    assert_eq!(last_time(&run("check", 500, 1, "pass"), "a", all.iter()), Some(50));
    assert_eq!(last_time(&run("check", 500, 1, "pass"), "b", all.iter()), None);
    assert_eq!(last_time(&run("test", 500, 1, "pass"), "a", all.iter()), None);
}

// ---- text and names from a stranger ----

#[test]
fn nothing_harmful_is_left_in_a_text() {
    let nasty: &[(&[u8], &str)] = &[
        (b"\x1b[1;31merror\x1b[0m: x\r\n", "error: x"),
        (b"\x1b]0;title\x07a\x1b]52;c;cGF5\x1b\\b", "ab"),
        (b"a\x1b]0;never ended", "a?]0;never ended"),
        (b"a\x1b[31", "a?[31"),
        (b"\x1b", "?"),
        (b"\x9b31mraw", "?31mraw"),
        ("\u{9b}31m\u{9d}0;t\u{85}".as_bytes(), "?31m?0;t?"),
        ("a\u{202e}b\u{2066}c\u{200f}\u{61c}\u{2028}\u{feff}".as_bytes(), "a?b?c????"),
        (b"a\0b\x08c\x7f\rd", "a?b?c??d"),
        (b"\tab\tc", "    ab  c"),
        (b"\xff\xc3", "??"),
        ("ma\u{200b}in\u{200d}\u{2060}\u{ad}\u{fffa}\u{e0041}".as_bytes(), "ma?in?????"),
        ("a\u{34f}b\u{115f}\u{1160}\u{180b}\u{180e}\u{3164}\u{fe00}\u{fe0f}\u{ffa0}\u{e0100}\u{e01ef}".as_bytes(), "a?b??????????"),
        ("é…❌".as_bytes(), "é…❌"),
        ("⚠\u{fe0f} x".as_bytes(), "⚠ x"),
        (b"\x1bPq\x1b\\\x1b(Bz", "z"),
    ];
    for (from, to) in nasty {
        assert_eq!(clean(from, 100).0, *to, "{from:?}");
    }
    assert_eq!(clean(&[b'x'; 50], 8), ("x".repeat(8), 42));
    assert_eq!(field(b"abcdef", 4), "abc…");
    assert_eq!(field("⚠\u{fe0f}".as_bytes(), 9), "⚠?"); // in a name nothing goes unseen
}

/// By the bytes looked at, not by a clock: a busy machine changes nothing here.
#[test]
fn no_line_is_read_more_than_a_few_times() {
    for piece in [&b"\x1b]"[..], b"\x1b]\x07", b"\x1b]\x1b\\", b"\x1bP;", b"\x1b[", b"\x1b[1;", b"\x1b[1m", b"\x1b", b"\x1b]\x07\x1bP"] {
        for tail in [&b""[..], b"\x07", b"\x1b\\"] {
            let line = [&piece.repeat(20_000), tail].concat();
            let work = counted(&line, 4, false).2;
            assert!(work <= 4 * line.len(), "{piece:?} {tail:?}: {work} bytes looked at for {}", line.len());
        }
    }
}

#[test]
fn a_log_is_a_plain_name() {
    for ok in ["a.log", "gate-charter.log", "leg-arm_wc.log", "output.log"] {
        assert!(log_name_ok(ok), "{ok}");
    }
    let long = "a".repeat(256);
    for bad in ["", ".", "..", "../x", "/etc/passwd", "a/b", "a\\b", ".hidden", "record", "a b", "a\u{202e}b", "é", &long] {
        assert!(!log_name_ok(bad), "{bad}");
    }
    assert!(run_name_ok("20261229T140211Z-48213"));
    for bad in ["", "20261229T140211Z-", "20261229T140211Z-4/..", "20261229T140211Z-4x", "2026122xT140211Z-4", "..", "20261229T140211Z-99999999999999999", "日本語日本語日本語"] {
        assert!(!run_name_ok(bad), "{bad}");
    }
}

/// Cheap numbers that are the same each time.
struct Dice(u64);
impl Dice {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn no_record_can_panic_or_reach_the_screen_unclean() {
    let seed = Rec::new("check").all(&["plan steps=a,b", A[1], "result step=a name=x v=fail why=w log=x.log", "log name=a log=b.log", "step-end name=a v=fail rc=1 notrun=3 pass=9 fail=2 skips=4", "end rc=1 done=0"]).0;
    let bits: &[&[u8]] = &[
        b"\t", b"\n", b"=", b"\\", b".", b"\x1b[2J", b"\x1b]52;c;", b"\x9b", "\u{202e}".as_bytes(), b"\0", b"-", b"18446744073709551615", b"99999999999999999999999",
        b"end\t1\t1\trc=0\tdone=1\t.\n", b"step\t0\t-\tname=\t.\n", b"step-end\t0\t0.\tname=\t.\n", b"step\t1\t.5\tof=18446744073709551615\tname=a\t.\n", b"log=../../etc/passwd",
        b"notrun=18446744073709551615", b"pass=18446744073709551615\tfail=18446744073709551615\tskips=18446744073709551615", b"missing=x", b"\xff\xfe", b"\t.\n",
    ];
    let mut d = Dice(0x9e37_79b9_7f4a_7c15);
    for _ in 0..1500 {
        let mut b = seed.clone().into_bytes();
        for _ in 0..=d.next(6) {
            let at = d.next(b.len());
            match d.next(4) {
                0 => b[at] = d.next(256) as u8,
                1 => b.truncate(at.max(1)),
                2 => drop(b.splice(at..at, bits[d.next(bits.len())].iter().copied())),
                _ => {
                    let to = (at + d.next(40)).min(b.len());
                    b.drain(at..to);
                    b.push(b'\n');
                }
            }
        }
        let mut h = Fake::default();
        h.put(1, ID, "record", &b);
        h.put(1, ID, "a.log", &b);
        h.alive = [Alive::Yes, Alive::No, Alive::Unknown][d.next(3)];
        let mut v = View::new();
        v.scan(&mut h);
        for k in [Key::Enter, Key::Down, Key::Char('l'), Key::Char('f'), Key::Char('n'), Key::PageUp, Key::Back, Key::End, Key::Char('l')] {
            v.press(&mut h, k);
            for row in v.paint() {
                let t = row.text();
                assert!(!t.chars().any(char::is_control) && !t.contains('\u{202e}'), "{t:?}");
            }
        }
        v.plain(&mut h);
        assert!(h.asked.iter().all(|f| f == "record" || log_name_ok(f)), "{:?}", h.asked);
    }
}

#[test]
fn a_huge_number_of_steps_is_bounded() {
    let mut r = Rec::new("check");
    for i in 0..9000 {
        r = r.add(&format!("step name=s{i}")).add(&format!("result step=s{i} name=r v=pass"));
    }
    let run = parse(r.0.as_bytes(), None);
    assert!(run.steps.len() <= 2000 && run.too_long);
}

// ---- a platform of nothing but memory ----

const ID: &str = "20261229T140211Z-7";

struct Fake {
    files: BTreeMap<(u32, String, String), (Vec<u8>, u64)>,
    refuse: Option<Refused>,
    alive: Alive,
    wall: u64,
    asked: Vec<String>,
    id: u64,
}
impl Default for Fake {
    fn default() -> Fake {
        Fake { files: BTreeMap::new(), refuse: None, alive: Alive::Yes, wall: 1_798_571_100, asked: Vec::new(), id: 1 }
    }
}
impl Fake {
    fn put(&mut self, tree: u32, run: &str, file: &str, b: &[u8]) {
        self.files.insert((tree, run.into(), file.into()), (b.to_vec(), self.wall));
    }
    fn get(&mut self, tree: u32, run: &str, file: &str) -> Result<&(Vec<u8>, u64), Refused> {
        self.asked.push(file.into());
        if let Some(r) = self.refuse.filter(|_| file != "record") {
            return Err(r);
        }
        self.files.get(&(tree, run.into(), file.into())).ok_or(Refused::Gone)
    }
}
impl Host for Fake {
    fn trees(&mut self) -> Vec<Tree> {
        let mut t: Vec<u32> = self.files.keys().map(|k| k.0).collect();
        t.dedup();
        t.into_iter().map(|key| Tree { key, name: format!("tree{key}\u{1b}[2J") }).collect()
    }
    fn runs(&mut self, tree: u32) -> Vec<String> {
        self.files.keys().filter(|k| k.0 == tree && k.2 == "record").map(|k| k.1.clone()).chain(["..".into(), "junk".into()]).collect()
    }
    fn stat(&mut self, tree: u32, run: &str, file: &str) -> Result<Stat, Refused> {
        let id = self.id;
        self.get(tree, run, file).map(|f| Stat { len: f.0.len() as u64, written: f.1, id })
    }
    fn read(&mut self, tree: u32, run: &str, file: &str, at: u64, buf: &mut [u8]) -> Result<usize, Refused> {
        let f = &self.get(tree, run, file)?.0;
        let from = (at as usize).min(f.len());
        let n = buf.len().min(f.len() - from).min(50_000); // short reads
        buf[..n].copy_from_slice(&f[from..from + n]);
        Ok(n)
    }
    fn place(&mut self, tree: u32, run: &str, file: &str) -> Result<String, Refused> {
        self.get(tree, run, file).map(|_| format!("/t{tree}/{run}/{file}"))
    }
    fn alive(&mut self, _: &Process) -> Alive {
        self.alive
    }
    fn now(&mut self) -> Now {
        Now { wall: Some(self.wall), up: Some((self.wall - 1_798_570_000) * 100), boot: "boot".into(), offset: 0 }
    }
}

fn id(n: u64) -> String {
    format!("20261229T14{:04}Z-7", n)
}
fn text(v: &View) -> String {
    v.paint().iter().map(|r| r.text() + "\n").collect()
}

// ---- the view ----

#[test]
fn running_builds_come_first_then_todays_bad_ones_then_the_newest() {
    let mut h = Fake::default();
    let mut put = |tree, n: u64, verb: &str, lines: &[&str]| {
        let r = Rec::new(verb).at(n).add(&format!("run verb={verb} branch=main")).all(lines);
        h.put(tree, &id(n), "record", r.0.as_bytes());
    };
    put(1, 10, "green", &green());
    put(1, 20, "red", &[A[0], A[1], "step-end name=a v=fail rc=1", "end rc=1 done=0"]);
    put(1, 30, "runs", &["plan steps=a,b", A[1]]);
    put(1, 40, "runs-red", &["plan steps=a,b", A[1], "step-end name=a v=fail rc=1", "step name=b"]);
    put(2, 50, "new-green", &green());
    put(2, 5, "stopped", &["step name=a", "end rc=143 done=0"]);
    let old = Rec("una-run\t1\n".into(), 60).add("run verb=yesterday-red branch=main").add("end rc=1 done=0").0.replace("\t17985", "\t17984");
    h.put(2, &id(1), "record", old.as_bytes());
    let mut v = View::new();
    v.resize(200, 40);
    v.scan(&mut h);
    let lines = v.plain(&mut h);
    assert_eq!(lines[0], "Builds   2 running now, 2 went wrong today");
    let (rows, logs): (Vec<&String>, Vec<&String>) = lines[1..].iter().partition(|l| !l.starts_with(' '));
    // No file is there: that is said, under each that runs and each that failed.
    assert_eq!(logs.len(), 4, "{logs:?}");
    let verbs: Vec<&str> = rows.iter().map(|l| l.split(' ').next().unwrap()).collect();
    assert_eq!(verbs, ["runs-red", "runs", "red", "stopped", "new-green", "green", "yesterday-red"]);
    assert!(["running", "first to fail: a   steps: 0 passed   0 not run   1 failed", "1 of 2 steps", "since "].iter().all(|w| rows[0].contains(w)) && rows[2].contains("ended "), "{}", rows[0]);
    assert!(!lines.join("").contains('%') && !lines.join("").contains('\u{1b}'));
}

#[test]
fn a_run_shows_its_red_first_and_not_run_beside_passed_and_failed() {
    let mut h = Fake::default();
    let r = Rec::new("check").all(&[
        "plan steps=k,a,b,c", "step name=k of=3", "result step=k name=arm-wc v=fail log=arm-wc.log why=does~not~build", "result step=k name=x86 v=pass", "step-end name=k v=fail rc=1",
        A[1], A[2], "step name=b log=b.log", "step-end name=b v=noverdict rc=2 why=control~did~not~fire", "end rc=1 done=0",
    ]);
    h.put(1, ID, "record", r.0.as_bytes());
    h.put(1, ID, "arm-wc.log", b"compiling\nerror[E0425]: no such name\n");
    let mut v = View::new();
    v.resize(160, 40);
    v.scan(&mut h);
    v.press(&mut h, Key::Enter);
    let t = text(&v);
    assert!(t.contains("1 passed   1 not run   1 failed   1 without a result"), "{t}");
    assert!(t.find(words::WHAT_IS_RED).unwrap() < t.find(words::STEPS).unwrap());
    assert!(t.contains("k: arm-wc") && t.contains("does not build") && t.contains("1 passed   1 not run   1 failed") && t.contains("control did not fire"), "{t}");
    v.press(&mut h, Key::Char('l'));
    let t = text(&v);
    assert!(t.contains("check / k: arm-wc") && t.contains("! error[E0425]") && t.contains("1 line that looks like an error"), "{t}");
    v.press(&mut h, Key::Back);
    v.press(&mut h, Key::Back);
    assert!(text(&v).starts_with(words::TITLE));
    assert!(!v.press(&mut h, Key::Back)); // Esc on the first screen closes nothing
    assert!(v.press(&mut h, Key::Char('q')));
}

#[test]
fn a_running_step_says_how_long_and_whether_it_is_quiet() {
    let mut h = Fake::default();
    h.put(1, &id(1), "record", Rec::new("check").at(10).add("run verb=check args= feats=wc").add("step name=a").at(611).all(&["step-end name=a v=pass rc=0"]).0.as_bytes());
    h.put(1, &id(2), "record", Rec::new("check").at(1000).add("run verb=check args= feats=wc pid=7 proc=boot:1:99 branch=main").all(&["plan steps=a,b", A[1]]).0.as_bytes());
    h.put(1, &id(2), "a.log", b"x\n");
    h.alive = Alive::Yes;
    let mut v = View::new();
    v.resize(250, 40);
    v.scan(&mut h);
    assert!(text(&v).contains("in a, last time this took 10 min"), "{}", text(&v));
    h.wall += 300;
    v.turn(&mut h);
    let t = text(&v);
    assert!(t.contains("in a, no output for 5 min, last time this took 10 min"), "{t}");
    h.alive = Alive::No;
    v.turn(&mut h);
    assert!(text(&v).contains("gone") && text(&v).contains("it was in a"), "{}", text(&v));
    // Nobody knows how long it took: no time, in the list and on its own screen, however late it is.
    h.wall += 90_000;
    v.scan(&mut h);
    let row = text(&v).lines().find(|l| l.contains("gone")).unwrap().to_string();
    assert!(!row.contains(" h ") && !row.contains(" min "), "{row}");
    v.press(&mut h, Key::Enter);
    let place = text(&v).lines().nth(1).unwrap().to_string();
    assert!(place.contains("started ") && !place.contains("took"), "{place}");
    // A second `run` or `plan` line is damage.
    let twice = |more: &str| Rec::new("check").add("plan steps=a").add(more).run().damaged;
    assert_eq!([twice("note x=1"), twice("run verb=check"), twice("plan steps=b")], [0, 1, 1]);
}

#[test]
fn a_run_that_ends_between_two_looks_is_not_called_dead() {
    // The record is read, then the run writes its end and goes, then the process is asked for.
    struct Late(Fake, u32);
    impl Host for Late {
        fn trees(&mut self) -> Vec<Tree> { self.0.trees() }
        fn runs(&mut self, t: u32) -> Vec<String> { self.0.runs(t) }
        fn stat(&mut self, t: u32, r: &str, f: &str) -> Result<Stat, Refused> { self.0.stat(t, r, f) }
        fn read(&mut self, t: u32, r: &str, f: &str, at: u64, b: &mut [u8]) -> Result<usize, Refused> { self.0.read(t, r, f, at, b) }
        fn place(&mut self, t: u32, r: &str, f: &str) -> Result<String, Refused> { self.0.place(t, r, f) }
        fn alive(&mut self, _: &Process) -> Alive {
            self.1 += 1;
            self.0.put(1, ID, "record", Rec::new("check").all(&green()).0.as_bytes());
            Alive::No
        }
        fn now(&mut self) -> Now { self.0.now() }
    }
    let mut h = Late(Fake::default(), 0);
    h.0.put(1, ID, "record", Rec::new("check").all(&A).0.as_bytes());
    let mut v = View::new();
    v.scan(&mut h);
    assert_eq!((h.1, v.board.runs[0].state), (1, State::Passed));
}

#[test]
fn too_many_runs_are_said_to_be_too_many() {
    let mut h = Fake::default();
    let r = Rec::new("check").all(&green()).0;
    for n in 0..RUNS as u64 + 9 {
        h.put(1, &id(n), "record", r.as_bytes());
    }
    let mut v = View::new();
    v.scan(&mut h);
    assert_eq!(v.plain(&mut h).last().unwrap(), "Showing the newest 200 of 209 builds.");
    assert!(v.board.runs.iter().all(|e| e.id != id(0)));
    v.press(&mut h, Key::End);
    assert!(v.paint().iter().any(|r| r.chosen));
}

#[test]
fn two_runs_in_one_worktree_are_two_rows() {
    let mut h = Fake::default();
    h.put(1, "20261229T140211Z-7", "record", Rec::new("check").all(&green()).0.as_bytes());
    h.put(1, "20261229T140211Z-8", "record", Rec::new("gates").all(&A).0.as_bytes());
    let mut v = View::new();
    v.scan(&mut h);
    assert_eq!(v.plain(&mut h).len(), 3);
}

#[test]
fn nothing_yet_and_every_refusal_have_a_sentence() {
    let mut h = Fake::default();
    let mut v = View::new();
    v.scan(&mut h);
    assert!(text(&v).contains(words::EMPTY));
    for k in KEYS.iter().flat_map(|k| k.2) {
        v.press(&mut h, *k);
    }
    let open = |log: &str, r: Option<Refused>| {
        let mut h = Fake { refuse: r, ..Fake::default() };
        h.put(1, ID, "record", Rec::new("check").all(&["plan steps=a", &format!("step name=a{log}")]).0.as_bytes());
        h.put(1, ID, "a.log", b"");
        let mut v = View::new();
        v.scan(&mut h);
        v.press(&mut h, Key::Char('l'));
        text(&v)
    };
    assert!(open("", None).contains(words::NO_LOG));
    assert!(open(" out=terminal", None).contains(words::ON_THE_TERMINAL));
    assert!(open(" out=caller", None).contains(words::TO_THE_CALLER));
    assert!(open(" log=../../secret", None).contains(words::LOG_OUTSIDE));
    assert!(open(" log=a.log", None).contains(words::LOG_EMPTY_YET));
    assert!(open(" log=gone.log", None).contains(words::LOG_GONE));
    for r in [Refused::Outside, Refused::NotAFile, Refused::Denied, Refused::Failed] {
        assert!(open(" log=a.log", Some(r)).contains(words::refused(r)));
    }
}

/// `check > log 2>&1`: the log is the caller's own file, and a step's is a part of it, also after the run made its copy.
#[test]
fn a_step_shows_its_own_part_of_a_file() {
    let see = |lines: &[&str], files: &[(&str, &str)], keys: &[Key]| {
        let mut h = Fake::default();
        h.put(1, ID, "record", Rec::new("check").all(lines).0.as_bytes());
        files.iter().for_each(|(n, b)| h.put(1, ID, n, b.as_bytes()));
        let mut v = View::new();
        v.scan(&mut h);
        for k in keys {
            v.press(&mut h, *k);
        }
        text(&v)
    };
    let l = Key::Char('l');
    let run = ["output log=output.1-2.log from=4 file=/x/log", "plan steps=a,b", "step name=a log=output.1-2.log from=8", "step-end name=a v=pass rc=0 to=12", "step name=b log=output.1-2.log from=16"];
    let file = ("output.1-2.log", "old\nzzz\nAAA\nzzz\nBBB\nmore\n");
    let t = see(&run, &[file], &[l]);
    assert!(t.contains("BBB") && t.contains("more") && !t.contains("zzz") && t.contains("9 B"), "{t}");
    let t = see(&run, &[file], &[Key::Enter, l]);
    assert!(t.contains("AAA") && !t.contains("BBB") && !t.contains("zzz"), "{t}");
    assert!(see(&run, &[("output.1-2.log", "short\n")], &[l]).contains(words::LOG_GONE));
    let over = [&run[..], &["step-end name=b v=pass rc=0 to=25", "kept old=output.1-2.log log=output.log cut=4", "end rc=0 done=1"]].concat();
    let t = see(&over, &[("output.log", &file.1[4..])], &[Key::Enter, l]);
    assert!(t.contains("AAA") && !t.contains("BBB") && !t.contains("zzz"), "{t}");
    // Two files: `l` goes from one to the other and back.
    let two = ["plan steps=a", "step name=a log=output.1-2.log from=0 err=output.1-3.log err-from=4"];
    let files = [("output.1-2.log", "OUT\n"), ("output.1-3.log", "old\nerror: ERR\n")];
    let t = see(&two, &files, &[l]);
    assert!(t.contains("OUT") && t.contains(words::OTHER_OUTPUT.trim()), "{t}");
    let t = see(&two, &files, &[l, l]);
    assert!(t.contains("error: ERR") && !t.contains("old") && t.contains(words::ERROR_OUTPUT), "{t}");
    assert!(see(&two, &files, &[l, l, l]).contains("OUT"));
}

#[test]
fn every_state_has_a_word_of_its_own_and_every_key_a_row() {
    use State::*;
    let all = [Passed, InPart, Incomplete, Stopped, Failed, NoResult, Running, Died, NotKnown, Unreadable];
    let mut w: Vec<&str> = all.iter().map(|s| words::state(*s)).collect();
    w.sort_unstable();
    w.dedup();
    assert_eq!(w.len(), all.len());
    for a in [Act::Open, Act::Back, Act::Log, Act::First, Act::Next, Act::Help, Act::Quit] {
        assert!(KEYS.iter().any(|k| k.3 == a && k.2.iter().all(|&key| act(key) == Some(a))), "{a:?}");
    }
    assert_eq!(act(Key::Char('N')), Some(Act::Previous));
    assert_eq!(act(Key::Char('x')), None);
}

// ---- the live log ----

struct File {
    b: Vec<u8>,
    id: u64,
    err: Option<Refused>,
    read: usize,
    biggest: usize,
}
impl File {
    fn new(b: &[u8]) -> File {
        File { b: b.to_vec(), id: 1, err: None, read: 0, biggest: 0 }
    }
}
impl Source for File {
    fn stat(&mut self) -> Result<Stat, Refused> {
        self.err.map_or(Ok(Stat { len: self.b.len() as u64, written: 5, id: self.id }), Err)
    }
    fn read(&mut self, at: u64, buf: &mut [u8]) -> Result<usize, Refused> {
        let from = (at as usize).min(self.b.len());
        let n = buf.len().min(self.b.len() - from);
        buf[..n].copy_from_slice(&self.b[from..from + n]);
        self.read += n;
        self.biggest = self.biggest.max(buf.len());
        Ok(n)
    }
}
fn seen(l: &Log, n: usize) -> Vec<String> {
    l.rows(n).into_iter().map(|r| r.text).collect()
}
fn lines(n: usize) -> Vec<u8> {
    (0..n).flat_map(|i| if i % 1000 == 7 { format!("error: number {i}\n") } else { format!("line {i}\n") }.into_bytes()).collect()
}

#[test]
fn it_follows_and_stops_when_one_scrolls_up() {
    let mut f = File::new(&lines(50));
    let mut l = Log::new();
    l.turn(&mut f);
    assert_eq!(seen(&l, 3), ["line 47", "line 48", "line 49"]);
    f.b.extend(b"line 50\nhalf");
    l.turn(&mut f);
    assert_eq!(seen(&l, 3), ["line 49", "line 50", "half"]);
    l.step(&mut f, -2, 3);
    assert!(!l.following);
    f.b.extend(b" of it\nmore\n");
    l.turn(&mut f);
    assert_eq!(seen(&l, 3), ["line 47", "line 48", "line 49"]);
    l.step(&mut f, 100, 3);
    assert!(l.following);
    assert_eq!(seen(&l, 2), ["half of it", "more"]);
    l.home(&mut f);
    assert_eq!(seen(&l, 1), ["line 0"]);
    assert!(!l.turn(&mut f)); // nothing new
}

#[test]
fn red_lines_are_gone_to_in_order() {
    let mut f = File::new(&lines(5000));
    let mut l = Log::new();
    l.turn(&mut f);
    assert_eq!(l.marks(), 5);
    let at = |l: &Log| l.rows(9).into_iter().find(|r| Some(r.at) == l.at).unwrap().text;
    assert!(!l.next_red(&mut f)); // at the end there is none further down
    assert!(l.first_red(&mut f));
    assert_eq!((at(&l), l.rows(1)[0].text.clone()), ("error: number 7".into(), "line 5".into()));
    assert!(l.next_red(&mut f) && l.next_red(&mut f));
    assert_eq!(at(&l), "error: number 2007");
    assert!(l.previous_red(&mut f));
    assert_eq!(at(&l), "error: number 1007");
    assert!(l.previous_red(&mut f) && !l.previous_red(&mut f));
    l.end(&mut f);
    assert!(l.previous_red(&mut f));
    assert_eq!(at(&l), "error: number 4007");
    assert!(!l.next_red(&mut f));
}

#[test]
fn a_long_log_opens_at_its_end_and_is_read_in_bounded_turns() {
    let mut f = File::new(&lines(3_000_000));
    let len = f.b.len();
    let mut l = Log::new();
    l.turn(&mut f);
    assert_eq!(seen(&l, 1), ["line 2999999"]);
    assert!(f.read <= STEP + 256 * 1024 && f.biggest <= 256 * 1024 && l.reading().is_some());
    let mut turns = 1;
    while l.reading().is_some() {
        l.turn(&mut f);
        turns += 1;
    }
    assert_eq!(turns, len.div_ceil(STEP));
    assert!(l.marks() == MARKS && l.more_marks);
    // To the start and back by pages, across windows.
    l.home(&mut f);
    for _ in 0..300 {
        l.step(&mut f, 40, 40);
    }
    assert_eq!(seen(&l, 1), ["line 12000"]);
    l.step(&mut f, -1000, 40);
    assert_eq!(seen(&l, 1), ["line 11000"]);
}

#[test]
fn a_log_that_starts_over_is_replaced_or_goes_away() {
    let mut f = File::new(b"error: old\nold\n");
    let mut l = Log::new();
    l.turn(&mut f);
    assert_eq!(l.marks(), 1);
    f.b = b"new\n".to_vec();
    l.turn(&mut f);
    assert!(l.started_over && l.marks() == 0);
    assert_eq!(seen(&l, 5), ["new"]);
    (f.b, f.id) = (b"another file, longer\n".to_vec(), 2);
    l.turn(&mut f);
    assert_eq!(seen(&l, 5), ["another file, longer"]);
    f.err = Some(Refused::Gone);
    assert!(l.turn(&mut f) && !l.turn(&mut f));
    assert_eq!((l.refused, seen(&l, 5)), (Some(Refused::Gone), vec!["another file, longer".to_string()]));
    f.err = None;
    assert!(l.turn(&mut f) && l.refused.is_none());
}

#[test]
fn one_endless_line_and_noise_are_bounded() {
    let mut f = File::new(&vec![b'x'; 3_000_000]);
    f.b.extend(b"\nerror: after it\n");
    let mut l = Log::new();
    while { l.turn(&mut f); l.reading().is_some() } {}
    assert!(l.first_red(&mut f));
    assert!(l.rows(9).iter().any(|r| r.text == "error: after it"));
    l.home(&mut f);
    let first = &l.rows(1)[0];
    assert!(first.text.len() == LINE && first.more > 0);
    let mut d = Dice(7);
    let noise: Vec<u8> = (0..600_000).map(|_| d.next(256) as u8).collect();
    let mut f = File::new(&noise);
    let mut l = Log::new();
    for i in 0..300 {
        l.turn(&mut f);
        match d.next(7) {
            0 => l.step(&mut f, -(d.next(500) as isize), 40),
            1 => l.step(&mut f, d.next(500) as isize, 40),
            2 => l.home(&mut f),
            3 => l.end(&mut f),
            4 => drop(l.next_red(&mut f)),
            5 => drop(l.previous_red(&mut f)),
            _ => f.b.truncate(600_000 - i * 1000),
        }
        assert!(l.rows(40).iter().all(|r| !r.text.chars().any(char::is_control)));
    }
}

#[test]
fn every_fault_pattern_of_arroyo_marks_a_line() {
    let arroyo = include_str!("../../../../arroyo");
    let line = arroyo.lines().find_map(|l| l.strip_prefix("FAULT_PATTERNS='")).unwrap();
    for p in line.trim_end_matches('\'').split('|') {
        assert!(LOOKS_RED.contains(&p), "FAULT_PATTERNS has {p:?} and LOOKS_RED has not");
    }
    for ok in ["warning: unused", "0 errors", "test x ... ok", "test result: ok. 3 passed; 0 failed"] {
        assert!(!looks_red(ok), "{ok}");
    }
}

#[test]
fn the_colour_is_never_the_only_sign() {
    let mut h = Fake::default();
    h.put(1, ID, "record", Rec::new("check").all(&[A[0], A[1], "step-end name=a v=fail rc=1", "end rc=1 done=0"]).0.as_bytes());
    let mut v = View::new();
    v.scan(&mut h);
    v.press(&mut h, Key::Enter);
    for r in v.paint().iter().filter(|r| r.spans.iter().any(|s| s.tone == Tone::Bad && !s.text.trim().is_empty())) {
        assert!(r.text().contains('!') || r.text().contains("failed"), "{}", r.text());
    }
}

#[test]
fn a_run_says_why_it_failed_and_what_is_missing() {
    let says = |lines: &[&str]| {
        let mut h = Fake { alive: Alive::No, ..Fake::default() };
        h.put(1, ID, "record", Rec::new("check").all(lines).0.as_bytes());
        h.put(1, ID, "a.log", b"");
        let mut v = View::new();
        v.resize(200, 40);
        v.scan(&mut h);
        v.press(&mut h, Key::Enter);
        text(&v)
    };
    let t = says(&[A[0], A[1], "step-end name=a v=fail rc=127 missing=python3", "end rc=1 done=0"]);
    assert!(t.contains("a failed: python3 was not found.") && t.matches("a failed").count() == 1 && t.contains("failed: python3 was not found\n"), "{t}");
    assert!(says(&[A[0], A[1], "step-end name=a v=fail rc=127", "end rc=127 done=0"]).contains("a failed: a program it needs was not found."));
    assert!(says(&[A[0], A[1], "step-end name=a v=fail rc=126", "end rc=1 done=0"]).contains("could not be started"));
    // Nothing is red and none is open: the last step that gave a code of its own.
    let t = says(&["plan steps=a,b", "step name=b", "step-end name=b v=pass rc=0", A[1], "step-end name=a v=notrun rc=5", "end rc=1 done=0"]);
    assert!(t.contains("a failed (exit code 5).") && !t.contains(words::FAILED_BETWEEN), "{t}");
    assert!(says(&[A[1], A[2], "end rc=0 done=1"]).contains(words::NO_PLAN));
    // One and many; damage beside a red is not called a reason.
    let t = says(&[A[0], A[1], "step-end name=a v=pass rc=0 notrun=1 skips=1", "end rc=0 done=1"]);
    assert!(t.contains("but 1 step or test was not run.") && t.contains("1 line of the boot test's log speaks"), "{t}");
    assert!(says(&[A[0], A[1], "step-end name=a v=pass rc=0 parts=unseen", "end rc=0 done=1"]).contains(words::IN_PART_UNSEEN));
    let t = says(&[A[0], A[1], "step-end name=a v=fail rc=1", "step-end name=a v=fail rc=1", "end rc=1 done=0"]);
    assert!(t.contains("1 line of this record is damaged and left out.") && !t.contains("called passed"), "{t}");
}

#[test]
fn a_record_that_may_not_be_read_is_said() {
    struct Shut(Fake);
    impl Host for Shut {
        fn trees(&mut self) -> Vec<Tree> { self.0.trees() }
        fn runs(&mut self, t: u32) -> Vec<String> { self.0.runs(t) }
        fn stat(&mut self, _: u32, _: &str, _: &str) -> Result<Stat, Refused> { Err(Refused::Denied) }
        fn read(&mut self, _: u32, _: &str, _: &str, _: u64, _: &mut [u8]) -> Result<usize, Refused> { Err(Refused::Denied) }
        fn place(&mut self, t: u32, r: &str, f: &str) -> Result<String, Refused> { self.0.place(t, r, f) }
        fn alive(&mut self, _: &Process) -> Alive { Alive::Unknown }
        fn now(&mut self) -> Now { self.0.now() }
    }
    let mut h = Shut(Fake::default());
    h.0.put(1, ID, "record", Rec::new("check").0.as_bytes());
    let mut v = View::new();
    v.scan(&mut h);
    v.turn(&mut h);
    assert_eq!(v.plain(&mut h)[1..], ["1 more build is there, but you may not read it."]);
}

#[test]
fn every_build_that_runs_or_failed_says_where_its_log_is() {
    let mut h = Fake::default();
    h.put(1, ID, "a.log", b"x");
    h.put(1, ID, "b.log", b"x");
    h.put(1, ID, "all.log", b"x");
    let mut under = |lines: &[&str]| {
        h.put(1, ID, "record", Rec::new("check").all(lines).0.as_bytes());
        let mut v = View::new();
        v.scan(&mut h);
        v.plain(&mut h)[2..].to_vec()
    };
    let at = |f: &str| format!("/t1/{ID}/{f}");
    assert_eq!(under(&["step name=a log=a.log"]), [format!("    live log: {}", at("a.log"))]);
    assert_eq!(under(&["step name=a log=a.log err=b.log"]), [format!("    live log: {}", at("a.log")), format!("    its error output: {}", at("b.log"))]);
    assert_eq!(under(&["step name=a err=b.log"]), [format!("    live log: {}", at("b.log"))]);
    assert_eq!(under(&["output log=all.log", "step name=a"]), [format!("    live log: {}", at("all.log"))]); // a step that names none
    assert_eq!(under(&["step name=a out=terminal"]), [format!("    {}", words::ON_THE_TERMINAL)]);
    assert_eq!(under(&["step name=a out=caller"]), [format!("    {}", words::TO_THE_CALLER)]);
    assert_eq!(under(&["step name=a log=gone.log"]), [format!("    {}", words::LOG_GONE)]);
    assert_eq!(under(&["step name=a log=../b.log"]), [format!("    {}", words::LOG_OUTSIDE)]);
    let red = ["step name=k of=2", "result step=k name=leg v=fail log=a.log", "step-end name=k v=fail rc=1"];
    let failed = format!("    log of k: leg, which failed: {}", at("a.log"));
    assert_eq!(under(&[&red[..], &["step name=z log=b.log"]].concat()), [format!("    live log: {}", at("b.log")), failed.clone()]);
    assert_eq!(under(&[&red[..], &["end rc=1 done=0"]].concat()), [failed]);
    assert!(under(&green()).is_empty());
    // The live view shows the path of the log that is open.
    h.put(1, ID, "record", Rec::new("check").add("step name=a log=a.log err=b.log").0.as_bytes());
    let mut v = View::new();
    v.scan(&mut h);
    v.press(&mut h, Key::Char('l'));
    assert!(text(&v).lines().nth(1).unwrap().contains(&at("a.log")), "{}", text(&v));
    v.press(&mut h, Key::Char('l'));
    assert!(text(&v).lines().nth(1).unwrap().contains(&at("b.log")), "{}", text(&v));
    assert_eq!(crate::clean::pasted("/a/it's here").unwrap(), r"'/a/it'\''s here'");
    assert_eq!(crate::clean::pasted("/a\nb"), None);
}
