// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! The view: three screens as rows of characters. A face draws the rows, hands in keys and calls [`View::turn`] every second.

use crate::board::{Board, Entry};
use crate::clean::pasted;
use crate::host::{Host, Refused, Stat};
use crate::keys::{Act, KEYS, Key, act};
use crate::log::{Log, Source};
use crate::model::{Part, Red, Run, State, Step, Verdict, Went, bad_today, last_time};
use crate::record::log_name_ok;
use crate::words;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// Seconds without output after which a running step says so.
const QUIET: u64 = 60;

/// Never the only sign: beside each there is a word or a mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Strong,
    Dim,
    Good,
    Bad,
    Warn,
    Live,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub tone: Tone,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub spans: Vec<Span>,
    pub chosen: bool,
}

impl Row {
    fn of(tone: Tone, text: &str) -> Row {
        Row::default().and(tone, text)
    }
    fn and(mut self, tone: Tone, text: &str) -> Row {
        self.spans.push(Span { tone, text: text.to_string() });
        self
    }
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect::<String>().trim_end().to_string()
    }
    fn cut(mut self, width: usize) -> Row {
        let mut left = width;
        for s in &mut self.spans {
            let n = s.text.chars().count();
            if n > left {
                s.text = s.text.chars().take(left).collect();
            }
            left = left.saturating_sub(n);
        }
        self.spans.retain(|s| !s.text.is_empty());
        self
    }
}

/// `s` in a column of `n` and a space after it.
fn col(s: &str, n: usize) -> String {
    let have = s.chars().count();
    let mut out: String = if have > n { s.chars().take(n.saturating_sub(1)).chain(['…']).collect() } else { s.to_string() };
    out.extend(core::iter::repeat_n(' ', n.saturating_sub(have) + 1));
    out
}

fn tone(s: State) -> Tone {
    match s {
        State::Passed => Tone::Good,
        State::Failed | State::Died => Tone::Bad,
        State::InPart | State::Incomplete | State::Stopped | State::NoResult => Tone::Warn,
        State::Running => Tone::Live,
        State::NotKnown | State::Unreadable => Tone::Dim,
    }
}

fn verdict_tone(v: Verdict) -> Tone {
    match v {
        Verdict::Pass => Tone::Good,
        Verdict::Fail => Tone::Bad,
        _ => Tone::Warn,
    }
}

struct OneLog<'a> {
    host: &'a mut dyn Host,
    tree: u32,
    run: String,
    file: String,
    part: Part,
}

impl Source for OneLog<'_> {
    fn stat(&mut self) -> Result<Stat, Refused> {
        let s = self.host.stat(self.tree, &self.run, &self.file)?;
        let end = self.part.to.map_or(s.len, |t| t.min(s.len));
        // Shorter than where this began: it was emptied since, and what is in it is another's.
        Ok(Stat { len: end.checked_sub(self.part.from).ok_or(Refused::Gone)?, ..s })
    }
    fn read(&mut self, at: u64, buf: &mut [u8]) -> Result<usize, Refused> {
        let at = self.part.from.saturating_add(at);
        let room = self.part.to.map_or(u64::MAX, |t| t.saturating_sub(at));
        let n = usize::try_from(room).unwrap_or(usize::MAX).min(buf.len());
        self.host.read(self.tree, &self.run, &self.file, at, &mut buf[..n])
    }
}

struct Open {
    title: String,
    file: String,
    /// Where that is, or why it cannot be said.
    place: String,
    part: Part,
    /// The step's other output, in a file of its own; `l` changes to it and back.
    other: Option<(String, Part)>,
    errors: bool,
    log: Log,
    left: usize,
}

/// What a row of a run's screen is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Red(Red),
    Step(usize),
    Waiting(usize),
}

#[derive(Default)]
pub struct View {
    pub board: Board,
    /// The chosen run, by its folder: the list moves under it.
    chosen: Option<(u32, String)>,
    /// Its screen is open.
    run: bool,
    item: usize,
    log: Option<Open>,
    help: bool,
    note: Option<String>,
    width: usize,
    height: usize,
}

impl View {
    pub fn new() -> View {
        View { width: 100, height: 30, ..View::default() }
    }
    pub fn resize(&mut self, width: usize, height: usize) {
        (self.width, self.height) = (width.clamp(20, 1000), height.clamp(7, 1000));
    }
    /// Looks for new runs: every few seconds.
    pub fn scan(&mut self, host: &mut dyn Host) {
        self.board.scan(host);
    }
    /// Reads what changed: every second, and after a key.
    pub fn turn(&mut self, host: &mut dyn Host) {
        self.board.turn(host);
        self.with_log(host, |log, src, _| {
            log.turn(src);
        });
    }

    /// There is more of the open log to read: the next turn may come at once.
    pub fn busy(&self) -> bool {
        self.log.as_ref().is_some_and(|o| o.log.refused.is_none() && o.log.reading().is_some())
    }

    fn index(&self) -> usize {
        self.chosen.as_ref().and_then(|(t, id)| self.board.runs.iter().position(|e| e.tree == *t && e.id == *id)).unwrap_or(0)
    }
    fn entry(&self) -> Option<&Entry> {
        self.board.runs.get(self.index())
    }
    fn body(&self) -> usize {
        self.height.saturating_sub(6).max(1)
    }

    fn with_log(&mut self, host: &mut dyn Host, f: impl FnOnce(&mut Log, &mut dyn Source, usize)) {
        let (rows, chosen) = (self.body(), self.chosen.clone());
        if let (Some(o), Some((tree, run))) = (self.log.as_mut(), chosen) {
            let mut src = OneLog { host, tree, run, file: o.file.clone(), part: o.part };
            f(&mut o.log, &mut src, rows);
        }
    }

    /// True when the person wants to leave.
    pub fn press(&mut self, host: &mut dyn Host, key: Key) -> bool {
        self.note = None;
        let Some(act) = act(key) else { return false };
        match act {
            Act::Quit => return true,
            Act::Help => self.help = !self.help,
            Act::Back if self.help => self.help = false,
            _ if self.help => {}
            Act::Back if self.log.is_some() => self.log = None,
            Act::Back => self.run = false,
            Act::Move(k) if self.log.is_some() => self.move_log(host, k),
            Act::Move(k) => self.move_list(k),
            Act::First | Act::Next | Act::Previous => self.red_line(host, act),
            Act::Log if self.log.is_none() => self.open_log(host),
            Act::Open if self.log.is_none() => {
                if self.run {
                    self.open_log(host);
                } else if let Some(e) = self.entry() {
                    self.chosen = Some((e.tree, e.id.clone()));
                    (self.run, self.item) = (true, 0);
                }
            }
            Act::Log => {
                if let Some(o) = self.log.as_mut()
                    && let Some((file, part)) = o.other.take()
                {
                    o.other = Some((core::mem::replace(&mut o.file, file), core::mem::replace(&mut o.part, part)));
                    (o.log, o.left, o.errors) = (Log::new(), 0, !o.errors);
                }
                let place = self.log.as_ref().zip(self.entry()).map(|(o, e)| place(host, e, &o.file).unwrap_or_else(|why| why.to_string()));
                if let (Some(o), Some(place)) = (self.log.as_mut(), place) {
                    o.place = place;
                }
                self.with_log(host, |log, src, _| {
                    log.turn(src);
                });
            }
            Act::Open => {}
        }
        false
    }

    fn move_list(&mut self, k: Key) {
        let (len, at) = if self.run { (self.entry().map_or(0, |e| items(e).len()), self.item) } else { (self.board.runs.len(), self.index()) };
        let page = self.body() as isize;
        let by = match k {
            Key::Up => -1,
            Key::Down => 1,
            Key::PageUp => -page,
            Key::PageDown => page,
            Key::Home => isize::MIN + 1,
            Key::End => isize::MAX,
            _ => 0,
        };
        let to = at.saturating_add_signed(by).min(len.saturating_sub(1));
        if self.run {
            self.item = to;
        } else {
            self.chosen = self.board.runs.get(to).map(|e| (e.tree, e.id.clone()));
        }
    }

    fn move_log(&mut self, host: &mut dyn Host, k: Key) {
        let half = self.width / 2;
        if let Some(o) = self.log.as_mut() {
            match k {
                Key::Left => o.left = o.left.saturating_sub(half),
                Key::Right => o.left = o.left.saturating_add(half).min(crate::log::LINE),
                _ => {}
            }
        }
        self.with_log(host, |log, src, rows| match k {
            Key::Up => log.step(src, -1, rows),
            Key::Down => log.step(src, 1, rows),
            Key::PageUp => log.step(src, -(rows as isize), rows),
            Key::PageDown => log.step(src, rows as isize, rows),
            Key::Home => log.home(src),
            Key::End => log.end(src),
            _ => {}
        });
    }

    fn red_line(&mut self, host: &mut dyn Host, act: Act) {
        if self.log.is_none() {
            self.open_log(host);
        }
        let mut note = None;
        self.with_log(host, |log, src, _| {
            let found = match act {
                Act::First => log.first_red(src),
                Act::Next => log.next_red(src),
                _ => log.previous_red(src),
            };
            if !found {
                note = Some(match act {
                    _ if log.marks() == 0 && log.reading().is_some() => words::NO_RED_YET,
                    _ if log.marks() == 0 => words::NO_RED_LINE,
                    Act::Next => words::NO_MORE_BELOW,
                    _ => words::NO_MORE_ABOVE,
                });
            }
        });
        if let Some(n) = note {
            self.note = Some(n.to_string());
        }
    }

    /// The log of the chosen thing; from the list, of the first red one, else of the running step, else of the last that has one.
    fn open_log(&mut self, host: &mut dyn Host) {
        let Some(e) = self.entry() else { return };
        let picked = if self.run { items(e).get(self.item).copied() } else { None };
        let red = match picked {
            Some(Item::Red(r)) => Some(r),
            Some(Item::Step(step)) => Some(Red { step, result: None }),
            Some(Item::Waiting(_)) => None,
            None => {
                let step = e.run.open().or_else(|| e.run.steps.iter().rposition(|s| s.log.is_some()));
                e.run.reds(e.state).first().copied().or(step.map(|step| Red { step, result: None }))
            }
        };
        let step = red.and_then(|r| e.run.steps.get(r.step));
        let name = red.map_or(String::new(), |r| name_of(&e.run, r));
        let own = red.and_then(|r| r.result).and_then(|r| step?.results.get(r)?.log.clone());
        let whole = own.is_none();
        let part = if whole { step.map_or(Part::default(), |s| s.part) } else { Part::default() };
        let err = step.filter(|_| whole).and_then(|s| Some((s.err.clone().filter(|l| log_name_ok(l))?, s.err_part)));
        let (file, part, other, errors) = match (own.or_else(|| step?.log.clone()), err) {
            (None, Some((f, p))) => (Some(f), p, None, true),
            (f, other) => (f, part, other, false),
        };
        match file {
            None if red.is_some() => self.note = Some(words::no_log(step.map_or(Went::NotSaid, |s| s.went)).to_string()),
            None => self.note = Some(if over(e) { words::LOG_NEVER } else { words::LOG_NOT_BEGUN }.to_string()),
            Some(f) if !log_name_ok(&f) => self.note = Some(words::LOG_OUTSIDE.to_string()),
            Some(file) => {
                let mut title = e.run.verb.clone();
                if name != title {
                    title.push_str(" / ");
                    title.push_str(&name);
                }
                let place = place(host, e, &file).unwrap_or_else(|why| why.to_string());
                self.chosen = Some((e.tree, e.id.clone()));
                self.log = Some(Open { title, file, place, part, other, errors, log: Log::new(), left: 0 });
                self.with_log(host, |log, src, _| {
                    log.turn(src);
                });
            }
        }
    }

    /// The screen: never more rows than its height, none longer than its width.
    pub fn paint(&self) -> Vec<Row> {
        let mut rows = if self.help {
            self.paint_keys()
        } else if self.log.is_some() {
            self.paint_log()
        } else if self.run && self.entry().is_some() {
            self.paint_run()
        } else {
            self.paint_runs()
        };
        rows.truncate(self.height);
        rows.into_iter().map(|r| r.cut(self.width)).collect()
    }

    /// `./arroyo watch --once`: the list as lines of text.
    /// Under a build that runs, where its live log is; under one with a red step, where that step's log is.
    pub fn plain(&self, host: &mut dyn Host) -> Vec<String> {
        let mut out = vec![self.title().text()];
        for e in &self.board.runs {
            out.push(self.run_row(e).text());
            let live = if e.state == State::Running { e.run.open() } else { None };
            out.extend(live.into_iter().flat_map(|step| logs(host, e, Red { step, result: None }, words::LIVE_LOG)));
            let red = e.run.reds(e.state).first().copied();
            out.extend(red.into_iter().flat_map(|r| logs(host, e, r, &words::failed_log(&name_of(&e.run, r)))));
        }
        out.extend(self.below().iter().map(Row::text));
        out
    }

    fn title(&self) -> Row {
        let b = &self.board;
        let running = b.runs.iter().filter(|e| e.state == State::Running).count();
        let bad = b.runs.iter().filter(|e| bad_today(&e.run, e.state, &b.now));
        Row::of(Tone::Strong, &col(words::TITLE, 8)).and(Tone::Plain, &words::count_line(running, bad.count()))
    }

    fn below(&self) -> Vec<Row> {
        let (shown, all, unread) = (self.board.runs.len(), self.board.all, self.board.unread);
        let mut out = Vec::new();
        if shown == 0 && unread == 0 {
            out.push(Row::of(Tone::Plain, words::EMPTY));
        } else if shown.saturating_add(unread) < all {
            out.push(Row::of(Tone::Dim, &words::too_many(shown, all)));
        }
        out.extend((unread > 0).then(|| Row::of(Tone::Warn, &words::unread(unread))));
        out
    }

    fn frame(&self, head: Vec<Row>, list: Vec<Row>, foot: &str) -> Vec<Row> {
        let mut out = head;
        let room = self.height.saturating_sub(out.len() + 1);
        let chosen = list.iter().position(|r| r.chosen).unwrap_or(0);
        let from = if chosen < room { 0 } else { chosen + 1 - room };
        out.extend(list.into_iter().skip(from).take(room));
        while out.len() + 1 < self.height {
            out.push(Row::default());
        }
        out.push(match &self.note {
            Some(n) => Row::of(Tone::Strong, n),
            None => Row::of(Tone::Dim, foot),
        });
        out
    }

    fn paint_keys(&self) -> Vec<Row> {
        let list = KEYS.iter().map(|k| Row::of(Tone::Strong, &col(k.0, 20)).and(Tone::Plain, k.1)).collect();
        self.frame(vec![Row::of(Tone::Strong, words::KEYS_TITLE), Row::default()], list, words::FOOT_KEYS)
    }

    fn paint_runs(&self) -> Vec<Row> {
        let at = self.index();
        let mut list: Vec<Row> = self.board.runs.iter().map(|e| self.run_row(e)).collect();
        if let Some(r) = list.get_mut(at) {
            r.chosen = true;
        }
        list.extend(self.below());
        self.frame(vec![self.title(), Row::default()], list, words::FOOT_RUNS)
    }

    fn run_row(&self, e: &Entry) -> Row {
        let (r, now) = (&e.run, &self.board.now);
        if e.state == State::Unreadable {
            return Row::of(Tone::Plain, &col("-", 14)).and(Tone::Plain, &col(&e.tree_name, 34)).and(Tone::Dim, words::state(e.state));
        }
        let mut verb = r.verb.clone();
        if !r.args.is_empty() {
            verb.push(' ');
            verb.push_str(&r.args);
        }
        let mut sha = r.sha.clone();
        if r.dirty {
            sha.push_str(words::DIRTY);
        }
        let branch = if matches!(r.branch.as_str(), "" | "-" | "HEAD") { &e.tree_name } else { &r.branch };
        let t = r.tally();
        let red = r.red();
        let bar = if t.planned > 1 { bar(t.done, t.planned, 8) + " " + &words::steps_of(t.done, t.planned) } else { String::new() };
        let when = r.end.map(|x| x.at).or(r.begin).map_or(String::new(), |s| {
            words::row_time(&words::when(s.wall, now.wall, now.offset), r.end.is_some(), e.state == State::Running)
        });
        Row::of(Tone::Strong, &col(&verb, 14))
            .and(Tone::Plain, &col(branch, 24))
            .and(Tone::Dim, &col(&sha, 9))
            .and(if red { Tone::Bad } else { tone(e.state) }, &col(words::state(e.state), 14))
            .and(Tone::Plain, &col(&bar, 25))
            .and(Tone::Plain, &col(&took(e, now).unwrap_or_default(), 14))
            .and(Tone::Dim, &col(&when, 19))
            .and(if red { Tone::Bad } else { Tone::Plain }, &self.remark(e))
    }

    /// The end of a run's row: what a person would ask next.
    fn remark(&self, e: &Entry) -> String {
        let r = &e.run;
        if let Some(red) = r.reds(e.state).first() {
            let t = r.tally();
            let mut out = words::first_red(&name_of(r, *red));
            if t.planned > 1 {
                out.push_str("   ");
                out += words::STEPS_COUNTED;
                out += &words::counts(t.passed as u64, t.not_run as u64, t.failed as u64);
            }
            return out;
        }
        let open = r.open().map(|i| &r.steps[i]);
        match (e.state, open) {
            (State::Running, Some(s)) => {
                let more = self.going(e, s);
                let mut out = if s.name == r.verb { String::new() } else { words::now_in(&s.name) };
                if !out.is_empty() && !more.is_empty() {
                    out.push_str(", ");
                }
                out + &more
            }
            (State::Running, None) => String::new(),
            (State::Died | State::Stopped | State::NotKnown, Some(s)) if s.name != r.verb => words::was_in(&s.name),
            (State::Passed, _) => String::new(),
            _ => says(e, &self.board).into_iter().next().unwrap_or_default(),
        }
    }

    /// Of a step that runs: how long, how long last time, and whether it has gone quiet.
    fn going(&self, e: &Entry, s: &Step) -> String {
        let now = &self.board.now;
        let last = last_time(&e.run, &s.name, self.board.runs.iter().map(|x| &x.run)).map(words::time);
        let quiet = e.output.and_then(|o| now.wall?.checked_sub(o)).filter(|&q| q >= QUIET);
        let mut out = String::new();
        if s.of > 0 {
            out = words::results(s.results.len(), s.of);
        }
        let more = match (quiet, &last) {
            (Some(q), l) => words::quiet(&words::time(q), l.as_deref()),
            (None, Some(l)) => words::last_time(l),
            (None, None) => return out,
        };
        if !out.is_empty() {
            out.push_str(", ");
        }
        out + &more
    }

    fn paint_run(&self) -> Vec<Row> {
        let Some(e) = self.entry() else { return Vec::new() };
        let (r, now, t) = (&e.run, &self.board.now, e.run.tally());
        let mut title = self.run_row(e);
        title.spans.truncate(5);
        let mut place = e.tree_name.clone();
        if let Some(b) = r.begin {
            place.push_str("   ");
            place += &words::head(&words::when(b.wall, now.wall, now.offset), took(e, now).as_deref(), r.end.is_none() && e.state == State::Running);
        }
        let mut head = vec![title, Row::of(Tone::Plain, &place)];
        let mut counts = words::counts(t.passed as u64, t.not_run as u64, t.failed as u64);
        if t.unsure > 0 {
            counts += &words::unsure(t.unsure);
        }
        if t.waiting > 0 {
            counts += &words::waiting(t.waiting);
        }
        head.push(Row::of(Tone::Plain, &counts));
        head.extend(says(e, &self.board).iter().map(|s| Row::of(if e.state == State::Passed { Tone::Plain } else { tone(e.state) }, s)));
        if !r.feats.is_empty() {
            head.push(Row::of(Tone::Dim, &words::features(&r.feats)));
        }
        if r.dirty {
            head.push(Row::of(Tone::Dim, words::DIRTY_NOTE));
        }
        if r.steps.iter().any(Step::uncounted) {
            head.push(Row::of(Tone::Dim, words::NOT_COUNTED_NOTE));
        }
        if let Some(s) = r.steps.iter().find(|s| s.went != Went::NotSaid && s.log.is_none()) {
            head.push(Row::of(Tone::Dim, words::no_log(s.went)));
        }
        head.push(Row::default());

        let items = items(e);
        let unbegun = r.unbegun();
        let mut list = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let before = if i == 0 { None } else { items.get(i - 1) };
            match (item, before) {
                (Item::Red(_), None) => list.push(Row::of(Tone::Strong, words::WHAT_IS_RED)),
                (Item::Step(_) | Item::Waiting(_), None) => list.push(Row::of(Tone::Strong, words::STEPS)),
                (Item::Step(_) | Item::Waiting(_), Some(Item::Red(_))) => list.extend([Row::default(), Row::of(Tone::Strong, words::STEPS)]),
                _ => {}
            }
            let mut row = match *item {
                Item::Red(red) => {
                    let s = &r.steps[red.step];
                    let why = match red.result.and_then(|x| s.results.get(x)) {
                        Some(o) => o.why.clone(),
                        None if s.why.is_empty() => step_failed(r, s, false),
                        None => s.why.clone(),
                    };
                    Row::of(Tone::Bad, &col("!", 1)).and(Tone::Bad, &col(&name_of(r, red), 36)).and(Tone::Plain, &why)
                }
                Item::Step(i) => self.step_row(e, &r.steps[i]),
                Item::Waiting(i) => {
                    let word = if r.end.is_some() || e.state == State::Died { words::NEVER_BEGAN } else { words::WAITING };
                    Row::of(Tone::Dim, &col("", 1)).and(Tone::Dim, &col(unbegun.get(i).unwrap_or(&""), 36)).and(Tone::Dim, word)
                }
            };
            row.chosen = i == self.item.min(items.len().saturating_sub(1));
            list.push(row);
        }
        self.frame(head, list, words::FOOT_RUN)
    }

    fn step_row(&self, e: &Entry, s: &Step) -> Row {
        let (word, tone, took) = match (s.verdict, e.state) {
            _ if s.red() => (words::verdict(Verdict::Fail), Tone::Bad, s.took()),
            (Some(v), _) => (words::verdict(v), verdict_tone(v), s.took()),
            (None, State::Running) => (words::RUNNING_STEP, Tone::Live, s.begin.and_then(|b| b.until(&e.run.stamp(&self.board.now)?))),
            (None, _) => (words::LEFT_OPEN, Tone::Warn, None),
        };
        let mark = if tone == Tone::Bad { "!" } else { "" };
        let time = if s.end.is_none() && e.state != State::Running { String::new() } else { words::time_or(took) };
        let mut more: Vec<String> = Vec::new();
        if s.end.is_none() {
            more.extend(Some(self.going(e, s)).filter(|m| !m.is_empty()));
        } else {
            if s.passed.is_some() || s.not_run() > 0 || !s.results.is_empty() {
                let of = |v| s.results.iter().filter(|o| o.verdict == v).count() as u64;
                let passed = s.passed.unwrap_or(0).saturating_add(of(Verdict::Pass));
                more.push(words::counts(passed, s.not_run(), s.failed.saturating_add(of(Verdict::Fail))));
            }
            if s.uncounted() {
                more.push(words::NOT_COUNTED.to_string());
            }
            if s.skips > 0 {
                more.push(words::skipped_lines(s.skips));
            }
            if !s.whole() && !s.why.is_empty() {
                more.push(s.why.clone());
            } else if s.red() {
                more.extend(words::not_started(s.code, &s.missing));
            }
        }
        Row::of(Tone::Bad, &col(mark, 1))
            .and(Tone::Plain, &col(&s.name, 36))
            .and(tone, &col(word, 15))
            .and(Tone::Plain, &col(&time, 14))
            .and(Tone::Dim, &more.join(", "))
    }

    fn paint_log(&self) -> Vec<Row> {
        let Some(o) = &self.log else { return Vec::new() };
        let now = &self.board.now;
        let ago = o.log.written().and_then(|w| now.wall?.checked_sub(w)).map(words::time);
        let mut head = words::log_head(&words::size(o.log.len()), o.log.marks(), o.log.more_marks, ago.as_deref());
        if let Some(at) = o.log.reading() {
            head.push_str("   ");
            head += &words::log_reading(&words::size(at), &words::size(o.log.len()));
        }
        let over = self.entry().is_none_or(over);
        let state = if let Some(r) = o.log.refused {
            words::refused(r)
        } else if o.log.is_empty() {
            if over { words::LOG_EMPTY } else { words::LOG_EMPTY_YET }
        } else if o.log.started_over {
            words::LOG_STARTED_OVER
        } else if o.log.following {
            if over { words::AT_THE_END } else { words::FOLLOWING }
        } else {
            words::NOT_FOLLOWING
        };
        let title = Row::of(Tone::Strong, &o.title).and(Tone::Strong, if o.errors { words::ERROR_OUTPUT } else { "" });
        let state = Row::of(Tone::Dim, state).and(Tone::Dim, if o.other.is_some() { words::OTHER_OUTPUT } else { "" });
        let head = vec![title, Row::of(Tone::Dim, &o.place), Row::of(Tone::Plain, &head), state, Row::default()];
        let list = o.log.rows(self.body()).into_iter().map(|l| {
            let (mark, tone) = if l.red { ("!", Tone::Bad) } else { ("", Tone::Plain) };
            let text: String = l.text.chars().skip(o.left).collect();
            let mut row = Row::of(Tone::Bad, &col(mark, 1)).and(tone, &text);
            if l.more > 0 {
                row = row.and(Tone::Dim, &words::long_line(l.more));
            }
            if o.log.at == Some(l.at) {
                row.spans.iter_mut().for_each(|s| s.tone = Tone::Strong);
                row.spans[0].text = "> ".to_string();
            }
            row
        });
        self.frame(head, list.collect(), words::FOOT_LOG)
    }
}

fn bar(done: usize, of: usize, width: usize) -> String {
    let full = done.min(of).saturating_mul(width) / of.max(1);
    let mut s = String::from("[");
    s.extend(core::iter::repeat_n('#', full));
    s.extend(core::iter::repeat_n('-', width.saturating_sub(full)));
    s.push(']');
    s
}

/// The path of one log of a run, to be pasted; or the sentence that says why there is none.
fn place(host: &mut dyn Host, e: &Entry, file: &str) -> Result<String, &'static str> {
    if !log_name_ok(file) {
        return Err(words::LOG_OUTSIDE);
    }
    let path = host.place(e.tree, &e.id, file).map_err(words::refused)?;
    pasted(&path).ok_or(words::PATH_ODD)
}

/// The lines that say where the text of that step, or of that result in it, is.
fn logs(host: &mut dyn Host, e: &Entry, red: Red, what: &str) -> Vec<String> {
    let Some(step) = e.run.steps.get(red.step) else { return Vec::new() };
    let own = red.result.and_then(|r| step.results.get(r)?.log.as_ref());
    let whole = || e.run.output.as_ref().filter(|_| step.err.is_none() && step.went == Went::NotSaid);
    // Such a sentence needs no "live log:" before it.
    let said = |what: &str, why: &str| ["    ", if what == words::LIVE_LOG { "" } else { what }, why].concat();
    let mut out = Vec::new();
    let mut say = |what: &str, file: &str| {
        out.push(match place(host, e, file) {
            Ok(path) => ["    ", what, &path].concat(),
            Err(why) => said(what, why),
        });
    };
    if let Some(f) = own.or(step.log.as_ref()).or_else(whole) {
        say(what, f);
    }
    if let Some(f) = step.err.as_ref().filter(|_| own.is_none()) {
        say(if step.log.is_some() { words::ERROR_LOG } else { what }, f);
    }
    if out.is_empty() {
        out.push(said(what, words::no_log(step.went)));
    }
    out
}

fn name_of(run: &Run, red: Red) -> String {
    let Some(s) = run.steps.get(red.step) else { return String::new() };
    match red.result.and_then(|r| s.results.get(r)) {
        Some(o) => s.name.clone() + ": " + &o.name,
        None => s.name.clone(),
    }
}

fn over(e: &Entry) -> bool {
    e.run.end.is_some() || matches!(e.state, State::Died | State::Unreadable)
}

fn step_failed(run: &Run, s: &Step, named: bool) -> String {
    let code = s.code.or(run.end.map(|x| x.code));
    let why = words::not_started(code, &s.missing);
    if named { words::failed_step(&s.name, code, why.as_deref()) } else { words::failed(code, why.as_deref()) }
}

/// What is red first, then the steps in the order they began, then those that have not.
fn items(e: &Entry) -> Vec<Item> {
    let mut out: Vec<Item> = e.run.reds(e.state).into_iter().map(Item::Red).collect();
    out.extend((0..e.run.steps.len()).map(Item::Step));
    out.extend((0..e.run.unbegun().len()).map(Item::Waiting));
    out
}

/// The sentences about a run, the weightiest first.
fn says(e: &Entry, board: &Board) -> Vec<String> {
    let (r, mut out) = (&e.run, Vec::new());
    let open = r.open().map(|i| r.steps[i].name.as_str());
    let none = r.steps.is_empty();
    let counted: Vec<&Step> = r.counted().into_iter().map(|i| &r.steps[i]).collect();
    match e.state {
        State::Unreadable => return vec![words::UNREADABLE.to_string()],
        State::Failed => match r.reds(e.state).first() {
            Some(red) => {
                let s = &r.steps[red.step];
                out.push(if red.result.is_some() { words::failed_step(&name_of(r, *red), None, None) } else { step_failed(r, s, true) });
            }
            None => out.push(if none { words::FAILED_BEFORE } else { words::FAILED_BETWEEN }.to_string()),
        },
        State::Died => out.push(open.map_or(words::DIED_BEFORE.to_string(), words::died)),
        State::Stopped => out.push(match open {
            Some(s) => words::stopped(s),
            None => if none { words::STOPPED_BEFORE } else { words::STOPPED_BETWEEN }.to_string(),
        }),
        State::NoResult => out.push(words::NO_RESULT.to_string()),
        State::Incomplete => {
            let n = r.unbegun().len() + counted.iter().filter(|s| s.end.is_none()).count();
            if n > 0 {
                out.push(words::incomplete(n));
            } else if r.damaged == 0 && !r.too_long {
                out.push(words::INCOMPLETE_RECORD.to_string());
            }
        }
        State::InPart => {
            let steps = counted.iter().filter(|s| s.verdict == Some(Verdict::NotRun)).count() as u64;
            let n = counted.iter().fold(steps, |n, s| n.saturating_add(s.not_run()));
            let lines = counted.iter().fold(0u64, |n, s| n.saturating_add(s.skips));
            let uncounted = counted.iter().filter(|s| s.uncounted()).count();
            out.extend((n > 0).then(|| words::in_part(n)));
            out.extend((lines > 0).then(|| words::in_part_skips(lines)));
            out.extend((uncounted > 0).then(|| words::in_part_uncounted(uncounted)));
            out.extend(counted.iter().any(|s| s.unseen).then(|| words::IN_PART_UNSEEN.to_string()));
            out.extend(r.plan.is_empty().then(|| words::NO_PLAN.to_string()));
        }
        State::NotKnown => {
            let last = r.steps.iter().filter_map(|s| s.end.or(s.begin)).next_back().or(r.begin).map(|s| s.wall).max(e.output);
            let t = last.and_then(|l| board.now.wall?.checked_sub(l));
            out.push(words::not_known(t.map(words::time).as_deref()));
        }
        State::Passed | State::Running => {}
    }
    let damaged = r.damaged.saturating_add(u32::from(r.partial && over(e)));
    out.extend((damaged > 0).then(|| words::damaged(damaged, e.state == State::Incomplete)));
    out.extend(r.too_long.then(|| words::TOO_LONG.to_string()));
    out
}

/// How long a build took, or takes until now. Of one that is gone or cannot be seen nobody knows it.
fn took(e: &Entry, now: &crate::host::Now) -> Option<String> {
    (e.run.end.is_some() || e.state == State::Running).then(|| words::time_or(e.run.elapsed(now)))
}
