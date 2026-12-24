// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CLAIMS that everything the file window asks of a face can be answered with `core` and `alloc` alone, by absolute paths; it does NOT
//! claim that UnaOS has such a face (owed BROWSER-CARD-UNA), or that any answer here is a right one: they do nothing.
//!
//! This whole test is `no_std`: a trait that came to need the standard library would no longer compile here.
#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use matrix_core::Kind;
use usage_core::browse::{Known, Mode, Row, View, reveal};
use usage_core::card::{Ask, Preview, Previews};
use usage_core::face::{Effect, Input, Key, Mods, Text};
use usage_core::fresh::{Changed, Changes};
use usage_core::held::{Costs, Facts};
use usage_core::model::{Config, Count};
use usage_core::trash::{Bin, Taken};
use usage_core::window::{Files, Found, NotFound, Opened, Window};

struct Nothing {
    count: Count,
}

impl Changes for Nothing {
    /// On UnaFS the volume can say it (need 5 in docs/dev/evidence/wave36-seat/thumbcards/unafs-needs.md).
    fn since(&mut self, _: &[&str]) -> Option<Changed> {
        None
    }
}
impl Files for Nothing {
    fn list(&mut self, folder: &str) -> Result<Vec<Row>, String> {
        let path = matrix_core::join(folder, "photo.jpg");
        Ok(alloc::vec![Row { path, name: "photo.jpg".into(), kind: Kind::File, depth: 0 }])
    }
    fn reveal(&mut self, path: &str, mode: Mode, view: View) -> Result<Found, NotFound> {
        let folder = path.rsplit_once('/').map_or("/", |p| if p.0.is_empty() { "/" } else { p.0 });
        let rows = self.list(folder).map_err(|words| NotFound { words, gone: false })?;
        let at = reveal(&rows, path, mode, view).ok_or(NotFound { words: "gone".into(), gone: true })?;
        Ok(Found { folder: folder.into(), rows, at })
    }
    fn walk(&mut self, _: bool) {}
    fn known(&self) -> Known<'_> {
        Known::SoFar(&self.count)
    }
    fn facts(&self, _: &str) -> Option<Facts> {
        None
    }
    fn open(&mut self, _: &str) -> Opened {
        Opened::Says("nobody".into())
    }
    fn heard(&mut self) -> Option<Option<String>> {
        None
    }
    fn bin(&mut self) -> Option<&mut dyn Bin> {
        Some(self)
    }
    fn refused(&mut self, _: &Effect) -> String {
        "no".into()
    }
}
impl Bin for Nothing {
    fn take(&mut self, _: &str) -> Result<Taken, String> {
        Err("nothing goes".into())
    }
    fn put_back(&mut self, _: &Taken) -> Result<(), String> {
        Err("nothing comes back".into())
    }
}
impl Previews for Nothing {
    fn preview(&mut self, _: &Ask) -> Preview {
        Preview::None
    }
}

/// Words that are counted and not drawn.
struct Words(usize);
impl Text for Words {
    fn text(&mut self, _: &mut [u8], _: u32, _: u32, _: &str, _: i32, _: i32, _: [u8; 4], _: (i32, i32)) {
        self.0 += 1;
    }
}

#[test]
fn unaface_the_window_runs_over_a_face_that_does_nothing() {
    let costs = Costs { unit: 512, per_file_blocks: 0, write_margin: 0 };
    let config = Config { now: 1, old_days: None, old_min_blocks: 0, whole_volume: false };
    let (mut files, mut pictures) = (Nothing { count: Count::new(costs, config) }, Nothing { count: Count::new(costs, config) });
    let mut w = Window::open(&mut files, "/home/una", 400, 300).unwrap();
    let none = Mods { shift: false, cmd: false };
    for k in [Key::Down, Key::Enter, Key::Char('g'), Key::Delete] {
        w.input(Input::Key(k, none), &mut files);
        w.frame(&mut files, &mut pictures);
        let mut words = Words(0);
        assert!(w.paint(Some(&mut words)).len() == 400 * 300 * 4 && words.0 > 0);
    }
    assert_eq!(w.note(), Some("\u{201c}photo.jpg\u{201d} stays where it is: nothing goes."));
    // Up is the folder around, by its absolute path.
    w.input(Input::Key(Key::Back, none), &mut files);
    assert_eq!(w.folder(), "/home/una", "it is not there to be shown, and that is said");
}
