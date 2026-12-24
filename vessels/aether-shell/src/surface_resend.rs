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
