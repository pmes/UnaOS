// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! EVERY sentence and word a person reads in the build view. Nothing else in the core or a face holds one, but the key sheet
//! (`keys.rs`). `{}` is filled with counts, times and cleaned text.

use crate::host::Refused;
use crate::model::{State, Verdict, Went};
use alloc::format;
use alloc::string::{String, ToString};

pub const TITLE: &str = "Builds";
pub const KEYS_TITLE: &str = "Keys";
pub const WHAT_IS_RED: &str = "What failed";
pub const STEPS: &str = "Steps";
pub const EMPTY: &str = "No builds found. A build shows up here when it starts, unless its record is turned off.";
pub const FOOT_RUNS: &str = "Enter opens a build   l its live log   ? keys   q quit";
pub const FOOT_RUN: &str = "Enter or l opens the log   Esc back   ? keys";
pub const FOOT_LOG: &str = "f first error   n next   N previous   Esc back   ? keys";
pub const FOOT_KEYS: &str = "Esc back";

pub const RUNNING_STEP: &str = "running";
pub const WAITING: &str = "not started yet";
pub const NEVER_BEGAN: &str = "not run";
pub const LEFT_OPEN: &str = "did not finish";
pub const TIME_NOT_KNOWN: &str = "time not known";
pub const NOT_COUNTED: &str = "tests not counted";
pub const DIRTY: &str = "+";
pub const DIRTY_NOTE: &str = "+ after the commit: files had been changed since that commit.";

pub const NOT_COUNTED_NOTE: &str = "Some tests may have skipped themselves. This view cannot tell.";
pub const STOPPED_BEFORE: &str = "The build ended early, before its first step. It is not a pass.";
pub const FAILED_BEFORE: &str = "The build failed before its first step.";
pub const FAILED_BETWEEN: &str = "The build failed between two steps.";
pub const DIED_BEFORE: &str = "The build is gone and did not say how it ended. It is not a pass.";
pub const NO_RESULT: &str = "The build ended without a result. It is not a pass.";
pub const TOO_LONG: &str = "This record is too long. Only its first part and its end are shown, so it cannot be called passed.";
pub const UNREADABLE: &str = "This record is in a form this program does not know. A newer version may read it.";
pub const NO_LOG: &str = "This step keeps no log.";
/// Of a step, and of a build. Its text is in front of the person who started it, and nowhere else.
pub const ON_THE_TERMINAL: &str = "The output goes to the terminal where the build was started. No log is kept.";
pub const TO_THE_CALLER: &str = "The output does not go to a file. No log is kept.";
pub const LOG_NOT_BEGUN: &str = "The log has not been started yet.";
pub const LOG_NEVER: &str = "This step did not run, so it has no log.";
pub const LOG_EMPTY: &str = "There is nothing in this log.";
pub const LOG_EMPTY_YET: &str = "Nothing in the log yet.";
pub const LOG_GONE: &str = "The log is not there any more.";
pub const LOG_OUTSIDE: &str = "This log is outside the build's folder and is not opened from here.";
pub const LOG_STARTED_OVER: &str = "The log started over. This is the new one.";
/// After one of the next three, for a step whose error output went to a file of its own; `l` goes from one to the other.
pub const OTHER_OUTPUT: &str = "   l shows its other output";
pub const ERROR_OUTPUT: &str = " / error output";
pub const FOLLOWING: &str = "showing new lines as they come";
pub const AT_THE_END: &str = "this is the end of the log";
pub const NOT_FOLLOWING: &str = "press End to go to the last line";
pub const NO_RED_LINE: &str = "No line in this log looks like an error.";
pub const NO_RED_YET: &str = "No line so far looks like an error. The log is still being read.";
pub const NO_MORE_BELOW: &str = "No line further down looks like an error.";
pub const NO_PLAN: &str = "Nothing failed, but the list of planned steps is missing from the record, so some may not have run.";
/// Said by the terminal program, and by scripts/run-watch.sh before there is one (a test holds the two together).
pub const NOT_A_TERMINAL: &str = "This is not a terminal. Try: ./arroyo watch --once";
pub const BUILDING_VIEW: &str = "Building the view. This can take a minute.";
pub const VIEW_NOT_BUILT: &str = "The view could not be built. The builds themselves are not touched by this.";
/// After the sentence before it, when an earlier program is there.
pub const VIEW_LAST: &str = "This is the last one that was built.";
pub const VIEW_LATER: &str = "This is the short form, for this tree only. For the full view, run ./arroyo watch again when no build is running here.";
/// A build runs, so the program that is there is used although its source has changed.
pub const VIEW_OLDER: &str = "This view was built from older source. It is built anew the next time ./arroyo watch starts while no build is running here.";
/// Its first line, after the number.
pub const RUNNING_HERE: &str = "running in this tree";
pub const NO_MORE_ABOVE: &str = "No line further up looks like an error.";

pub fn state(s: State) -> &'static str {
    match s {
        State::Passed => "passed",
        State::InPart => "passed in part",
        State::Incomplete => "incomplete",
        State::Stopped => "stopped",
        State::Failed => "failed",
        State::NoResult => "no result",
        State::Running => "running",
        State::Died => "gone",
        State::NotKnown => "not known",
        State::Unreadable => "cannot be read",
    }
}

pub fn verdict(v: Verdict) -> &'static str {
    match v {
        Verdict::Pass => "passed",
        Verdict::Fail => "failed",
        Verdict::CutOff => "cut off",
        Verdict::NoResult => "no result",
        Verdict::NotRun => "not run",
    }
}

/// "40 s", "12 min", "3 h 5 min".
pub fn time(s: u64) -> String {
    match s {
        0..=59 => format!("{s} s"),
        60..=3599 => format!("{} min", s / 60),
        _ if s % 3600 < 60 => format!("{} h", s / 3600),
        _ => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}
pub fn time_or(s: Option<u64>) -> String {
    s.map_or(TIME_NOT_KNOWN.to_string(), time)
}

/// Year, month, day of a day counted from 1970 (the civil calendar).
fn day(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

/// The day a moment is in, where the clock on the wall is `offset` seconds from UTC. A moment no calendar holds is none.
pub fn day_of(at: u64, offset: i32) -> Option<i64> {
    let at = i64::try_from(at).ok().filter(|&a| a < 1 << 40)?;
    Some((at + i64::from(offset)).div_euclid(86_400))
}

/// "14:02", or "12-28 14:02" for another day than `now`'s.
pub fn when(at: u64, now: Option<u64>, offset: i32) -> String {
    let Some(d) = day_of(at, offset) else { return TIME_NOT_KNOWN.to_string() };
    let s = (at as i64 + i64::from(offset)).rem_euclid(86_400);
    let (h, m) = (s / 3600, s % 3600 / 60);
    if now.and_then(|n| day_of(n, offset)) == Some(d) {
        return format!("{h:02}:{m:02}");
    }
    let (_, month, dom) = day(d);
    format!("{month:02}-{dom:02} {h:02}:{m:02}")
}

pub fn size(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{} KB", n / 1024),
        _ => format!("{} MB", n / 1_048_576),
    }
}

/// "1 line", "2 lines".
fn some(n: u64, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

pub fn count_line(running: usize, bad: usize) -> String {
    format!("{running} running now, {bad} went wrong today")
}
pub fn counts(passed: u64, not_run: u64, failed: u64) -> String {
    format!("{passed} passed   {not_run} not run   {failed} failed")
}
pub fn unsure(n: usize) -> String {
    format!("   {n} without a result")
}
pub fn waiting(n: usize) -> String {
    format!("   {n} not started yet")
}
pub fn steps_of(done: usize, planned: usize) -> String {
    format!("{done} of {planned} steps")
}
/// With no time for a build that never said its end: nobody knows how long it took.
pub fn head(started: &str, elapsed: Option<&str>, running: bool) -> String {
    match elapsed {
        Some(t) if running => format!("started {started}, {t} so far"),
        Some(t) => format!("started {started}, took {t}"),
        None => format!("started {started}"),
    }
}
pub fn features(f: &str) -> String {
    format!("features: {f}")
}
pub fn first_red(name: &str) -> String {
    format!("first to fail: {name}")
}
/// Before the counts of a build's steps, where they stand beside one step's name.
pub const STEPS_COUNTED: &str = "steps: ";
/// Before a path, alone at the end of its line, to be copied from there.
pub const LIVE_LOG: &str = "live log: ";
pub fn failed_log(step: &str) -> String {
    format!("log of {step}, which failed: ")
}
pub const ERROR_LOG: &str = "its error output: ";
pub const PATH_ODD: &str = "The path of this log has characters that cannot be shown here.";
pub fn now_in(step: &str) -> String {
    format!("in {step}")
}
pub fn was_in(step: &str) -> String {
    format!("it was in {step}")
}
pub fn in_part(n: u64) -> String {
    format!("Nothing failed, but {} not run.", some(n, "step or test was", "steps or tests were"))
}
pub fn in_part_skips(lines: u64) -> String {
    format!("Nothing failed, but {} of something skipped.", some(lines, "line of the boot test's log speaks", "lines of the boot test's log speak"))
}
pub fn in_part_uncounted(steps: usize) -> String {
    format!("Nothing failed, but the tests of {} were not counted, so some may not have run.", some(steps as u64, "step", "steps"))
}
pub const IN_PART_UNSEEN: &str = "Nothing failed. This kind of build does not say what it skipped, so some of it may not have run.";
pub fn incomplete(n: usize) -> String {
    format!("The build says it passed, but {} did not finish. It is not a pass.", some(n as u64, "planned step", "planned steps"))
}
pub const INCOMPLETE_RECORD: &str = "The build says it passed, but its record does not show it. It is not a pass.";
pub fn damaged(n: u32, instead_of_passed: bool) -> String {
    let so = if instead_of_passed { " So it cannot be called passed." } else { "" };
    format!("{} damaged and left out.{so}", some(u64::from(n), "line of this record is", "lines of this record are"))
}
pub fn stopped(step: &str) -> String {
    format!("The build ended early, in {step}. It is not a pass.")
}
pub const STOPPED_BETWEEN: &str = "The build ended early, between two steps. It is not a pass.";
pub fn died(step: &str) -> String {
    format!("The build is gone and did not say how it ended. It was in {step}. It is not a pass.")
}
pub fn not_known(t: Option<&str>) -> String {
    let quiet = t.map_or(String::new(), |t| format!("Nothing new for {t}. "));
    format!("{quiet}It cannot be seen from here whether the build is still going.")
}
/// Why a command never came to its work, by the two codes a shell has for that.
pub fn not_started(code: Option<u64>, program: &str) -> Option<String> {
    match code? {
        127 if !program.is_empty() => Some(format!("{program} was not found")),
        127 => Some("a program it needs was not found".to_string()),
        126 => Some("a program it needs could not be started".to_string()),
        _ => None,
    }
}
pub fn failed_step(step: &str, code: Option<u64>, why: Option<&str>) -> String {
    format!("{step} {}.", failed(code, why))
}
/// The same beside the step's name.
pub fn failed(code: Option<u64>, why: Option<&str>) -> String {
    match (why, code) {
        (Some(w), _) => format!("failed: {w}"),
        (None, Some(c)) => format!("failed (exit code {c})"),
        (None, None) => "failed".to_string(),
    }
}
/// The time in a run's row: when it ended, or since when it runs, or when one began that never said its end.
pub fn row_time(at: &str, ended: bool, running: bool) -> String {
    format!("{} {at}", if ended { "ended" } else if running { "since" } else { "started" })
}
pub fn last_time(t: &str) -> String {
    format!("last time this took {t}")
}
pub fn quiet(t: &str, last: Option<&str>) -> String {
    let last = last.map_or(String::new(), |l| format!(", {}", last_time(l)));
    format!("no output for {t}{last}")
}
pub fn skipped_lines(n: u64) -> String {
    format!("{} that something was skipped", some(n, "line says", "lines say"))
}
pub fn results(done: usize, of: u64) -> String {
    if of > 0 { format!("{done} of {of}") } else { format!("{done} done") }
}
pub fn too_many(shown: usize, all: usize) -> String {
    format!("Showing the newest {shown} of {all} builds.")
}
pub fn unread(n: usize) -> String {
    format!("{} there, but you may not read {}.", some(n as u64, "more build is", "more builds are"), if n == 1 { "it" } else { "them" })
}
pub fn log_head(size: &str, red: usize, more: bool, ago: Option<&str>) -> String {
    let more = if more { "more than " } else { "" };
    let ago = ago.map_or(String::new(), |a| format!(", last output {a} ago"));
    format!("{size}, {more}{}{ago}", some(red as u64, "line that looks like an error", "lines that look like errors"))
}
pub fn log_reading(at: &str, of: &str) -> String {
    format!("Reading the log: {at} of {of}")
}
pub fn long_line(n: usize) -> String {
    format!(" (long line: {})", some(n as u64, "more character", "more characters"))
}
/// Why there is no log to open.
pub fn no_log(went: Went) -> &'static str {
    match went {
        Went::Terminal => ON_THE_TERMINAL,
        Went::Caller => TO_THE_CALLER,
        Went::NotSaid => NO_LOG,
    }
}
pub fn refused(r: Refused) -> &'static str {
    match r {
        Refused::Gone => LOG_GONE,
        Refused::Outside => LOG_OUTSIDE,
        Refused::NotAFile => "The log cannot be opened: it is not a file.",
        Refused::Denied => "The log cannot be opened: you may not read it.",
        Refused::Failed => "The log cannot be opened: reading it failed.",
    }
}
