//! CHARTER: Kernel — kernel-by-ruling (R82's exception, 2026-12-15: the post journal: drivers, a fault handler and the bus post here with no heap and no lock held; the desktop program reads it)
//!
//! POSTBOX (SHELLPLAT "Elessar" S3, LEDGER SR10297): what the kernel keeps of a notification. Out of the former `notify.rs` (B418,
//! NOTIFYCENTER B622) and `toast.rs` (B395, REFUSALUI B468), whose drawing and rules are ring 3's (`crates/user-elessar`): the queue every producer posts into, the session's journal, the
//! action a post's button runs, and the glass-launch provenance `Program stopped` reads.
//!
//! - **Posting** is QUEUE-ONLY ([`post_full`], [`post_quiet`], [`post`], [`post_program`]): `try_lock`,
//!   no heap, no `wm` — a bus verb, a driver's hot-plug path and a fault handler may all call it. A contended or full queue
//!   counts a drop.
//! - **The journal** is the session's posts in memory, oldest first, each with its poster, words, time and READ flag. Its size
//!   comes from the heap free at first use, the `wincap` way (R90), and one poster holds at most a QUARTER of it: past its
//!   share a poster loses its own oldest READ post, then its own oldest, so a noisy app never pushes another's posts out.
//!   Wire: `[postbox] trimmed app=<a> n=<entries dropped so far, this boot>`, said at each power of two.
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering};

use notice_core::wire;

/// No action (a press dismisses).
pub const ACT_NONE: u8 = 0;
/// PANICSCREEN's `Show log` (`panicscreen::show_log`).
pub const ACT_SHOW_LOG: u8 = 1;
/// Open Quarry at the path in `arg` (a mounted volume).
pub const ACT_OPEN_DIR: u8 = 2;
/// A program's own action: `arg` is [`answer_arg`]'s; answered on the dialog bus path, to the program that asked or to nobody.
pub const ACT_ANSWER: u8 = 3;
/// NOTIFYCENTER (B622): open the file at the path in `arg` in the image viewer (`facet::request_open`).
pub const ACT_OPEN_FILE: u8 = 4;
/// UNDOMOVE (B716): Quarry's undo of the journal entry whose seq is `arg` (8 bytes LE), `quarry::undo::from_toast`.
pub const ACT_UNDO: u8 = 5;
/// MEMCARD (SR10809): end the Linux run whose number is `arg` (8 bytes LE), `linuxabi::memcard::stop`.
pub const ACT_STOP_LINUX: u8 = 6;

const AL: usize = 16;
const TL: usize = 32;
const LL: usize = 56;
const BL: usize = 12;
const XL: usize = 64;
/// PATHAUTH3 (SR10269): `pathauth_core::notice_fits` checks its notices against these; a post keeps each one whole.
const _: () = assert!(TL >= pathauth_core::NOTICE_TITLE && LL >= pathauth_core::TOAST_LINE);

#[derive(Clone, Copy)]
pub struct Note {
    app: [u8; AL],
    al: u8,
    title: [u8; TL],
    tl: u8,
    line: [u8; LL],
    ll: u8,
    label: [u8; BL],
    bl: u8,
    pub act: u8,
    arg: [u8; XL],
    xl: u8,
    /// Center only: the event already has its own surface on the glass (a dialog).
    pub quiet: bool,
    pub seq: u32,
    pub at: u64,
    /// NOTIFYCENTER (B622): seen in the open Center (a card's timeout never sets it).
    pub read: bool,
    /// A card showed it (a program started again does not show it twice).
    pub shown: bool,
    /// Whose it is ([`WHO`] when it was posted); 0 = the machine's, posted with nobody logged in.
    who: u32,
    /// A running program posted it.
    program: bool,
}

fn put(dst: &mut [u8], src: &[u8]) -> u8 {
    let mut n = 0;
    for &b in src.iter().take_while(|&&b| b != b'\n').take(dst.len()) {
        dst[n] = if (0x20..0x7f).contains(&b) { b } else { b'?' };
        n += 1;
    }
    n as u8
}

impl Note {
    pub const EMPTY: Note = Note { app: [0; AL], al: 0, title: [0; TL], tl: 0, line: [0; LL], ll: 0, label: [0; BL], bl: 0, act: 0, arg: [0; XL], xl: 0, quiet: false, seq: 0, at: 0, read: false, shown: false, who: 0, program: false };
    fn make(app: &[u8], title: &[u8], line: &[u8], label: &[u8], act: u8, arg: &[u8]) -> Note {
        let mut n = Note::EMPTY;
        n.set_app(app);
        n.tl = put(&mut n.title, title);
        n.ll = put(&mut n.line, line);
        if act != ACT_NONE {
            n.bl = put(&mut n.label, label);
            n.act = act;
            let k = arg.len().min(XL);
            n.arg[..k].copy_from_slice(&arg[..k]);
            n.xl = k as u8;
        }
        n
    }
    fn set_app(&mut self, app: &[u8]) {
        self.al = put(&mut self.app, app);
        self.app[..self.al as usize].make_ascii_lowercase();
    }
    pub fn app(&self) -> &[u8] { &self.app[..self.al as usize] }
    pub fn title(&self) -> &[u8] { &self.title[..self.tl as usize] }
    pub fn line(&self) -> &[u8] { &self.line[..self.ll as usize] }
    pub fn label(&self) -> &[u8] { &self.label[..self.bl as usize] }
    pub fn arg(&self) -> &[u8] { &self.arg[..self.xl as usize] }
    pub fn has_button(&self) -> bool { self.act != ACT_NONE && self.bl > 0 }
}

/// A posted word for the wire (every byte is printable ASCII already).
pub fn s(b: &[u8]) -> &str {
    core::str::from_utf8(b).unwrap_or("?")
}

// ── the inbound queue (post side: try_lock, no heap) ─────────────────────────────────────────────────────

/// Posts waiting for the service pass (the two queues this replaces held 8 and 4).
pub const IQ: usize = 12;
/// The last places are the kernel's: running programs together fill the queue only this far, so "Disk full" always gets in.
pub const IQ_PROGRAMS: usize = IQ - 4;
/// One program's posts: this many at once, then one more every [`REFILL_MS`].
pub const BURST: u8 = 4;
const REFILL_MS: u64 = 2000;
/// Programs counted at once (the one quiet longest makes room; [`IQ_PROGRAMS`] holds whatever their number).
const POSTERS: usize = 16;
#[derive(Clone, Copy)]
struct Poster {
    owner: u64,
    tenancy: u64,
    left: u8,
    /// When `left` was last counted.
    at: u64,
}
static RATE: crate::sync::Mutex<[Poster; POSTERS]> = crate::sync::Mutex::new([Poster { owner: 0, tenancy: 0, left: BURST, at: 0 }; POSTERS]);

/// May the program at `owner` post one more now?
fn admit(owner: u64) -> bool {
    let (now, tenancy) = (crate::arch::ms(), tenancy(owner));
    let Some(mut g) = RATE.try_lock() else { return false };
    let k = g.iter().position(|p| p.at != 0 && p.owner == owner && p.tenancy == tenancy).unwrap_or_else(|| {
        let k = (0..POSTERS).min_by_key(|&k| g[k].at).unwrap_or(0);
        g[k] = Poster { owner, tenancy, left: BURST, at: now.max(1) };
        k
    });
    let p = &mut g[k];
    let back = now.saturating_sub(p.at) / REFILL_MS;
    if back > 0 {
        p.left = (p.left as u64 + back).min(BURST as u64) as u8;
        p.at = now;
    }
    p.left > 0 && {
        p.left -= 1;
        true
    }
}
/// The queue: a TOAST-shaped post (no app given) carries an empty app until [`drain`] reads it from its title.
#[derive(Clone, Copy)]
pub struct Queue {
    q: [Note; IQ],
    n: usize,
}
static INQ: crate::sync::Mutex<Queue> = crate::sync::Mutex::new(Queue { q: [Note::EMPTY; IQ], n: 0 });
static DROPPED: AtomicU32 = AtomicU32::new(0);

/// The person whose session it is, as [`session_open`] was told; 0 = nobody.
static WHO: AtomicU32 = AtomicU32::new(0);

/// Whose session it is, for a post made later than it was asked for: the asker takes it now and posts with [`post_for`].
pub fn person() -> u32 {
    WHO.load(Ordering::Acquire)
}

fn enqueue(mut n: Note) -> bool {
    n.who = person();
    requeue(n)
}
fn requeue(n: Note) -> bool {
    if let Some(mut g) = INQ.try_lock() {
        if g.n < if n.program { IQ_PROGRAMS } else { IQ } {
            let i = g.n;
            g.q[i] = n;
            g.n += 1;
            return true;
        }
    }
    DROPPED.fetch_add(1, Ordering::Relaxed);
    false
}

/// Posts refused this boot (the queue was contended or full).
pub fn dropped() -> u32 {
    DROPPED.load(Ordering::Relaxed)
}

/// Post a notification (QUEUE ONLY). `app` names the icon (an APPRES key; unknown → the generic icon), `label` +
/// `act` + `arg` the optional action button ([`ACT_NONE`] = none). `false` when contended or full (counted).
pub fn post_full(app: &[u8], title: &[u8], line: &[u8], label: &[u8], act: u8, arg: &[u8]) -> bool {
    enqueue(Note::make(if app.is_empty() { b"system" } else { app }, title, line, label, act, arg))
}

/// [`post_full`] for work that outlives the press: `who` is [`person`] as it was when it was asked for. When that person has
/// left, nobody else is shown it. An empty `app` is read from the title, as [`post`]'s is.
pub fn post_for(who: u32, app: &[u8], title: &[u8], line: &[u8], label: &[u8], act: u8, arg: &[u8]) -> bool {
    let mut n = Note::make(app, title, line, label, act, arg);
    n.who = who;
    requeue(n)
}

/// Post into the Center only (no card): the event already has its own surface on the glass (a dialog).
pub fn post_quiet(app: &[u8], title: &[u8], line: &[u8], label: &[u8], act: u8, arg: &[u8]) -> bool {
    let mut n = Note::make(if app.is_empty() { b"system" } else { app }, title, line, label, act, arg);
    n.quiet = true;
    enqueue(n)
}

/// A one-line notice (B395's toast): the app is read from the title at the service pass; the body's first line is shown.
pub fn post(title: &[u8], body: &[u8]) -> bool {
    enqueue(Note::make(b"", title, body, b"", ACT_NONE, b""))
}

/// The running program at `owner` posts; `title` is the name the kernel knows it by. `false` = it posts too fast, or the
/// programs' places are taken. With a button (REFUSALUI B468: label, token, index) a press answers it with
/// `INPUT_EV_DIALOG_ANSWER`. It is filed under its own name, never under `system`: that share is the kernel's.
pub fn post_program(owner: u64, title: &[u8], body: &[u8], button: Option<(&[u8], u8, u8)>) -> bool {
    if !admit(owner) {
        DROPPED.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    let word = |c: &&u8| c.is_ascii_alphanumeric() || **c == b'_' || **c == b'-';
    let own: Vec<u8> = title.iter().take_while(word).take(AL).map(|c| c.to_ascii_lowercase()).collect();
    let app = match crate::fs::appres::key_of_title(title) {
        Some(k) => k.into_bytes(),
        None if own.is_empty() || own == b"system" => b"program".to_vec(),
        None => own,
    };
    let mut n = match button.filter(|b| !b.0.is_empty()) {
        Some((label, token, ix)) => Note::make(&app, title, body, label, ACT_ANSWER, &answer_arg(owner, tenancy(owner), token, ix)),
        None => Note::make(&app, title, body, b"", ACT_NONE, b""),
    };
    n.program = true;
    enqueue(n)
}

/// Which program `owner` (a compositor owner key) is now: its slot's generation, which no later program in that slot has
/// (the one a dialog is stamped with, `dialog::gen_of`).
pub fn tenancy(owner: u64) -> u64 {
    super::dialog::gen_of(owner)
}

/// DISKFULL (rmbp-ledger B699, BP-storage-18): the full-volume toast — `Disk full: <volume> - <n> MB free` (ASCII: a card
/// carries printable ASCII only, so the sheet's dash is `-`) with an `Open Trash` action that opens Quarry at `trash`.
/// QUEUE ONLY like every post; the once-a-minute floor is the caller's (`fs::unafs::diskfull::after_hold`).
pub fn disk_full(vol: &str, free_mb: u64, trash: &str) -> bool {
    let title = alloc::format!("Disk full: {} - {} MB free", vol, free_mb);
    post_full(b"system", title.as_bytes(), b"Empty the Trash or delete files to make room.", b"Open Trash", ACT_OPEN_DIR, trash.as_bytes())
}

/// The service pass takes what was posted, oldest first, each with its app filled in.
pub fn drain() -> Vec<Note> {
    if HELD.load(Ordering::Acquire) != 0 {
        return Vec::new(); // a fixture's posts: its own to read
    }
    #[cfg(feature = "witness")]
    if let Some(aside) = STRAYS.lock().as_mut() {
        let (own, stray) = take_queue().into_iter().partition(|n| n.app().starts_with(b"el"));
        let mut stray: Vec<Note> = stray;
        aside.append(&mut stray);
        return own;
    }
    take_queue()
}

/// While `tests elessar` runs, what the machine itself posts ("Network connected") waits here: the legs count cards and tones.
#[cfg(feature = "witness")]
static STRAYS: crate::sync::Mutex<Option<Vec<Note>>> = crate::sync::Mutex::new(None);
#[cfg(feature = "witness")]
pub fn strays(hold: bool) {
    let was = core::mem::replace(&mut *STRAYS.lock(), hold.then(Vec::new));
    was.into_iter().flatten().for_each(|n| {
        let _ = requeue(n);
    });
}

fn take_queue() -> Vec<Note> {
    let mut v: Vec<Note> = {
        let Some(mut g) = INQ.try_lock() else { return Vec::new() };
        let n = core::mem::take(&mut g.n);
        if n == 0 {
            return Vec::new();
        }
        g.q[..n].to_vec()
    };
    for n in v.iter_mut().filter(|n| n.al == 0) {
        let app = crate::fs::appres::key_of_title(n.title()).unwrap_or_else(|| String::from("system"));
        n.set_app(app.as_bytes());
    }
    v
}

/// A fixture's stale answer: `n` as if the program that posted it had ended and another had its slot.
#[cfg(feature = "witness")]
pub fn fixture_other_tenant(n: &mut Note) {
    n.arg[8] ^= 1;
}

/// Whose the post `title` is that waits, in the queue or aside.
#[cfg(feature = "witness")]
pub fn waiting_for(title: &[u8]) -> Option<u32> {
    let find = |v: &[Note]| v.iter().find(|n| n.title() == title).map(|n| n.who);
    let q = {
        let g = INQ.lock();
        find(&g.q[..g.n])
    };
    q.or_else(|| STRAYS.lock().as_ref().and_then(|v| find(v)))
}

/// A fixture's post of `who`, filed as if it had crossed the end of their session.
#[cfg(feature = "witness")]
pub fn fixture_crossed(who: u32, app: &[u8], title: &[u8]) {
    let mut n = Note::make(app, title, b"another person's", b"", ACT_NONE, b"");
    n.who = who;
    journal().file(n, 0);
}

/// Posts waiting (a fixture counts its own).
pub fn queued() -> usize {
    INQ.lock().n
}

/// Drop what waits (a fixture's own posts).
pub fn fixture_drain() {
    INQ.lock().n = 0;
}

/// Fixtures holding the queue.
static HELD: AtomicU32 = AtomicU32::new(0);

/// A fixture sets the live queue aside (the service leaves it alone meanwhile); [`fixture_hold_restore`] puts it back.
pub fn fixture_hold() -> Queue {
    HELD.fetch_add(1, Ordering::AcqRel);
    let mut g = INQ.lock();
    let was = *g;
    g.n = 0;
    was
}

pub fn fixture_hold_restore(q: Queue) {
    *INQ.lock() = q;
    HELD.fetch_sub(1, Ordering::AcqRel);
}

/// What a fixture posted while it holds the queue.
pub fn fixture_take() -> Vec<Note> {
    take_queue()
}

// ── the journal ──────────────────────────────────────────────────────────────────────────────────────────

pub struct Journal {
    /// Oldest first.
    pub v: Vec<Note>,
    seq: u32,
    /// Entries at most (0 = not derived yet).
    cap: usize,
}
static JOURNAL: crate::sync::Mutex<Journal> = crate::sync::Mutex::new(Journal { v: Vec::new(), seq: 0, cap: 0 });
static TRIMMED: AtomicUsize = AtomicUsize::new(0);

/// The share of the heap free at first use that the journal may take.
const HEAP_SHARE: usize = 256;

pub fn journal() -> crate::sync::MutexGuard<'static, Journal> {
    JOURNAL.lock()
}

impl Journal {
    /// One poster's share: a quarter.
    pub fn share(&self) -> usize {
        (self.cap / 4).max(1)
    }

    /// File `n` (its seq and time set here); returns the filed copy.
    pub fn file(&mut self, mut n: Note, now: u64) -> Note {
        if self.cap == 0 {
            self.cap = (crate::allocator::heap_census(4096).free / HEAP_SHARE / core::mem::size_of::<Note>()).max(16);
        }
        self.seq = self.seq.wrapping_add(1).max(1);
        n.seq = self.seq;
        n.at = now;
        (n.read, n.shown) = (false, false);
        if self.count(n.app()) >= self.share() {
            self.trim(n);
        } else if self.v.len() >= self.cap {
            // Every poster is inside its share and the journal is full: the largest one gives way.
            if let Some(big) = self.v.iter().copied().max_by_key(|m| self.count(m.app())) {
                self.trim(big);
            }
        }
        if self.v.try_reserve(1).is_ok() {
            self.v.push(n);
        } else {
            DROPPED.fetch_add(1, Ordering::Relaxed);
        }
        n
    }

    fn count(&self, app: &[u8]) -> usize {
        self.v.iter().filter(|m| m.app() == app).count()
    }

    /// Drop one of `of`'s poster's own posts: its oldest read one, else its oldest.
    fn trim(&mut self, of: Note) {
        let mine = |m: &Note| m.app() == of.app();
        let Some(k) = self.v.iter().position(|m| mine(m) && m.read).or_else(|| self.v.iter().position(mine)) else { return };
        self.v.remove(k);
        let n = TRIMMED.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_power_of_two() {
            serial_println!("[postbox] trimmed app={} n={}", s(of.app()), n);
        }
    }

    pub fn unread(&self) -> usize {
        self.v.iter().filter(|n| !n.read).count()
    }
}

/// A fixture's journal: empty, `cap` entries at most; [`journal_restore`] puts the live one back.
pub fn journal_hold(cap: usize) -> Journal {
    let mut g = JOURNAL.lock();
    let seq = g.seq;
    core::mem::replace(&mut *g, Journal { v: Vec::new(), seq, cap })
}

pub fn journal_restore(j: Journal) {
    let mut g = JOURNAL.lock();
    let seq = g.seq; // seqs never repeat in a boot: a press on a fixture's row can name no live post
    *g = j;
    g.seq = seq;
}

// ── whose posts they are ─────────────────────────────────────────────────────────────────────────────────
//
// BP-security-19: a post is the person's it was made for. Log Out empties the journal, the queue and the owed action; what is
// posted while the session closes stays the leaver's; the next session keeps only its own person's and the machine's posts
// ("Previous session stopped" has nobody to belong to), and those become that person's.

/// `who`'s session opened (`users::session_key`; 0 = a fixture's session, nobody).
pub fn session_open(who: u32) {
    WHO.store(who, Ordering::Release);
    forget_all_but(Some(who));
}
/// The session closes: nothing of it is kept, shown or run. [`WHO`] stays the leaver until [`session_closed`].
pub fn session_end() {
    forget_all_but(None);
}
/// The session's programs are ended. What the person pressed for and no service pass has done yet is dropped with them; from
/// here on a post is the machine's, but for [`post_for`]'s.
pub fn session_closed() {
    #[cfg(feature = "facet")]
    super::facet::session_end();
    #[cfg(feature = "login")]
    crate::fs::users::prompt_session_end();
    super::textedit::session_end();
    super::fileview::session_end();
    super::settings::session_end();
    #[cfg(feature = "quarry")]
    super::quarry::live::session_end();
    #[cfg(all(target_arch = "x86_64", feature = "instgui"))]
    super::instgui::session_end();
    super::dock::session_end();
    super::prtscr::disarm();
    super::dialog::session_end();
    let _ = crate::fs::apptrust::take_pending(); // "Open" answered, not opened yet
    WHO.store(0, Ordering::Release);
    super::dialog::session_end(); // a kept alert that a service pass put back in between is the leaver's glass too
    super::powerui::session_end();
}

fn forget_all_but(who: Option<u32>) {
    ACT_OWED.store(0, Ordering::Release);
    BELL.store(0, Ordering::Release);
    ALERT_OWED.store(false, Ordering::Release);
    super::wm::layers::press_forget();
    let keep = |n: &mut Note| match who {
        Some(w) if n.who == 0 || n.who == w => {
            n.who = w;
            true
        }
        _ => false,
    };
    let mut j = journal();
    let n0 = j.v.len();
    j.v.retain_mut(keep);
    let gone = n0 - j.v.len();
    drop(j);
    let mut q = INQ.lock();
    let mut k = 0;
    for i in 0..q.n {
        let mut n = q.q[i];
        if keep(&mut n) {
            q.q[k] = n;
            k += 1;
        }
    }
    let waiting = core::mem::replace(&mut q.n, k) - k;
    drop(q);
    if gone + waiting > 0 {
        serial_println!("[postbox] forgotten posts={} waiting={} reason={}", gone, waiting, if who.is_some() { "another-person" } else { "logout" });
    }
}

// ── the desktop program's side (S6): what it is told, what it reads, what it reports ─────────────────────
//
// The program decides (rules, Do Not Disturb, the sound, what is a card) and draws; the journal, the bell's press and a
// post's action are the kernel's. Presses and alerts are latched here from their routers (atomics only) and sent by
// [`service`]. With no program running the badge reads 0 and a bell press is dropped with a line; posts are kept.
// Wire: `[postbox] filed seq=<n> app=<a> title=<t>`, `[postbox] tone -> requested|busy|nopath`, `[notify] bell press …`.

/// The program's own report (`BADGE`): what the bell's badge shows, and whether the Center is open.
static UNREAD: AtomicU32 = AtomicU32::new(0);
static CENTER_OPEN: AtomicBool = AtomicBool::new(false);
static BAR_STALE: AtomicBool = AtomicBool::new(false);
/// The latest bell event owed to the program (`wire::BELL_*`, 0 = none), and the last one latched (a fixture reads it).
static BELL: AtomicU8 = AtomicU8::new(0);
static BELL_LAST: AtomicU8 = AtomicU8::new(0);
static ALERT_OWED: AtomicBool = AtomicBool::new(false);
/// The post whose action a press asked for.
static ACT_OWED: AtomicU32 = AtomicU32::new(0);

/// The unread count the bell's badge shows (lock-free: the bar's painter reads it).
pub fn unread() -> u32 {
    UNREAD.load(Ordering::Relaxed)
}
/// The Center is open (the bell draws lit).
pub fn center_open() -> bool {
    CENTER_OPEN.load(Ordering::Relaxed)
}
/// The bar's signature term: the badge and the Center's open state.
pub fn bar_sig() -> u64 {
    unread() as u64 | (center_open() as u64) << 32
}
/// `BADGE`, and 0 / closed when the program ends.
pub fn badge(n: u32, open: bool) {
    if UNREAD.swap(n, Ordering::AcqRel) != n || CENTER_OPEN.swap(open, Ordering::AcqRel) != open {
        BAR_STALE.store(true, Ordering::Release);
    }
    CENTER_OPEN.store(open, Ordering::Release);
}

fn bell(what: u8) {
    BELL_LAST.store(what, Ordering::Relaxed);
    BELL.store(what, Ordering::Release);
}
/// The last bell event latched (a fixture).
pub fn bell_last() -> u8 {
    BELL_LAST.load(Ordering::Relaxed)
}
/// SOFTY3 (B651): the calendar flyout opens the Center with itself and closes it with itself.
pub fn request_center(open: bool) {
    bell(if open { wire::BELL_OPEN } else { wire::BELL_CLOCK_CLOSED });
}
/// A dialog (an alert) went up: the program decides whether it sounds. Any context.
pub fn alert() {
    ALERT_OWED.store(true, Ordering::Release);
}

pub use super::wm::layers::BarSpot;
pub fn bar_spot(x: i32, y: i32) -> BarSpot {
    let Some((pw, ph)) = panel().filter(|_| x >= 0 && y >= 0) else { return BarSpot::None };
    let (px, py) = (x as usize, y as usize);
    if super::menubar::bell_box_abs(pw, ph).is_some_and(|b| px >= b.0 && px < b.0 + b.2 && py >= b.1 && py < b.1 + b.3) {
        return BarSpot::Bell;
    }
    super::statusmenu::item_at(pw, ph, px, py).map_or(BarSpot::None, |i| BarSpot::Item(super::status::item_name(i)))
}

/// `strip::press_route`'s arm, ahead of the menus and behind the program's own layers: a press on the bell. Atomics only.
pub fn bell_press_at(x: i32, y: i32) -> bool {
    use super::{menubar, status, statusmenu};
    let Some((pw, ph)) = panel().filter(|_| x >= 0 && y >= 0) else { return false };
    let (px, py) = (x as usize, y as usize);
    if let Some(b) = menubar::bell_box_abs(pw, ph) {
        let near = |lo: usize, hi: usize| py >= b.1 && py < b.1 + b.3 && px >= lo && px < hi;
        let on = near(b.0, b.0 + b.2);
        if on || near(b.0.saturating_sub(b.2), b.0 + 2 * b.2) {
            let what = if !on { "miss" } else if center_open() { "center-close" } else { "center-open" };
            serial_println!("[notify] bell press at=({},{}) box=({},{},{},{}) -> {}", px, py, b.0, b.1, b.2, b.3, what);
        }
        if on {
            // SMALLFIX4: a status menu that is down closes first — one press switches
            let i = statusmenu::open_item();
            if i != status::ITEM_NONE {
                super::crystal::dismiss_for_switch();
                serial_println!("[notify] switch from={} to=center", status::item_name(i));
            }
            bell(wire::BELL_TOGGLE);
            return true;
        }
    }
    false
}

/// One pass (`deskprog::service`): file what was posted, tell the program, run the action a press asked for.
pub fn service() {
    let wake = |kind: u8, p: &[u8]| super::deskprog::event(kind, p);
    for n in drain() {
        let n = {
            let mut j = journal();
            if n.who != WHO.load(Ordering::Acquire) {
                continue; // taken from the queue before the session changed: not this person's
            }
            j.file(n, crate::arch::ms())
        };
        serial_println!("[postbox] filed seq={} app={} title={}", n.seq, s(n.app()), s(n.title()));
        let _ = wake(una_abi::SHELL_EV_POST, &n.seq.to_le_bytes());
    }
    let b = BELL.swap(0, Ordering::AcqRel);
    if b != 0 && !wake(una_abi::SHELL_EV_BELL, &[b]) {
        serial_println!("[notify] bell press dropped (no desktop program took it)");
    }
    if ALERT_OWED.swap(false, Ordering::AcqRel) && !wake(una_abi::SHELL_EV_ALERT, &[]) && super::notifypane::stored_sound() {
        tone(); // nobody to ask: an alert is not silent because the desktop program is
    }
    let seq = ACT_OWED.swap(0, Ordering::AcqRel);
    if seq != 0 {
        let n = journal().v.iter().find(|n| n.seq == seq).copied();
        if let Some(n) = n.filter(|n| n.who == WHO.load(Ordering::Acquire)) {
            let _ = run_action(&n);
        }
    }
    if BAR_STALE.swap(false, Ordering::AcqRel) {
        super::wm::composite(); // the badge is bar chrome
    }
}

/// `POST_LIST`: the journal's posts after `after`, oldest first, as many as `cap` bytes hold.
pub fn list(after: u32, cap: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for n in journal().v.iter().filter(|n| n.seq > after) {
        let bit = |on: bool, b: u8| if on { b } else { 0 };
        let flags = bit(n.read, wire::P_READ) | bit(n.quiet, wire::P_QUIET) | bit(n.shown, wire::P_SHOWN) | bit(n.act != ACT_NONE, wire::P_ACT);
        let p = wire::Post { seq: n.seq, at: n.at, flags, app: n.app(), title: n.title(), line: n.line(), label: n.label() };
        if !wire::post_put(&mut out, cap, &p) {
            break;
        }
    }
    out
}

/// `POST_LIST`'s picture form: post `seq`'s poster's icon, `side` square; empty = no such post or no icon now.
pub fn icon(seq: u32, side: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let Some(n) = journal().v.iter().find(|n| n.seq == seq).copied() else { return out };
    crate::fs::appres::key_icon(side, s(n.app()), |argb| {
        if out.is_empty() && out.try_reserve(argb.len() * 4).is_ok() {
            argb.iter().for_each(|p| out.extend_from_slice(&p.to_le_bytes()));
        }
    });
    out
}

/// `POST_READ`: what the person saw or took away. `false` = no such post or no such `how`.
pub fn mark(seq: u32, how: u64) -> bool {
    let mut j = journal();
    if how == wire::HOW_CLEAR {
        serial_println!("[notify] clear n={}", j.v.len());
        j.v.clear();
        return true;
    }
    let Some(k) = j.v.iter().position(|n| n.seq == seq) else { return false };
    match how {
        wire::HOW_READ => j.v[k].read = true,
        wire::HOW_SHOWN => j.v[k].shown = true,
        wire::HOW_DISMISS => {
            j.v.remove(k);
        }
        _ => return false,
    }
    true
}

/// `POST_ACT`: the post's own stored action, run by [`service`] (undo writes the disk, Quarry repaints).
pub fn act(seq: u32) -> bool {
    let mut j = journal();
    let Some(n) = j.v.iter_mut().find(|n| n.seq == seq && n.act != ACT_NONE) else { return false };
    n.read = true;
    ACT_OWED.store(seq, Ordering::Release);
    true
}

/// `TONE`: the alert sound, mixed over what plays; refused only while one sounds.
pub fn tone() {
    #[cfg(all(target_arch = "x86_64", feature = "hda-tone"))]
    let r = crate::drivers::hda::play::request_alert().err().unwrap_or("requested");
    #[cfg(not(all(target_arch = "x86_64", feature = "hda-tone")))]
    let r = "nopath";
    TONES.fetch_add(1, Ordering::Relaxed);
    serial_println!("[postbox] tone -> {}", r);
}
static TONES: AtomicU32 = AtomicU32::new(0);
/// Tones asked for this boot.
pub fn tones() -> u32 {
    TONES.load(Ordering::Relaxed)
}

fn panel() -> Option<(usize, usize)> {
    let fb = *super::WRITER.lock();
    fb.is_ready().then(|| (fb.info().width, fb.info().height))
}

// The program sets its text from the line (`lay::text_px_x100`): the cell that arithmetic counts in is the kernel's font's.
const _: () = assert!(super::font::CELL_H == notice_core::lay::CELL_H);

/// The minute of the local day; `u32::MAX` = no clock is set.
pub fn local_min() -> u32 {
    crate::clock::try_unix_now().map_or(u32::MAX, |u| (crate::clock::locale::current().local(u).0 / 60 % 1440) as u32)
}

/// `DISPLAY_GET`: the panel, the scale, the look, the text line, and where the kernel's bar, taskbar and calendar stand.
pub fn display() -> wire::Display {
    use super::{metrics, softy, text, theme, wm};
    let Some((pw, ph)) = panel() else { return wire::Display::default() };
    let (s2, line) = (metrics::s2().max(1), text::grid_cell().1);
    let (bottom, cal) = if super::look::is_softy() {
        let open = softy::startmenu::open_kind() == 2;
        (softy::taskbar::top(pw, ph), softy::startmenu::rect().filter(|_| open).map_or(u32::MAX, |r| r.0 as u32))
    } else {
        (ph, u32::MAX)
    };
    let locale = crate::clock::locale::current();
    let local_min = local_min();
    let bit = |on: bool, b: u32| if on { b } else { 0 };
    let look = bit(theme::is_dark(), wire::LOOK_DARK) | bit(theme::contrast(), wire::LOOK_CONTRAST) | bit(super::look::is_softy(), wire::LOOK_SOFTY)
        | bit(locale.h24(), wire::LOOK_H24) | (theme::accent_index() as u32) << 8 | (theme::highlight_index() as u32) << 16;
    wire::Display {
        panel_w: pw as u32, panel_h: ph as u32, scale_x100: s2 as u32 * 50, ppi: super::dpi::face_ppi() as u32, ui_line: line as u32,
        work_top: wm::TITLE_H() as u32, work_bottom: bottom as u32, cal_x: cal, look, local_min,
    }
}

/// The record changed since the last look (the clock aside): the program is told.
pub fn display_service() {
    static LAST: crate::sync::Mutex<Option<wire::Display>> = crate::sync::Mutex::new(None);
    let d = wire::Display { local_min: 0, ..display() };
    let moved = core::mem::replace(&mut *LAST.lock(), Some(d)).is_some_and(|was| was != d);
    if moved {
        let _ = super::deskprog::event(una_abi::SHELL_EV_DISPLAY, &[]);
    }
}

// ── what a post's button does ────────────────────────────────────────────────────────────────────────────

/// [`ACT_STOP_LINUX`]: `arg` = the run's number.
#[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
pub fn run_stop_linux(arg: &[u8]) -> &'static str {
    crate::arch::linuxabi::memcard::stop(arg.try_into().map_or(0, u64::from_le_bytes))
}

/// Run `n`'s action (no journal lock held: undo writes the disk, Quarry takes its model, both repaint).
pub fn run_action(n: &Note) -> &'static str {
    let what: &'static str = match n.act {
        #[cfg(all(target_arch = "x86_64", feature = "wc"))]
        ACT_SHOW_LOG => {
            super::panicscreen::show_log();
            "show-log"
        }
        ACT_OPEN_DIR => {
            // As the person: a folder that is not theirs to read is not shown to them because the kernel could read it.
            let theirs = crate::fs::pathauth::Actor::person().is_ok_and(|a| a.stat(s(n.arg())).is_ok());
            #[cfg(feature = "quarry")]
            let ok = theirs && super::quarry::live::open_at(s(n.arg()));
            #[cfg(not(feature = "quarry"))]
            let ok = false;
            if ok { "quarry-opened" } else if theirs { "quarry-declined" } else { "refused(not this person's to read)" }
        }
        ACT_ANSWER => answer_poster(n.arg()),
        #[cfg(all(target_arch = "x86_64", feature = "linuxabi"))]
        ACT_STOP_LINUX => run_stop_linux(n.arg()),
        #[cfg(feature = "quarry")]
        ACT_UNDO => super::quarry::undo::from_toast(n.arg()),
        ACT_OPEN_FILE => {
            // NOTIFYCENTER (B622): the viewer's click-safe latch (drained by its own service pass); it opens as the person (`pathauth::Actor`).
            #[cfg(feature = "facet")]
            {
                super::facet::request_open(s(n.arg()));
                "viewer-requested"
            }
            #[cfg(not(feature = "facet"))]
            {
                "viewer-absent"
            }
        }
        _ => "none",
    };
    serial_println!("[notify] action {} app={} title={} -> {}", s(n.label()), s(n.app()), s(n.title()), what);
    what
}

/// [`ACT_ANSWER`]'s `arg`: owner (8 LE) + its [`tenancy`] (8 LE) + token (1) + button (1).
fn answer_arg(owner: u64, tenancy: u64, token: u8, ix: u8) -> [u8; 18] {
    let mut a = [0u8; 18];
    a[..8].copy_from_slice(&owner.to_le_bytes());
    a[8..16].copy_from_slice(&tenancy.to_le_bytes());
    (a[16], a[17]) = (token, ix);
    a
}

/// The card's button was pressed: the poster's answer goes down the dialog's own reply path.
fn answer_poster(arg: &[u8]) -> &'static str {
    let Some(a) = arg.first_chunk::<18>() else { return "answer-none(no-poster)" };
    let at = |k: usize| u64::from_le_bytes(core::array::from_fn(|i| a[k + i]));
    if super::dialog::toast_answer(at(0), at(8), a[16], a[17]) { "answered" } else { "answer-none(the program that asked has ended)" }
}

// ── glass-launch provenance (`Program stopped` is a dialog only for a program launched from the glass) ──
//
// DIALOG2 (B404): the provenance is EXPLICIT (`crate::origin`, stamped per slot at the spawn).

/// The faulting (current) task's slot was launched from the glass. Atomics only (the fault path).
pub fn current_is_glass() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        if let Some(s) = crate::arch::memory::current_slot() {
            return crate::origin::of_slot(s) == Some(crate::origin::Origin::Glass);
        }
    }
    false
}
