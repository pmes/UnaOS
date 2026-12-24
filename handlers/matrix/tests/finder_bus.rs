// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// End-to-end proof that the Finder state reaches the BUS: drive the real
// `matrix::ignite` event loop over a `Synapse`, fire Finder request events,
// and assert the browse/result events come back on a subscription. This is
// the honest "reaches the bus" witness — not a direct function call.

use std::sync::Arc;
use std::time::Duration;

use bandy::{MatrixEvent, Origin, SMessage, Synapse};
use bandy::state::{FsOutcome, FsVerb};

fn touch(p: &std::path::Path) {
    std::fs::write(p, b"x").unwrap();
}

/// Receive matrix events until one matches `pick`, or time out.
async fn recv_matrix<T>(
    rx: &mut tokio::sync::broadcast::Receiver<SMessage>,
    pick: impl Fn(&MatrixEvent) -> Option<T>,
) -> T {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let msg = tokio::time::timeout_at(deadline, rx.recv())
            .await
            .expect("timed out waiting for matrix event")
            .expect("synapse closed");
        if let SMessage::Matrix(ev) = msg {
            if let Some(v) = pick(&ev) {
                return v;
            }
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn browse_and_file_op_reach_the_bus() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    touch(&root.join("seed.txt"));

    let synapse = Synapse::new();
    // Subscribe BEFORE ignite so we catch everything it fires.
    let mut rx = synapse.subscribe();

    let ignite_synapse = synapse.clone();
    let ignite_root = Arc::new(root.clone());
    let handle = tokio::spawn(async move {
        matrix::ignite(ignite_synapse, ignite_root).await;
    });

    // Give ignite a moment to subscribe.
    tokio::time::sleep(Duration::from_millis(50)).await;

    let who = Origin::LocalUser("peter".to_string());

    // 1. Navigate to root → expect a DirListed carrying seed.txt.
    synapse.fire(SMessage::Matrix(MatrixEvent::BrowseTo {
        principal: who.clone(),
        path: String::new(),
    }));
    let listing = recv_matrix(&mut rx, |ev| match ev {
        MatrixEvent::DirListed(l) => Some(l.clone()),
        _ => None,
    })
    .await;
    assert!(listing.entries.iter().any(|e| e.name == "seed.txt"));

    // 2. NewFolder → expect an FsOpResult Ok, principal preserved, folder real.
    synapse.fire(SMessage::Matrix(MatrixEvent::FileOp {
        principal: who.clone(),
        verb: FsVerb::NewFolder,
        path: String::new(),
        arg: Some("viabus".to_string()),
        confirmed: false,
    }));
    let (p, outcome) = recv_matrix(&mut rx, |ev| match ev {
        MatrixEvent::FsOpResult { principal, verb: FsVerb::NewFolder, outcome, .. } => {
            Some((principal.clone(), outcome.clone()))
        }
        _ => None,
    })
    .await;
    assert_eq!(p, who);
    assert_eq!(outcome, FsOutcome::Ok { path: "viabus".to_string() });
    assert!(root.join("viabus").is_dir());

    handle.abort();
}

/// SR29, and MATRIX-IGNITE-OPEN (SR1838): a file opened in the Finder is asked of its one program, for the same principal:
/// every type Facet claims of Facet as before (absolute path, Matrix-tagged receipt), a text of Tabula, a sound of Stria.
#[tokio::test(flavor = "current_thread")]
async fn opening_a_file_asks_the_one_program_for_its_kind() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let names = ["notes.txt", "Holiday.JPG", "a.png", "b.gif", "c.bmp", "d.qoi", "e.webp", "f.jpeg", "song.mp3", "plan.pdf", "README"];
    names.iter().for_each(|n| touch(&root.join(n)));

    let synapse = Synapse::new();
    let mut rx = synapse.subscribe();
    let (s, r) = (synapse.clone(), Arc::new(root.clone()));
    let handle = tokio::spawn(async move { matrix::ignite(s, r).await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    let who = Origin::LocalUser("peter".to_string());

    for name in names {
        synapse.fire(SMessage::Matrix(MatrixEvent::FileOp {
            principal: who.clone(),
            verb: FsVerb::Open,
            path: name.to_string(),
            arg: None,
            confirmed: false,
        }));
    }
    // Everything that is said until nothing has been for half a second.
    let (mut opened, mut asked) = (Vec::new(), Vec::new());
    while let Ok(msg) = tokio::time::timeout(Duration::from_millis(500), rx.recv()).await {
        match msg.expect("closed") {
            SMessage::Matrix(MatrixEvent::FsOpResult { verb: FsVerb::Open, path, .. }) => opened.push(path),
            SMessage::Facet(bandy::FacetCommand::ImageOpen { receipt_id, principal, path }) => {
                assert_eq!((&principal, receipt_id >> 56), (&who, b'M' as u64));
                asked.push(("Facet", path));
            }
            SMessage::Tabula(bandy::TabulaCommand::EditorOpen { principal, path }) => {
                assert_eq!(principal, who);
                asked.push(("Tabula", path));
            }
            SMessage::PlayMedia { url, .. } => asked.push(("Stria", url)),
            SMessage::Facet(m) => panic!("{m:?}"),
            _ => {}
        }
    }
    assert_eq!(opened, names);
    let at = |n: &str| root.join(n).to_string_lossy().into_owned();
    let mut want = vec![("Tabula", at("notes.txt"))];
    want.extend(names[1..8].iter().map(|n| ("Facet", at(n))));
    want.push(("Stria", format!("file://{}", at("song.mp3"))));
    // A PDF and a file of no kind are answered by the Finder and nobody else is asked.
    assert_eq!(asked, want);
    handle.abort();
}
