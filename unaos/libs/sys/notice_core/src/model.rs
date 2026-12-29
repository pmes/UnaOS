//! The card stack, the Center and the unread count. The kernel's journal is the truth: every pass hands the whole list to
//! [`Shell::sync`], so nothing here can drift from it. What the kernel must be told comes back as [`Fx`]; what is on the
//! glass is read from [`Shell::cards`] and [`Shell::center`].
//!
//! The rules: three cards, newest on top, five seconds each; a fourth waits its turn and is never dropped from the journal; the
//! pointer over a card stops its clock; opening the Center marks what it shows as read. **The gap rule:** a program started
//! again in the same session shows what it finds waiting in the Center only; the first start of a session shows it as cards.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::lay;
use crate::wire;
use prefs_core::notify::{route, Rule};

pub const STACK_MAX: usize = 3;
pub const CARD_MS: u64 = 5000;
/// A card the pointer leaves stays at least this long.
pub const HOVER_KEEP_MS: u64 = 1500;
/// Cards that may wait; past it the oldest waiting one is in the Center only.
pub const WAIT_MAX: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub seq: u32,
    pub at: u64,
    pub flags: u8,
    pub app: Vec<u8>,
    pub title: Vec<u8>,
    pub line: Vec<u8>,
    pub label: Vec<u8>,
}

impl Item {
    pub fn of(p: &wire::Post) -> Item {
        Item { seq: p.seq, at: p.at, flags: p.flags, app: p.app.into(), title: p.title.into(), line: p.line.into(), label: p.label.into() }
    }
    pub fn read(&self) -> bool {
        self.flags & wire::P_READ != 0
    }
    pub fn acts(&self) -> bool {
        self.flags & wire::P_ACT != 0
    }
    pub fn has_button(&self) -> bool {
        self.acts() && !self.label.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct Card {
    pub item: Item,
    born: u64,
    until: u64,
    /// The time left, frozen while the pointer is over it (0 = the clock runs).
    left: u64,
}

/// What the kernel is told, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fx {
    Shown(u32),
    Read(u32),
    Dismiss(u32),
    Clear,
    Act(u32),
    Tone,
}

/// A row of the open Center: a poster's head or one of its items, `y` its top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub head: bool,
    pub ix: usize,
    pub y: usize,
}

/// A post's own words on the wire (the kernel kept printable ASCII only).
pub fn word(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap_or("?")
}

#[derive(Default)]
pub struct Shell {
    /// What was decided, one wire line each; the program prints and empties it.
    pub log: Vec<String>,
    /// The journal, oldest first.
    pub items: Vec<Item>,
    /// Newest first.
    pub cards: Vec<Card>,
    wait: Vec<Item>,
    pub center: bool,
    last: u32,
    /// The next [`sync`](Shell::sync) is the backlog of a restarted program.
    gap: bool,
}

impl Shell {
    /// `restart`: the session had this program before (the gap rule).
    pub fn new(restart: bool) -> Shell {
        Shell { gap: restart, ..Shell::default() }
    }

    /// The journal as it is now. New posts are routed: `rule` answers for a poster, `dnd` for the moment.
    pub fn sync(&mut self, list: Vec<Item>, mut rule: impl FnMut(&[u8]) -> Rule, dnd: bool, now: u64) -> Vec<Fx> {
        let mut fx = Vec::new();
        self.items = list;
        let items = &self.items;
        self.wait.retain(|w| items.iter().any(|i| i.seq == w.seq)); // cleared or trimmed before its turn: nothing to show
        let gap = core::mem::take(&mut self.gap);
        let new: Vec<Item> = self.items.iter().filter(|i| i.seq > self.last).cloned().collect();
        let mut tone = false;
        let mut queued = Vec::new();
        for i in new {
            self.last = i.seq;
            let (shown, kept, sound) = route(&rule(&i.app), i.flags & wire::P_QUIET != 0, dnd);
            let old = gap || i.flags & (wire::P_SHOWN | wire::P_READ) != 0;
            let to = if !kept { "blocked(allow=0)" } else if shown && !old && !self.center { "banner" } else { "collected" };
            self.log.push(format!("[notify] post app={} title={} dnd={} -> {}", word(&i.app), word(&i.title), dnd as u8, to));
            if !kept {
                self.items.retain(|x| x.seq != i.seq);
                fx.push(Fx::Dismiss(i.seq));
                continue;
            }
            if old {
                continue;
            }
            tone |= sound;
            if shown && !self.center {
                if self.wait.len() >= WAIT_MAX {
                    let old = self.wait.remove(0);
                    self.log.push(format!("[notify] closed by=overflow title={} (kept in the center)", word(&old.title)));
                }
                queued.push(i.seq);
                self.wait.push(i);
            }
        }
        if tone {
            fx.push(Fx::Tone);
        }
        self.promote(now, &mut fx);
        for i in self.wait.iter().filter(|i| queued.contains(&i.seq)) {
            self.log.push(format!("[notify] queued title={} waiting={}", word(&i.title), self.wait.len()));
        }
        fx
    }

    /// Free slots take the oldest waiting cards; not while the Center lists them.
    fn promote(&mut self, now: u64, fx: &mut Vec<Fx>) {
        while self.cards.len() < STACK_MAX && !self.wait.is_empty() && !self.center {
            let item = self.wait.remove(0);
            fx.push(Fx::Shown(item.seq));
            self.cards.insert(0, Card { item, born: now, until: now + CARD_MS, left: 0 });
        }
    }

    /// Time passes; `hover` = the card under the pointer.
    pub fn tick(&mut self, now: u64, hover: Option<u32>) -> Vec<Fx> {
        let mut fx = Vec::new();
        let log = &mut self.log;
        self.cards.retain_mut(|c| {
            if hover == Some(c.item.seq) {
                if c.left == 0 {
                    c.left = c.until.saturating_sub(now).max(HOVER_KEEP_MS);
                }
                c.until = now + c.left;
                return true;
            }
            c.left = 0;
            if now >= c.until {
                log.push(format!("[notify] closed by=timeout title={}", word(&c.item.title)));
                log.push(format!("[notify] toast close reason=timeout after_ms={}", now.saturating_sub(c.born)));
            }
            now < c.until
        });
        self.promote(now, &mut fx);
        fx
    }

    /// Nothing is timed: the program may sleep until it is woken.
    pub fn idle(&self) -> bool {
        self.cards.is_empty() && (self.wait.is_empty() || self.center)
    }

    pub fn waiting(&self) -> usize {
        self.wait.len()
    }

    /// A press on the card `seq` at card-local `(x, y)`: its button acts, its body dismisses the card (the post stays).
    pub fn press_card(&mut self, seq: u32, x: usize, y: usize, now: u64) -> Vec<Fx> {
        let mut fx = Vec::new();
        if let Some(k) = self.cards.iter().position(|c| c.item.seq == seq) {
            let c = self.cards.remove(k);
            let button = lay::card_hit(x, y, c.item.has_button()) == lay::CardHit::Button;
            self.log.push(format!("[notify] closed by={} title={}", if button { "button" } else { "press" }, word(&c.item.title)));
            if button {
                if let Some(i) = self.items.iter_mut().find(|i| i.seq == seq) {
                    i.flags |= wire::P_READ; // the kernel marks it with the action
                }
                fx.push(Fx::Act(seq));
            }
        }
        self.promote(now, &mut fx);
        fx
    }

    /// Open the Center (`by` = bell | clock): everything it shows is read.
    pub fn open(&mut self, by: &str) -> Vec<Fx> {
        self.center = true;
        let (unread, rows) = (self.unread(), self.rows());
        let mut apps: Vec<&[u8]> = self.items.iter().map(|i| &i.app[..]).collect();
        apps.sort_unstable();
        apps.dedup();
        let shown = rows.iter().filter(|r| !r.head).count();
        let l = format!("[notify] center open items={} unread={} apps={} shown={} by={}", self.items.len(), unread, apps.len(), shown, by);
        self.log.push(l);
        self.see()
    }

    /// `by` = bell | clock | outside | action.
    pub fn close(&mut self, by: &str, now: u64) -> Vec<Fx> {
        self.center = false;
        self.log.push(format!("[notify] center close by={}", by));
        let mut fx = Vec::new();
        self.promote(now, &mut fx);
        fx
    }

    /// Mark what the open Center shows as read.
    pub fn see(&mut self) -> Vec<Fx> {
        let mut fx = Vec::new();
        if self.center {
            for r in self.rows().iter().filter(|r| !r.head) {
                let i = &mut self.items[r.ix];
                if !i.read() {
                    i.flags |= wire::P_READ;
                    fx.push(Fx::Read(i.seq));
                }
            }
        }
        fx
    }

    /// A press inside the Center at its own `(x, y)`.
    pub fn press_center(&mut self, x: usize, y: usize, now: u64) -> Vec<Fx> {
        if lay::inside(x, y, lay::CLEAR) {
            self.items.clear();
            self.wait.clear();
            return alloc::vec![Fx::Clear];
        }
        let hit = self.rows().into_iter().find(|r| !r.head && y >= r.y && y < r.y + lay::ITEM_H);
        let Some(r) = hit else { return Vec::new() };
        let seq = self.items[r.ix].seq;
        if x + 4 >= lay::DX_X && x < lay::DX_X + lay::DX_W + 4 {
            let gone = self.items.remove(r.ix);
            self.log.push(format!("[notify] center dismiss title={} left={}", word(&gone.title), self.items.len()));
            self.wait.retain(|i| i.seq != seq);
            let mut fx = alloc::vec![Fx::Dismiss(seq)];
            fx.extend(self.see()); // the row that scrolled into view is seen
            fx
        } else if self.items[r.ix].acts() {
            self.wait.retain(|i| i.seq != seq);
            let mut fx = alloc::vec![Fx::Act(seq)];
            fx.extend(self.close("action", now));
            fx
        } else {
            Vec::new()
        }
    }

    pub fn unread(&self) -> usize {
        self.items.iter().filter(|i| !i.read()).count()
    }

    /// The rows the Center has room for: posters by their newest post, each one's posts newest first.
    pub fn rows(&self) -> Vec<Row> {
        let mut apps: Vec<&[u8]> = Vec::new();
        for i in self.items.iter().rev() {
            if !apps.iter().any(|a| *a == &i.app[..]) {
                apps.push(&i.app);
            }
        }
        let mut rows = Vec::new();
        let mut y = lay::HEAD_H + 4;
        for a in apps {
            let mine = self.items.iter().enumerate().rev().filter(|(_, i)| i.app == a);
            for (n, (ix, _)) in mine.enumerate() {
                for head in [true, false] {
                    if head && n > 0 {
                        continue;
                    }
                    let h = if head { lay::GROUP_H } else { lay::ITEM_H };
                    if y + h > lay::CENTER.1 - 4 {
                        return rows;
                    }
                    rows.push(Row { head, ix, y });
                    y += h;
                }
            }
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use prefs_core::notify::DEFAULT;

    fn item(seq: u32, app: &str, flags: u8) -> Item {
        Item { seq, at: 0, flags, app: app.into(), title: b"t".to_vec(), line: Vec::new(), label: if flags & wire::P_ACT != 0 { b"Open".to_vec() } else { Vec::new() } }
    }
    fn seqs(s: &Shell) -> Vec<u32> {
        s.cards.iter().map(|c| c.item.seq).collect()
    }

    #[test]
    fn three_cards_and_the_fourth_waits() {
        let mut s = Shell::new(false);
        let j: Vec<Item> = (1..=4).map(|k| item(k, "a", 0)).collect();
        let fx = s.sync(j.clone(), |_| DEFAULT, false, 1000);
        assert_eq!(fx, vec![Fx::Tone, Fx::Shown(1), Fx::Shown(2), Fx::Shown(3)]);
        assert_eq!((seqs(&s), s.waiting(), s.unread()), (vec![3, 2, 1], 1, 4));
        assert_eq!(s.tick(1000 + CARD_MS - 1, None), vec![]);
        // the pointer holds card 2; the other two time out and the fourth takes a slot
        assert_eq!(s.tick(1000 + CARD_MS, Some(2)), vec![Fx::Shown(4)]);
        assert_eq!(seqs(&s), vec![4, 2]);
        assert!(!s.idle());
        s.tick(1000 + CARD_MS + 1, None);
        assert_eq!(seqs(&s), vec![4, 2], "a card the pointer leaves stays {HOVER_KEEP_MS} ms");
        s.tick(1000 + 2 * CARD_MS, None);
        assert!(s.idle());
        // the same journal again shows nothing twice
        assert_eq!(s.sync(j, |_| DEFAULT, false, 20_000), vec![]);
        assert_eq!(
            [0, 3, 4, 5, 6].map(|k| s.log[k].as_str()),
            [
                "[notify] post app=a title=t dnd=0 -> banner",
                "[notify] post app=a title=t dnd=0 -> banner",
                "[notify] queued title=t waiting=1",
                "[notify] closed by=timeout title=t",
                "[notify] toast close reason=timeout after_ms=5000",
            ]
        );
    }

    #[test]
    fn a_restart_collects_the_backlog_and_a_first_start_shows_it() {
        for restart in [false, true] {
            let mut s = Shell::new(restart);
            let fx = s.sync(vec![item(1, "a", 0), item(2, "a", wire::P_SHOWN)], |_| DEFAULT, false, 0);
            assert_eq!(fx, if restart { vec![] } else { vec![Fx::Tone, Fx::Shown(1)] });
            assert_eq!(s.unread(), 2);
            // what comes after the backlog is a card either way
            let fx = s.sync(vec![item(1, "a", 0), item(2, "a", wire::P_SHOWN), item(3, "a", 0)], |_| DEFAULT, false, 0);
            assert_eq!(fx, vec![Fx::Tone, Fx::Shown(3)]);
        }
    }

    #[test]
    fn a_post_gone_from_the_journal_does_not_wait_for_a_card() {
        let mut s = Shell::new(false);
        s.sync((1..=6).map(|k| item(k, "a", 0)).collect(), |_| DEFAULT, false, 0);
        assert_eq!((seqs(&s), s.waiting()), (vec![3, 2, 1], 3));
        s.sync(vec![item(1, "a", 0), item(5, "a", 0)], |_| DEFAULT, false, 1);
        assert_eq!((seqs(&s), s.waiting()), (vec![3, 2, 1], 1), "a card on the glass stays its time");
        s.tick(1_000_000, None);
        assert_eq!(seqs(&s), vec![5]);
    }

    #[test]
    fn rules_quiet_and_do_not_disturb() {
        let mut s = Shell::new(false);
        let rule = |a: &[u8]| match a {
            b"off" => Rule { allow: false, ..DEFAULT },
            b"ctr" => Rule { center: true, sound: false, ..DEFAULT },
            _ => DEFAULT,
        };
        let fx = s.sync(vec![item(1, "off", 0), item(2, "ctr", 0), item(3, "q", wire::P_QUIET)], rule, false, 0);
        assert_eq!(fx, vec![Fx::Dismiss(1), Fx::Tone]);
        assert_eq!((s.cards.len(), s.unread()), (0, 2));
        assert_eq!(s.log[0], "[notify] post app=off title=t dnd=0 -> blocked(allow=0)");
        assert_eq!(s.log[1], "[notify] post app=ctr title=t dnd=0 -> collected");
        let j = vec![item(2, "ctr", 0), item(3, "q", wire::P_QUIET), item(4, "x", 0)];
        assert_eq!(s.sync(j, rule, true, 0), vec![], "Do Not Disturb: no card, no sound");
        assert_eq!(s.unread(), 3);
    }

    #[test]
    fn the_center_reads_dismisses_acts_and_clears() {
        let mut s = Shell::new(false);
        s.sync(vec![item(1, "a", 0), item(2, "b", wire::P_ACT), item(3, "a", 0)], |_| DEFAULT, true, 0);
        assert_eq!(s.open("bell"), vec![Fx::Read(3), Fx::Read(1), Fx::Read(2)]);
        assert_eq!(s.unread(), 0);
        let rows = s.rows();
        assert_eq!(rows.iter().map(|r| (r.head, s.items[r.ix].seq)).collect::<Vec<_>>(), vec![(true, 3), (false, 3), (false, 1), (true, 2), (false, 2)]);
        // a post while it is open is listed, not carded
        let j = vec![item(1, "a", 1), item(2, "b", 1 | wire::P_ACT), item(3, "a", 1), item(4, "c", 0)];
        s.sync(j, |_| DEFAULT, false, 0);
        assert!(s.cards.is_empty());
        assert_eq!(s.see(), vec![Fx::Read(4)]);
        let y = |s: &Shell, q: u32| s.rows().iter().find(|r| !r.head && s.items[r.ix].seq == q).unwrap().y + 1;
        assert_eq!(s.press_center(lay::DX_X, y(&s, 4), 0), vec![Fx::Dismiss(4)]);
        assert_eq!(s.press_center(60, y(&s, 3), 0), vec![], "no action: nothing");
        assert_eq!(s.press_center(60, y(&s, 2), 0), vec![Fx::Act(2)]);
        assert!(!s.center);
        s.open("bell");
        assert_eq!(s.press_center(lay::CLEAR.0, lay::CLEAR.1, 0), vec![Fx::Clear]);
        assert!(s.items.is_empty() && s.center);
    }

    #[test]
    fn a_card_press_acts_or_dismisses_and_the_next_one_comes() {
        let mut s = Shell::new(false);
        s.sync((1..=5).map(|k| item(k, "a", wire::P_ACT)).collect(), |_| DEFAULT, false, 0);
        assert_eq!(s.press_card(2, lay::BUTTON.0, lay::BUTTON.1, 1), vec![Fx::Act(2), Fx::Shown(4)]);
        assert_eq!(s.press_card(4, 5, 5, 1), vec![Fx::Shown(5)]);
        assert_eq!(s.press_card(99, 5, 5, 1), vec![]);
        assert_eq!(seqs(&s), vec![5, 3, 1]);
        let read = |q: u32| s.items.iter().any(|i| i.seq == q && i.read());
        assert!(read(2), "the post acted on is read");
        assert!(!read(4), "a dismissed card stays unread in the Center");
        assert_eq!(s.unread(), 4);
    }

    #[test]
    fn the_center_never_lists_past_its_edge() {
        let mut s = Shell::new(false);
        s.sync((1..=100).map(|k| item(k, "a", 0)).collect(), |_| DEFAULT, true, 0);
        s.open("bell");
        let last = *s.rows().last().unwrap();
        assert!(last.y + lay::ITEM_H <= lay::CENTER.1 - 4 && s.unread() > 0);
    }
}
