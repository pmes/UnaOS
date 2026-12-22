//! CHARTER: Kernel — kernel-by-ruling (the post journal: drivers, a fault handler and the bus post here with no heap and no lock held; the desktop program reads it)
//!
//! POSTBOX (SHELLPLAT "Elessar" S3, LEDGER SR10297): what the kernel keeps of a notification. Moved out of `notify.rs` (B418,
//! NOTIFYCENTER B622) and `toast.rs` (B395, REFUSALUI B468): the queue every producer posts into, the session's journal, the
//! action a post's button runs, and the glass-launch provenance `Program stopped` reads.
//!
//! - **Posting** is QUEUE-ONLY ([`post_full`], [`post_quiet`], [`post`], [`post_answer`], `crate::video::notify`): `try_lock`,
//!   no heap, no `wm` — a bus verb, a driver's hot-plug path and a fault handler may all call it. A contended or full queue
//!   counts a drop.
//! - **The journal** is the session's posts in memory, oldest first, each with its poster, words, time and READ flag. Its size
//!   comes from the heap free at first use, the `wincap` way (R90), and one poster holds at most a QUARTER of it: past its
//!   share a poster loses its own oldest READ post, then its own oldest, so a noisy app never pushes another's posts out.
//!   Wire: `[postbox] trimmed app=<a> n=<entries dropped so far, this boot>`, said at each power of two.
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// No action (a press dismisses).
pub const ACT_NONE: u8 = 0;
/// PANICSCREEN's `Show log` (`panicscreen::show_log`).
pub const ACT_SHOW_LOG: u8 = 1;
/// Open Quarry at the path in `arg` (a mounted volume).
pub const ACT_OPEN_DIR: u8 = 2;
/// A program's own action: `arg` = owner (8 bytes LE) + token (4 bytes LE) + button (1); answered on the dialog bus path.
pub const ACT_ANSWER: u8 = 3;
/// NOTIFYCENTER (B622): open the file at the path in `arg` in the image viewer (`facet::request_open`).
pub const ACT_OPEN_FILE: u8 = 4;
/// UNDOMOVE (B716): Quarry's undo of the journal entry whose seq is `arg` (8 bytes LE), `quarry::undo::from_toast`.
pub const ACT_UNDO: u8 = 5;

const AL: usize = 16;
const TL: usize = 32;
const LL: usize = 56;
const BL: usize = 12;
const XL: usize = 64;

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
    pub const EMPTY: Note = Note { app: [0; AL], al: 0, title: [0; TL], tl: 0, line: [0; LL], ll: 0, label: [0; BL], bl: 0, act: 0, arg: [0; XL], xl: 0, quiet: false, seq: 0, at: 0, read: false };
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
/// The queue: a TOAST-shaped post (no app given) carries an empty app until [`drain`] reads it from its title.
#[derive(Clone, Copy)]
pub struct Queue {
    q: [Note; IQ],
    n: usize,
}
static INQ: crate::sync::Mutex<Queue> = crate::sync::Mutex::new(Queue { q: [Note::EMPTY; IQ], n: 0 });
static DROPPED: AtomicU32 = AtomicU32::new(0);

fn enqueue(n: Note) -> bool {
    if let Some(mut g) = INQ.try_lock() {
        if g.n < IQ {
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

/// REFUSALUI (B468): a notice that carries the bus poster's default button: pressing it answers `owner` with
/// `INPUT_EV_DIALOG_ANSWER` (`token`, button `ix`).
pub fn post_answer(title: &[u8], body: &[u8], label: &[u8], owner: u64, token: u8, ix: u8) -> bool {
    enqueue(Note::make(b"", title, body, label, if label.is_empty() { ACT_NONE } else { ACT_ANSWER }, &answer_arg(owner, token, ix)))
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

/// Posts waiting (a fixture counts its own).
pub fn queued() -> usize {
    INQ.lock().n
}

/// Drop what waits (a fixture's own posts).
pub fn fixture_drain() {
    INQ.lock().n = 0;
}

/// A fixture sets the live queue aside; [`fixture_hold_restore`] puts it back.
pub fn fixture_hold() -> Queue {
    let mut g = INQ.lock();
    let was = *g;
    g.n = 0;
    was
}

pub fn fixture_hold_restore(q: Queue) {
    *INQ.lock() = q;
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
        n.read = false;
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

// ── what a post's button does ────────────────────────────────────────────────────────────────────────────

/// Run `n`'s action (no journal lock held: undo writes the disk, Quarry takes its model, both repaint).
pub fn run_action(n: &Note) {
    let what: &str = match n.act {
        #[cfg(all(target_arch = "x86_64", feature = "wc"))]
        ACT_SHOW_LOG => {
            super::panicscreen::show_log();
            "show-log"
        }
        ACT_OPEN_DIR => {
            #[cfg(feature = "quarry")]
            let ok = super::quarry::live::open_at(s(n.arg()));
            #[cfg(not(feature = "quarry"))]
            let ok = false;
            if ok { "quarry-opened" } else { "quarry-declined" }
        }
        ACT_ANSWER => answer_poster(n.arg()),
        #[cfg(feature = "quarry")]
        ACT_UNDO => super::quarry::undo::from_toast(n.arg()),
        ACT_OPEN_FILE => {
            // NOTIFYCENTER (B622): the viewer's click-safe latch (drained by its own service pass).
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
}

/// [`ACT_ANSWER`]'s `arg`: owner (8 LE) + token (4 LE) + button (1).
fn answer_arg(owner: u64, token: u8, ix: u8) -> [u8; 13] {
    let mut a = [0u8; 13];
    a[..8].copy_from_slice(&owner.to_le_bytes());
    a[8..12].copy_from_slice(&(token as u32).to_le_bytes());
    a[12] = ix;
    a
}

/// The card's button was pressed: the poster's answer goes down the dialog's own reply path.
fn answer_poster(arg: &[u8]) -> &'static str {
    let Some(o) = arg.get(..8).and_then(|b| <[u8; 8]>::try_from(b).ok()).filter(|_| arg.len() >= 13) else {
        return "answer-none(no-poster)";
    };
    super::dialog::toast_answer(u64::from_le_bytes(o), arg[8], arg[12]);
    "answered"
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
