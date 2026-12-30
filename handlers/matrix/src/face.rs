// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core. BROWSER-CARD-WINDOW (LEDGER SR1829; Peter, R140: the usage screen "should integrate with
//! the file browser and be fully interactive"): the file window on the host's bus. What it shows and what every key and
//! click does is usage_core's ONE [`Window`]; this file is the platform arm: the disk by the Finder, a folder's sizes by
//! the browser's walk ([`Sizes`]), the pictures by the process's thumbnail service, the words by text_host, a Surface's
//! messages in and its blits out (R108's pane: a surface, an input stream, a resize). `vessels/matrix-view` is its window.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use bandy::state::{FsOutcome, FsVerb};
use bandy::{FacetCommand, MOD_CONTROL, MOD_SHIFT, MOD_SUPER, MatrixEvent, Origin, SMessage, TabulaCommand};
use thumb_core::Identity;
use text_host::line::{Line, PixelOrder, Resolved, TextStyle};
use usage_core::browse::{Known, Mode, Row, View, visible};
use usage_core::card::{Ask, Opener, Preview, Previews, opener_of};
use usage_core::face::{Effect, Input, Key, Mods, Text};
use usage_core::fresh::{Changed, Changes};
use usage_core::model::{Config, Usage};
use usage_core::name::Hands;
use usage_core::trash::Bin;
use usage_core::window::{Files, Found, NotFound, Opened, Window};
use usage_core::{Facts, Held, words};

use crate::browser::Sizes;
use crate::fresh::Fresh;
use crate::finder::{FACET_RECEIPT_TAG, Finder, NotRevealed, link_target, open_with, rows_of};
use crate::thumbs::{ThumbClient, thread_cpu};
use crate::volume::StdVolume;

/// One notch of a mouse's wheel, as a Surface that does not say `SurfaceNotch` puts it on the bus: AppKit's, until WHEEL-NOTCH-MAC and
/// SURFACE-LEAVE-MAC are in (LEDGER SR1837); then this goes, and [`Wheel::told`] with it.
const NOTCH: f64 = 3.0;

/// WHEEL-NOTCH (LEDGER SR1837): what the Surface has said of a mouse's wheel.
#[derive(Default)]
struct Wheel {
    /// It says its `SurfaceState`, so it says its notches too: a scroll without one is in pixels.
    told: bool,
    /// The scroll that comes next is the notch just heard, once more.
    heard: bool,
    /// What a fine wheel has turned short of a whole notch.
    part: f64,
}

impl Wheel {
    /// `dy` notches more: how many are whole now.
    fn turned(&mut self, dy: f64) -> i32 {
        self.heard = true;
        self.part += dy;
        let whole = (self.part + 1e-6 * self.part.signum()).trunc(); // ten tenths are a little less than one
        self.part -= whole;
        whole as i32
    }
}

/// The window's own receipts to Facet, apart from those `ignite` counts for the same handler.
const VIEW_RECEIPTS: u64 = 1 << 55;

/// The window's Surface in its vessel's tree.
pub const SURFACE: &str = "matrix.files";

/// The disk under one root, as the window asks for it.
struct Disk {
    finder: Finder,
    config: Config,
    folder: String,
    sizes: Sizes,
    fresh: Fresh,
    /// How many walks of a folder were begun.
    walks: u64,
    /// Something changed since the folder's sizes were walked.
    overtaken: bool,
    /// This window moved something and what was counted, or is being counted, could not follow.
    lost: bool,
    /// What goes on the bus.
    out: Vec<SMessage>,
    /// The file being opened, and what was heard of it.
    asked: Option<Asked>,
    heard: Option<Option<String>>,
    receipts: u64,
    trash: Option<Box<dyn Bin + Send>>,
    hands: Option<Box<dyn Hands + Send>>,
    /// The text this window put on the clipboard for what it holds.
    put: Option<String>,
}

/// A program asked to open a file: its answer is known by the receipt (Facet's), the path (Tabula's) or the url (Stria's).
struct Asked {
    who: Opener,
    receipt: u64,
    path: String,
    since: Instant,
}

/// The most letters taken from one text into a name: more than any disk holds.
const NAME: usize = 1000;

/// How long a program has to answer before it is taken not to be there.
const ANSWER: Duration = Duration::from_secs(2);

impl Disk {
    /// `rows` of `folder` are shown, as it was `before` they were read.
    fn shown(&mut self, folder: &str, before: Option<Identity>, rows: &[Row]) {
        if folder != self.folder {
            self.sizes = Sizes::new(self.finder.root().to_path_buf(), folder, self.config);
            (self.folder, self.overtaken, self.lost) = (folder.to_string(), false, false);
        }
        self.fresh.show(folder, before, rows);
    }
}

/// MATRIX-VIEW-OPEN (LEDGER SR1833): opening a file is asking, on the bus, the one program its kind belongs to.
impl Disk {
    fn ask(&mut self, path: &str) -> String {
        let me = Origin::LocalUser(std::env::var("USER").unwrap_or_else(|_| "una".into()));
        // The Finder's own Open: it says the path is this window's to open and a file, and does nothing to it.
        let open = MatrixEvent::FileOp { principal: me.clone(), verb: FsVerb::Open, path: path.into(), arg: None, confirmed: false };
        for ev in self.finder.dispatch(&open) {
            let refused = match &ev {
                MatrixEvent::FsOpResult { outcome: FsOutcome::Ok { .. }, .. } => None,
                MatrixEvent::FsOpResult { outcome, .. } => Some(crate::finder::outcome_words(outcome.clone())),
                _ => None,
            };
            self.out.push(SMessage::Matrix(ev));
            if let Some(why) = refused {
                return why;
            }
        }
        let name = words::name_of(path);
        let Some(who) = opener_of(name) else { return words::NO_OPENER.into() };
        self.receipts += 1;
        let receipt = FACET_RECEIPT_TAG | VIEW_RECEIPTS | self.receipts;
        self.out.push(open_with(who, self.finder.root(), path, &me, receipt));
        let path = self.finder.root().join(path).to_string_lossy().into_owned();
        self.asked = Some(Asked { who, receipt, path, since: Instant::now() });
        words::asked(who, name)
    }

    /// A message of the bus: the answer to what was asked, if it is.
    fn hear(&mut self, m: &SMessage) {
        let Some(a) = &self.asked else { return };
        let url = |u: &str| u.strip_prefix("file://") == Some(&a.path);
        let answer = match m {
            SMessage::Facet(FacetCommand::ImageOpened { receipt_id, .. }) if *receipt_id == a.receipt => None,
            SMessage::Facet(FacetCommand::ImageError { receipt_id, message, .. }) if *receipt_id == a.receipt => Some(message),
            SMessage::Tabula(TabulaCommand::EditorLoaded { path, .. }) if *path == a.path => None,
            SMessage::Tabula(TabulaCommand::EditorError { path, why }) if *path == a.path => Some(why),
            SMessage::MediaOpened { url: u, .. } if url(u) => None,
            SMessage::MediaError { url: u, error } if url(u) => Some(error),
            _ => return,
        };
        self.heard = Some(answer.map(|why| words::would_not(a.who, why)));
        self.asked = None;
    }
}

/// BROWSER-FRESH (LEDGER SR1832): what the looker found ([`crate::fresh`]).
impl Changes for Disk {
    fn since(&mut self, on_screen: &[&str]) -> Option<Changed> {
        let c = self.fresh.since(on_screen)?;
        self.overtaken = true;
        Some(c)
    }
    fn looking(&mut self, seen: bool) {
        self.fresh.looking(seen);
    }
}

impl Files for Disk {
    fn list(&mut self, folder: &str) -> Result<Vec<Row>, String> {
        let before = self.fresh.before(folder);
        let l = self.finder.list(folder).map_err(crate::finder::outcome_words)?;
        let rows = rows_of(&l);
        self.shown(&l.path, before, &rows);
        Ok(rows)
    }
    fn reveal(&mut self, path: &str, mode: Mode, view: View) -> Result<Found, NotFound> {
        let path = path.trim_start_matches('/');
        let before = self.fresh.before(path.rsplit_once('/').map_or("", |p| p.0));
        match self.finder.reveal(path, mode, view) {
            Ok(r) => {
                self.shown(&r.listing.path, before, &r.rows);
                Ok(Found { folder: r.listing.path, rows: r.rows, at: r.at })
            }
            Err(n) => Err(NotFound { words: n.words().to_string(), gone: matches!(n, NotRevealed::Gone(_)) }),
        }
    }
    fn walk(&mut self, wanted: bool) {
        // A walk under way goes on to its end, whatever changes: a busy folder is counted, then counted again.
        if self.lost {
            // Whatever that walk finds, it is not what is there now.
            self.sizes.frame(false);
        }
        if wanted && (self.overtaken || self.lost) && !self.sizes.walking() {
            self.sizes = Sizes::new(self.finder.root().to_path_buf(), &self.folder, self.config);
            (self.overtaken, self.lost) = (false, false);
        }
        let under_way = self.sizes.walking();
        self.sizes.frame(wanted);
        self.walks += (self.sizes.walking() && !under_way) as u64;
    }
    fn known(&self) -> Known<'_> {
        self.sizes.known()
    }
    fn mend(&mut self, f: &mut dyn FnMut(&mut Usage) -> bool) {
        self.lost |= !self.sizes.mend(f);
    }
    fn facts(&self, path: &str) -> Option<Facts> {
        StdVolume::new(self.finder.root()).facts(path)
    }
    fn open(&mut self, path: &str) -> Opened {
        self.heard = None;
        self.asked = None;
        let path = path.trim_start_matches('/');
        let link = std::fs::symlink_metadata(self.finder.root().join(path)).is_ok_and(|m| m.file_type().is_symlink());
        if !link {
            return Opened::Says(self.ask(path));
        }
        match link_target(self.finder.root(), path) {
            Ok(to) if self.finder.root().join(&to).is_dir() => Opened::Folder(to),
            Ok(to) => Opened::Says(self.ask(&to)),
            Err(why) => Opened::Says(why.into()),
        }
    }
    fn heard(&mut self) -> Option<Option<String>> {
        if let Some(a) = self.asked.take_if(|a| a.since.elapsed() >= ANSWER) {
            self.heard = Some(Some(words::not_running(a.who)));
        }
        self.heard.take()
    }
    fn bin(&mut self) -> Option<&mut dyn Bin> {
        self.trash.as_deref_mut().map(|b| b as _)
    }
    fn hands(&mut self) -> Option<&mut dyn Hands> {
        self.hands.as_deref_mut().map(|h| h as _)
    }
    /// The Finder's own answer to an unconfirmed Delete, which does nothing: a window that was given no Trash.
    fn refused(&mut self, what: &Effect) -> String {
        let why = match what {
            Effect::Trash(paths) => paths.first().map(|p| self.finder.run_verb(FsVerb::Delete, p.trim_start_matches('/'), None, false)),
            _ => None,
        };
        match why {
            Some(o @ (FsOutcome::Denied { .. } | FsOutcome::Error { .. })) => format!("Nothing was removed: {}.", crate::finder::outcome_words(o)),
            _ => String::from("Nothing was removed: this window only shows files."),
        }
    }
}

/// The words of the window, drawn by the shared host text stack.
struct Words {
    style: Resolved,
    /// The lines of this frame and of the last, as shaped (BROWSER-GRID SR1831: a folder of long names is measured many
    /// times over, and nearly all of it is there again in the next frame).
    lines: HashMap<String, (u64, Line)>,
    frame: u64,
    /// The processor time this frame has spent shaping, and whether a name was left for the next one.
    spent: Duration,
    left: bool,
}

/// GRID-FLING (LEDGER SR1839): the most a frame spends shaping names it has not seen, but for the one it is at. A person who
/// scrolls meets a row or two of new names a frame, far under it; a fling over long names can meet 150.
pub const SHAPING: Duration = Duration::from_millis(6);

impl Words {
    fn line(&mut self, s: &str) -> &Line {
        if !self.lines.contains_key(s) {
            let t = thread_cpu();
            self.lines.insert(s.into(), (0, self.style.shape(s)));
            self.spent += thread_cpu() - t;
        }
        let l = self.lines.get_mut(s).expect("just put there");
        l.0 = self.frame;
        &l.1
    }
    /// A frame is drawn: what it and the one before did not use goes. True: some names are still to come.
    fn drawn(&mut self) -> bool {
        self.lines.retain(|_, l| l.0 + 1 >= self.frame);
        self.frame += 1;
        self.spent = Duration::ZERO;
        std::mem::take(&mut self.left)
    }
}

impl Text for Words {
    fn text(&mut self, px: &mut [u8], w: u32, h: u32, s: &str, x: i32, baseline: i32, rgba: [u8; 4], clip: (i32, i32)) {
        self.line(s).paint(px, w, h, w as usize * 4, PixelOrder::Rgba, x as f32, baseline as f32, rgba, clip);
    }
    fn width(&mut self, s: &str) -> Option<i32> {
        Some(self.line(s).width.ceil() as i32)
    }
    fn ready(&mut self, s: &str) -> bool {
        let yes = self.spent < SHAPING || self.lines.contains_key(s);
        self.left |= !yes;
        yes
    }
}

/// The pictures of the folder shown, and of what is in the Trash (MATRIX-TRASH-EMPTY, LEDGER SR1858), which a face names by its whole path: a
/// client of the same service for each Trash, that reaches nothing outside it.
struct Pictures {
    here: ThumbClient,
    trash: HashMap<String, ThumbClient>,
}

impl Pictures {
    /// The client for `ask`, and the ask as it knows it. None: a whole path of nothing in a Trash.
    fn of(&mut self, ask: &Ask) -> Option<(&mut ThumbClient, Ask)> {
        if !ask.path.starts_with('/') {
            return Some((&mut self.here, ask.clone()));
        }
        let (dir, name) = ask.path.rsplit_once('/').filter(|(d, _)| d.ends_with("/.Trash"))?;
        let c = self.trash.entry(dir.into()).or_insert_with(|| self.here.service().client(dir.into()));
        Some((c, Ask { path: name.into(), ..ask.clone() }))
    }
    fn waits(&self) -> bool {
        self.here.waits() || self.trash.values().any(ThumbClient::waits)
    }
}

impl Previews for Pictures {
    fn preview(&mut self, ask: &Ask) -> Preview {
        self.of(ask).map_or(Preview::None, |(c, a)| c.preview(&a))
    }
    fn pass(&mut self) {
        self.here.pass();
        self.trash.values_mut().for_each(Previews::pass);
    }
    fn more(&self, ask: &Ask) -> bool {
        match ask.path.rsplit_once('/').filter(|_| ask.path.starts_with('/')) {
            None => self.here.more(ask),
            Some((dir, name)) => self.trash.get(dir).is_some_and(|c| c.more(&Ask { path: name.into(), ..ask.clone() })),
        }
    }
    fn size(&self, ask: &Ask) -> Option<(u32, u32)> {
        if ask.path.starts_with('/') { None } else { self.here.size(ask) }
    }
    fn about(&mut self, ask: &Ask) -> Option<usage_core::About> {
        match self.of(ask) {
            Some((c, a)) => c.about(&a),
            None => Some(usage_core::About::default()),
        }
    }
    fn ahead(&mut self) {
        self.here.ahead();
        self.trash.values_mut().for_each(Previews::ahead);
    }
}

/// The window on the bus: [`FinderFace::on`] each message, [`FinderFace::frame`] while it [`FinderFace::waits`].
pub struct FinderFace {
    pub window: Window,
    disk: Disk,
    thumbs: Pictures,
    words: Words,
    wheel: Wheel,
    start: Instant,
    dirty: bool,
}

impl FinderFace {
    /// The window on `root`, `w x h`.
    pub fn open(root: PathBuf, config: Config, w: i32, h: i32) -> Result<FinderFace, String> {
        let sizes = Sizes::new(root.clone(), "", config);
        let thumbs = crate::thumbs::service().client(root.clone());
        let fresh = Fresh::new(root.clone(), thumbs.watch(), crate::fresh::EVERY);
        let mut disk = Disk { finder: Finder::new(root), config, folder: String::new(), sizes, fresh, walks: 0, overtaken: false, lost: false, out: Vec::new(), asked: None, heard: None, receipts: 0, trash: None, hands: None, put: None };
        let window = Window::open(&mut disk, "", w, h)?;
        Ok(FinderFace {
            window,
            disk,
            thumbs: Pictures { here: thumbs, trash: HashMap::new() },
            words: Words { style: TextStyle::new(&["Inter", "sans"], 11.0).resolved(), lines: HashMap::new(), frame: 0, spent: Duration::ZERO, left: false },
            wheel: Wheel::default(),
            start: Instant::now(),
            dirty: true,
        })
    }

    /// Delete moves things to `trash`. Without one it only says no: a window that shows a folder may not touch it unless it is
    /// told how.
    pub fn trash_in(&mut self, trash: Box<dyn Bin + Send>) {
        self.disk.trash = Some(trash);
    }

    /// What gives things other names and makes folders. Without it that is refused in words, as above.
    pub fn hands_in(&mut self, hands: Box<dyn Hands + Send>) {
        self.disk.hands = Some(hands);
    }

    /// Something may still come by itself: keep calling [`FinderFace::frame`]. Where nothing is, look again in a second: a
    /// file on the screen may have changed.
    pub fn waits(&self) -> bool {
        self.dirty || self.window.waits() || self.thumbs.waits() || self.disk.fresh.found() || self.disk.asked.is_some() || self.disk.heard.is_some()
    }

    /// What the window says on the bus: who is to open what. To be put there after every [`FinderFace::on`].
    pub fn says(&mut self) -> Vec<SMessage> {
        std::mem::take(&mut self.disk.out)
    }

    /// How many things were looked at to keep the folder true ([`Fresh::looks`]).
    pub fn looks(&self) -> u64 {
        self.disk.fresh.looks()
    }

    /// How many times a folder was walked for its sizes.
    pub fn walks(&self) -> u64 {
        self.disk.walks
    }

    /// One message of the bus; what is not this window's is not looked at.
    pub fn on(&mut self, m: &SMessage) {
        self.disk.hear(m);
        // While a name is written a person's letters come as text: every key is named, but only these say which letter it is.
        if self.window.writing().is_some() {
            match m {
                SMessage::BrowserText(s) | SMessage::BrowserPaste(s) => {
                    for c in s.chars().filter(|c| !c.is_control()).take(NAME) {
                        self.dirty |= self.window.input(Input::Key(Key::Char(c), Mods::default()), &mut self.disk);
                    }
                    return;
                }
                SMessage::BrowserKey(k) if matches!(key(k), Some((Key::Char(_), _))) => return,
                _ => {}
            }
        }
        let at = |v: f64| v.round() as i32;
        let ev = match m {
            SMessage::BrowserMouseMove(x, y, 0) => Input::Move { x: at(*x), y: at(*y) },
            SMessage::BrowserButton { down: true, x, y, mods, surface: 0 } => {
                let mods = Mods { shift: mods & MOD_SHIFT != 0, cmd: mods & (MOD_CONTROL | MOD_SUPER) != 0 };
                Input::Press { x: at(*x), y: at(*y), clicks: 1, mods }
            }
            SMessage::BrowserButton { down: false, x, y, surface: 0, .. } => Input::Release { x: at(*x), y: at(*y) },
            SMessage::BrowserResize(w, h, 0) => Input::Resize { w: *w as i32, h: *h as i32 },
            SMessage::BrowserKey(k) => match key(k) {
                Some((k, mods)) => Input::Key(k, mods),
                None => return,
            },
            // A Surface says these two so, whatever window it is in.
            SMessage::BrowserCopy => Input::Key(Key::Copy, Mods { shift: false, cmd: true }),
            // The clipboard has another text than this window put there: the person has copied something else since.
            SMessage::BrowserPaste(t) if self.disk.put.as_ref() != Some(t) && self.window.held_no_more() => {
                (self.dirty, self.disk.put) = (true, None);
                return;
            }
            SMessage::BrowserPaste(_) => Input::Key(Key::Paste, Mods { shift: false, cmd: true }),
            SMessage::BrowserSelectAll => Input::Key(Key::All, Mods { shift: false, cmd: true }),
            SMessage::SurfaceNotch { dy, surface: 0, .. } => {
                self.tick();
                let whole = self.wheel.turned(*dy);
                self.dirty |= whole != 0 && self.window.wheel(whole);
                return;
            }
            SMessage::BrowserScroll(_, dy, 0) => {
                if std::mem::take(&mut self.wheel.heard) {
                    return;
                }
                self.tick();
                // From a Surface that says no notches: three whole pixels of a touchpad's are rare.
                let notch = !self.wheel.told && dy.abs() == NOTCH;
                self.dirty |= if notch { self.window.wheel(dy.signum() as i32) } else { self.window.scroll(at(*dy)) };
                return;
            }
            SMessage::SurfaceResend { url } if url == SURFACE => {
                self.dirty = true;
                return;
            }
            // SURFACE-LEAVE (LEDGER SR1836).
            SMessage::SurfaceState { url, shown, focused, pointer } if url == SURFACE => {
                self.wheel.told = true;
                self.tick();
                self.dirty |= self.window.person(*shown, *focused, *pointer, &mut self.disk);
                return;
            }
            _ => return,
        };
        self.tick();
        self.dirty |= self.window.input(ev, &mut self.disk);
        if matches!(ev, Input::Key(Key::Copy | Key::Cut, _)) {
            self.offer();
        }
    }

    /// MATRIX-CARRY (LEDGER SR1918): what the window holds is on the clipboard too, as its whole paths, one a line. So other programs can have
    /// them as text; GTK, which says nothing of a Ctrl+V while the clipboard has no text, says it; and the window hears by the text whether it
    /// is still its own.
    fn offer(&mut self) {
        let Some(h) = self.window.just_held() else { return };
        let root = self.disk.finder.root();
        let text = h.things.iter().map(|(p, _)| root.join(p.trim_start_matches('/')).to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
        self.disk.put = Some(text.clone());
        self.disk.out.push(SMessage::BrowserClipboardSet(text));
    }

    fn tick(&mut self) {
        self.dirty |= self.window.input(Input::Tick { ms: self.start.elapsed().as_millis() as u64 }, &mut self.disk);
    }

    /// One frame, never waiting: the window's picture when it changed.
    pub fn frame(&mut self) -> Option<SMessage> {
        self.tick();
        let p = self.window.list();
        self.thumbs.here.room(visible(p.mode(), p.view(), p.rows().len()).len());
        self.dirty |= self.window.frame(&mut self.disk, &mut self.thumbs);
        let (w, h) = self.window.size();
        if !std::mem::take(&mut self.dirty) || w == 0 || h == 0 {
            return None;
        }
        let pixels = self.window.paint(Some(&mut self.words));
        self.dirty = self.words.drawn();
        Some(SMessage::SurfaceBlit { url: SURFACE.into(), width: w as u32, height: h as u32, pixels, damage: None, scroll: None })
    }
}

/// A Surface's key name ("Down", "Shift+Up", "u") as the window's.
fn key(name: &str) -> Option<(Key, Mods)> {
    let (mut n, mut mods) = (name, Mods { shift: false, cmd: false });
    while let Some((m, rest)) = n.split_once('+').filter(|(m, r)| !r.is_empty() && matches!(*m, "Ctrl" | "Alt" | "Shift" | "Meta")) {
        mods.shift |= m == "Shift";
        mods.cmd |= matches!(m, "Ctrl" | "Meta");
        n = rest;
    }
    let mut one = n.chars();
    let k = match n {
        "Return" | "KP_Enter" | "Enter" => Key::Enter,
        "BackSpace" | "Backspace" => Key::Back,
        "Escape" => Key::Esc,
        "Up" | "ArrowUp" => Key::Up,
        "Down" | "ArrowDown" => Key::Down,
        "Left" | "ArrowLeft" => Key::Left,
        "Right" | "ArrowRight" => Key::Right,
        "Page_Up" | "PageUp" | "KP_Page_Up" => Key::PageUp,
        "Page_Down" | "PageDown" | "KP_Page_Down" => Key::PageDown,
        "Home" | "KP_Home" => Key::Home,
        "End" | "KP_End" => Key::End,
        "Delete" => Key::Delete,
        "F1" => Key::Help,
        "F2" => Key::Rename,
        "c" if mods.cmd && !mods.shift => Key::Copy,
        "x" if mods.cmd && !mods.shift => Key::Cut,
        "v" if mods.cmd && !mods.shift => Key::Paste,
        "Insert" | "KP_Insert" if mods.shift => Key::Paste,
        "n" | "N" if mods.cmd && mods.shift => Key::NewFolder,
        "space" => Key::Char(' '),
        "question" => Key::Char('?'),
        "a" if mods.cmd && !mods.shift => Key::All,
        "z" if mods.cmd && !mods.shift => Key::Undo,
        _ => match (one.next(), one.next()) {
            (Some(c), None) if !mods.cmd => Key::Char(c),
            _ => return None,
        },
    };
    Some((k, mods))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browserwindow_keys_as_a_surface_names_them() {
        let k = |n: &str| key(n).map(|(k, m)| (k, m.shift, m.cmd));
        assert_eq!(k("Down"), Some((Key::Down, false, false)));
        assert_eq!(k("Shift+Up"), Some((Key::Up, true, false)));
        assert_eq!(k("u"), Some((Key::Char('u'), false, false)));
        assert_eq!((k("Ctrl+z"), k("Meta+z")), (Some((Key::Undo, false, true)), Some((Key::Undo, false, true))));
        // KEY-TOGGLE (LEDGER SR1916).
        // MATRIX-CARRY (LEDGER SR1918).
        assert_eq!((["Ctrl+c", "Meta+x", "Ctrl+v", "Shift+Insert"].map(|n| k(n).unwrap().0), k("Insert")), ([Key::Copy, Key::Cut, Key::Paste, Key::Paste], None));
        // MATRIX-RENAME (LEDGER SR1917).
        assert_eq!((k("F2"), k("Ctrl+Shift+N"), k("Ctrl+n")), (Some((Key::Rename, false, false)), Some((Key::NewFolder, true, true)), None));
        assert_eq!((k("Ctrl+space"), k("Ctrl+Shift+End")), (Some((Key::Char(' '), false, true)), Some((Key::End, true, true))));
        assert_eq!((k("Shift+question"), k("F1"), k("Ctrl+a"), k("a")), (Some((Key::Char('?'), true, false)), Some((Key::Help, false, false)), Some((Key::All, false, true)), Some((Key::Char('a'), false, false))));
        assert_eq!((k("Ctrl+Shift+z"), k("z")), (None, Some((Key::Char('z'), false, false))));
        // KEY-PAGES (LEDGER SR1862), as GTK names them, those of the number block too.
        for (n, key) in [("Page_Up", Key::PageUp), ("Page_Down", Key::PageDown), ("Home", Key::Home), ("End", Key::End)] {
            assert_eq!((k(n), k(&format!("KP_{n}"))), (Some((key, false, false)), Some((key, false, false))));
        }
        assert_eq!((k("Ctrl+u"), k("F5"), k("Shift_L"), k("+")), (None, None, None, Some((Key::Char('+'), false, false))));
    }

    /// GRID-FLING (LEDGER SR1839): a frame that has spent its time leaves the names it has not seen, says so, and the next has its own.
    #[test]
    fn gridfling_a_frame_leaves_new_names_to_the_next() {
        let mut w = Words { style: TextStyle::new(&["Inter", "sans"], 11.0).resolved(), lines: HashMap::new(), frame: 0, spent: Duration::ZERO, left: false };
        assert!(w.ready("a.jpg"));
        w.width("a.jpg");
        assert!(w.spent > Duration::ZERO && !w.left);
        w.spent = SHAPING;
        assert!(w.ready("a.jpg") && !w.ready("b.jpg"), "what is shaped costs nothing");
        assert!(w.drawn() && w.spent.is_zero() && w.ready("b.jpg"));
        assert!(!w.drawn(), "nothing was left this time");
    }
}
