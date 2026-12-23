// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core. BROWSER-CARD-WINDOW (LEDGER SR1829; Peter, R140: the usage screen "should integrate with
//! the file browser and be fully interactive"): the file window on the host's bus. What it shows and what every key and
//! click does is usage_core's ONE [`Window`]; this file is the platform arm: the disk by the Finder, a folder's sizes by
//! the browser's walk ([`Sizes`]), the pictures by the process's thumbnail service, the words by text_host, a Surface's
//! messages in and its blits out (R108's pane: a surface, an input stream, a resize). `vessels/matrix-view` is its window.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use bandy::state::{FsOutcome, FsVerb};
use bandy::{MOD_CONTROL, MOD_SHIFT, MOD_SUPER, SMessage};
use thumb_core::Identity;
use text_host::line::{Line, PixelOrder, TextStyle};
use usage_core::browse::{Known, Mode, Row, View, visible};
use usage_core::face::{Effect, Input, Key, Mods, Text};
use usage_core::fresh::{Changed, Changes};
use usage_core::model::Config;
use usage_core::window::{Files, Found, NotFound, Window};
use usage_core::{Facts, Held};

use crate::browser::Sizes;
use crate::fresh::Fresh;
use crate::finder::{Finder, NotRevealed, rows_of};
use crate::thumbs::ThumbClient;
use crate::volume::StdVolume;

/// One notch of a mouse's wheel, as a Surface puts it on the bus (quartzite's `wire::scroll_wire`; AppKit's the same).
const NOTCH: f64 = 3.0;

/// The window's Surface in its vessel's tree.
pub const SURFACE: &str = "matrix.files";

/// The disk under one root, as the window asks for it.
struct Disk {
    finder: Finder,
    config: Config,
    folder: String,
    sizes: Sizes,
    fresh: Fresh,
    /// Something changed since the folder's sizes were walked.
    overtaken: bool,
}

impl Disk {
    /// `rows` of `folder` are shown, as it was `before` they were read.
    fn shown(&mut self, folder: &str, before: Option<Identity>, rows: &[Row]) {
        if folder != self.folder {
            self.sizes = Sizes::new(self.finder.root().to_path_buf(), folder, self.config);
            (self.folder, self.overtaken) = (folder.to_string(), false);
        }
        self.fresh.show(folder, before, rows);
    }
}

/// BROWSER-FRESH (LEDGER SR1832): what the looker found ([`crate::fresh`]).
impl Changes for Disk {
    fn since(&mut self, on_screen: &[&str]) -> Option<Changed> {
        let c = self.fresh.since(on_screen)?;
        self.overtaken = true;
        Some(c)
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
        if wanted && self.overtaken && !self.sizes.walking() {
            self.sizes = Sizes::new(self.finder.root().to_path_buf(), &self.folder, self.config);
            self.overtaken = false;
        }
        self.sizes.frame(wanted);
    }
    fn known(&self) -> Known<'_> {
        self.sizes.known()
    }
    fn facts(&self, path: &str) -> Option<Facts> {
        StdVolume::new(self.finder.root()).facts(path)
    }
    /// The Finder's own answer to an unconfirmed Delete, which does nothing; this window has no way to confirm one.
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
    style: TextStyle,
    /// The lines of this frame and of the last, as shaped (BROWSER-GRID SR1831: a folder of long names is measured many
    /// times over, and nearly all of it is there again in the next frame).
    lines: HashMap<String, (u64, Line)>,
    frame: u64,
}

impl Words {
    fn line(&mut self, s: &str) -> &Line {
        if !self.lines.contains_key(s) {
            self.lines.insert(s.into(), (0, self.style.shape(s)));
        }
        let l = self.lines.get_mut(s).expect("just put there");
        l.0 = self.frame;
        &l.1
    }
    /// A frame is drawn: what it and the one before did not use goes.
    fn drawn(&mut self) {
        self.lines.retain(|_, l| l.0 + 1 >= self.frame);
        self.frame += 1;
    }
}

impl Text for Words {
    fn text(&mut self, px: &mut [u8], w: u32, h: u32, s: &str, x: i32, baseline: i32, rgba: [u8; 4], clip: (i32, i32)) {
        self.line(s).paint(px, w, h, w as usize * 4, PixelOrder::Rgba, x as f32, baseline as f32, rgba, clip);
    }
    fn width(&mut self, s: &str) -> Option<i32> {
        Some(self.line(s).width.ceil() as i32)
    }
}

/// The window on the bus: [`FinderFace::on`] each message, [`FinderFace::frame`] while it [`FinderFace::waits`].
pub struct FinderFace {
    pub window: Window,
    disk: Disk,
    thumbs: ThumbClient,
    words: Words,
    start: Instant,
    dirty: bool,
}

impl FinderFace {
    /// The window on `root`, `w x h`.
    pub fn open(root: PathBuf, config: Config, w: i32, h: i32) -> Result<FinderFace, String> {
        let sizes = Sizes::new(root.clone(), "", config);
        let thumbs = crate::thumbs::service().client(root.clone());
        let fresh = Fresh::new(root.clone(), thumbs.watch(), crate::fresh::EVERY);
        let mut disk = Disk { finder: Finder::new(root), config, folder: String::new(), sizes, fresh, overtaken: false };
        let window = Window::open(&mut disk, "", w, h)?;
        Ok(FinderFace {
            window,
            disk,
            thumbs,
            words: Words { style: TextStyle::new(&["Inter", "sans"], 11.0), lines: HashMap::new(), frame: 0 },
            start: Instant::now(),
            dirty: true,
        })
    }

    /// Something may still come by itself: keep calling [`FinderFace::frame`]. Where nothing is, look again in a second: a
    /// file on the screen may have changed.
    pub fn waits(&self) -> bool {
        self.dirty || self.window.waits() || !self.thumbs.idle() || self.disk.fresh.found()
    }

    /// How many things were looked at to keep the folder true ([`Fresh::looks`]).
    pub fn looks(&self) -> u64 {
        self.disk.fresh.looks()
    }

    /// One message of the bus; what is not this window's is not looked at.
    pub fn on(&mut self, m: &SMessage) {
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
            SMessage::BrowserScroll(_, dy, 0) => {
                self.tick();
                // A Surface sends a mouse's notch as this and nothing that tells it from three pixels of a touchpad's, which
                // are hardly ever whole.
                self.dirty |= if dy.abs() == NOTCH { self.window.wheel(dy.signum() as i32) } else { self.window.scroll(at(*dy)) };
                return;
            }
            SMessage::SurfaceResend { url } if url == SURFACE => {
                self.dirty = true;
                return;
            }
            _ => return,
        };
        self.tick();
        self.dirty |= self.window.input(ev, &mut self.disk);
    }

    fn tick(&mut self) {
        self.dirty |= self.window.input(Input::Tick { ms: self.start.elapsed().as_millis() as u64 }, &mut self.disk);
    }

    /// One frame, never waiting: the window's picture when it changed.
    pub fn frame(&mut self) -> Option<SMessage> {
        self.tick();
        let p = self.window.list();
        self.thumbs.room(visible(p.mode(), p.view(), p.rows().len()).len());
        self.dirty |= self.window.frame(&mut self.disk, &mut self.thumbs);
        let (w, h) = self.window.size();
        if !std::mem::take(&mut self.dirty) || w == 0 || h == 0 {
            return None;
        }
        let pixels = self.window.paint(Some(&mut self.words));
        self.words.drawn();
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
        "Delete" => Key::Delete,
        "space" => Key::Char(' '),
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
        assert_eq!((k("Ctrl+u"), k("F5"), k("Shift_L"), k("+")), (None, None, None, Some((Key::Char('+'), false, false))));
    }
}
