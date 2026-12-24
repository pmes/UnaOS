// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-VIEW-BUS (LEDGER SR1838): the window and the REAL programs on one bus: Facet, Tabula and Stria as they run in a vessel.
//! Each file is asked of one of them once, and the line at the foot says what came of it. (`matrix-view` alone still has
//! nobody on its bus: a bus lives in one process.)

use std::time::Duration;

use bandy::{FacetCommand, SMessage, Synapse, TabulaCommand};
use stria::media_bus::MediaService;
use tokio::sync::broadcast::Receiver;
use usage_core::words;

use super::*;

const PHOTO: &[u8] = include_bytes!("../../../tools/eyes/suites/facet/fixtures/photo-o5.jpg");
const FILM: &[u8] = include_bytes!("../../../unaos/libs/media/demux_core/tests/data/wpt/test-1s.webm");

struct Room {
    _dir: tempfile::TempDir,
    bus: Synapse,
    rx: Receiver<SMessage>,
    hears: Receiver<SMessage>,
    face: FinderFace,
}

fn room() -> Room {
    let dir = tempfile::tempdir().unwrap();
    let files: [(&str, &[u8]); 7] =
        [("broken.png", b"no picture"), ("broken.webm", b"no film"), ("film.webm", FILM), ("notes.txt", b"Thursday"), ("photo.jpg", PHOTO), ("plan.pdf", b"%PDF"), ("thing.xyzzy", b"?")];
    files.iter().for_each(|(n, b)| std::fs::write(dir.path().join(n), b).unwrap());
    let config = Config { now: 1, old_days: None, old_min_blocks: 0, whole_volume: false };
    let face = FinderFace::open(dir.path().to_path_buf(), config, 300, 200).unwrap();
    let bus = Synapse::new();
    Room { _dir: dir, rx: bus.subscribe(), hears: bus.subscribe(), bus, face }
}

impl Room {
    /// Choose `name`, press Enter, and let the bus run until the foot says no more than it will: that line, and who was asked.
    async fn enter(&mut self, name: &str) -> (Option<String>, Vec<&'static str>) {
        let i = self.face.window.list().rows().iter().position(|r| r.name == name).unwrap();
        (0..9).for_each(|_| self.face.on(&SMessage::BrowserKey("Up".into())));
        (0..i).for_each(|_| self.face.on(&SMessage::BrowserKey("Down".into())));
        while self.hears.try_recv().is_ok() {}
        self.bus.fire(SMessage::BrowserKey("Return".into()));
        // Longer than the window waits for an answer.
        let _ = tokio::time::timeout(Duration::from_millis(2600), serve(self.bus.clone(), &mut self.rx, &mut self.face)).await;
        let mut asked = Vec::new();
        while let Ok(m) = self.hears.try_recv() {
            let path = |p: &str| p.ends_with(name);
            match m {
                SMessage::Facet(FacetCommand::ImageOpen { path: p, .. }) if path(&p) => asked.push("Facet"),
                SMessage::Tabula(TabulaCommand::EditorOpen { path: p, .. }) if path(&p) => asked.push("Tabula"),
                SMessage::PlayMedia { url, .. } if path(&url) => asked.push("Stria"),
                SMessage::Facet(m) if m.is_request() => panic!("{m:?}"),
                _ => {}
            }
        }
        (self.face.window.note().map(String::from), asked)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn programs_on_the_bus_open_what_the_window_asks() {
    let mut r = room();
    let facet = tokio::spawn(facet::serve(r.bus.clone(), r.bus.subscribe(), facet::Facet::new()));
    let tabula = tokio::spawn(tabula::bus::serve(r.bus.clone()));
    let _stria = MediaService::spawn(r.bus.clone(), 60, false);
    // Opened: the line is gone.
    assert_eq!(r.enter("photo.jpg").await, (None, vec!["Facet"]));
    assert_eq!(r.enter("notes.txt").await, (None, vec!["Tabula"]));
    assert_eq!(r.enter("film.webm").await, (None, vec!["Stria"]));
    // Refused: the program's own words.
    for (name, who) in [("broken.png", "Facet"), ("broken.webm", "Stria")] {
        let (line, asked) = r.enter(name).await;
        let line = line.unwrap();
        println!("{line}");
        assert!(line.starts_with(&format!("{who} could not open it: ")) && line.len() > 30, "{line}");
        assert_eq!(asked, [who]);
    }
    // Nobody's.
    for name in ["plan.pdf", "thing.xyzzy"] {
        assert_eq!(r.enter(name).await, (Some(words::NO_OPENER.into()), vec![]));
    }
    facet.abort();
    tabula.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn programs_that_are_not_there_are_said_not_to_be() {
    let mut r = room();
    for (name, who, line) in [
        ("photo.jpg", "Facet", "Facet opens pictures, but it is not running here."),
        ("film.webm", "Stria", "Stria opens films and sounds, but it is not running here."),
        ("notes.txt", "Tabula", "Tabula opens texts, but it is not running here."),
    ] {
        assert_eq!(r.enter(name).await, (Some(line.into()), vec![who]));
    }
}
