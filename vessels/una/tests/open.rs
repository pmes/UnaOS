// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-IGNITE-OPEN (LEDGER SR1838): Matrix and Tabula as Una runs them, on one bus: a text opened in the Finder is opened by Tabula,
//! and a picture is still asked of Facet.

use std::sync::Arc;
use std::time::Duration;

use bandy::state::FsVerb;
use bandy::{FacetCommand, MatrixEvent, Origin, SMessage, Synapse, TabulaCommand};

#[tokio::test]
async fn a_text_opened_in_matrix_is_opened_by_tabula() {
    let d = std::env::temp_dir().join(format!("una-open-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("notes.txt"), "Thursday").unwrap();
    std::fs::write(d.join("photo.jpg"), "x").unwrap();
    let bus = Synapse::new();
    let mut hears = bus.subscribe();
    let tabula = tokio::spawn(tabula::bus::serve(bus.clone()));
    let matrix = tokio::spawn(matrix::ignite(bus.clone(), Arc::new(d.clone())));
    tokio::time::sleep(Duration::from_millis(100)).await;
    for name in ["notes.txt", "photo.jpg"] {
        let principal = Origin::LocalUser("una".into());
        bus.fire(SMessage::Matrix(MatrixEvent::FileOp { principal, verb: FsVerb::Open, path: name.into(), arg: None, confirmed: false }));
    }
    let (mut opened, mut facet) = (Vec::new(), Vec::new());
    while let Ok(m) = tokio::time::timeout(Duration::from_millis(700), hears.recv()).await {
        match m.unwrap() {
            SMessage::Tabula(TabulaCommand::EditorLoaded { path, content, .. }) => opened.push((path, content)),
            SMessage::Facet(FacetCommand::ImageOpen { path, .. }) => facet.push(path),
            _ => {}
        }
    }
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(&d);
    (tabula.abort(), matrix.abort());
    assert_eq!(opened, [(at("notes.txt"), "Thursday".to_string())]);
    assert_eq!(facet, [at("photo.jpg")]);
}
