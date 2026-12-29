// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SURFACE-RESEND (LEDGER SR1835): what a Surface asking for its picture costs the browser.

use super::*;

/// SURFACE-RESEND (LEDGER SR1835): the page's Surface asks for its picture when it begins to listen; that costs the
/// browser one whole frame at its start and no more.
#[tokio::test]
async fn surfaceresend_one_whole_frame_for_one_ask() {
    let bus = Synapse::new();
    let mut hears = bus.subscribe();
    let (reports, _r) = tokio::sync::mpsc::unbounded_channel();
    let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut tab = Tab::new(7, bus, Arc::new(AtomicU64::new(7)), reports, rx);
    let _ = tab.engine.render_frame();
    tab.handle(SMessage::SurfaceResend { url: "viewport".into() }).await;
    let mut whole = Vec::new();
    while let Ok(m) = hears.try_recv() {
        if let SMessage::SurfaceBlit { damage, .. } = m {
            whole.push(damage.is_none());
        }
    }
    assert_eq!(whole, [true]);
}

/// BUS-SURFACE-FACTS (LEDGER SR2055): the browser does not know a Surface's state or a wheel's notch: the coordinator says nothing and
/// passes neither to the page, so a turn of the wheel is still one scroll, summed with its neighbours.
#[test]
fn surfacefacts_stop_at_the_coordinator() {
    let bus = Synapse::new();
    let mut hears = bus.subscribe();
    let (reports, _r) = tokio::sync::mpsc::unbounded_channel();
    let (tx, mut page) = tokio::sync::mpsc::unbounded_channel();
    let mut strip = chrome::tabs::TabStrip::new();
    let id = strip.open();
    let mut c = Coordinator {
        bus,
        strip,
        tabs: HashMap::from([(id, tx)]),
        active: Arc::new(AtomicU64::new(id)),
        reports,
        bookmarks: Default::default(),
        downloads: Default::default(),
        next_download: 0,
        last_resize: None,
        devtools: Default::default(),
        a11y_prefs: None,
        save_as: None,
    };
    c.on_bus(SMessage::SurfaceState { url: "viewport".into(), shown: false, focused: false, pointer: false });
    for _ in 0..2 {
        c.on_bus(SMessage::SurfaceNotch { dx: 0.0, dy: 1.0, surface: 0 });
        c.on_bus(SMessage::BrowserScroll(0.0, 3.0, 0));
    }
    assert!(hears.try_recv().is_err());
    let mut batch = Vec::new();
    while let Ok(m) = page.try_recv() {
        let TabCmd::Msg(m) = m else { panic!("only messages were sent") };
        batch.push(m);
    }
    assert_eq!(batch.len(), 2);
    assert_eq!(format!("{:?}", coalesce(batch)), "[BrowserScroll(0.0, 6.0, 0)]");
}
