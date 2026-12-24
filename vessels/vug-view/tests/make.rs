// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MAKE-VERIFY (LEDGER SR1955): the make view's check runs off the input path, and closing the view does not wait for it.

use std::time::{Duration, Instant};
use vug_view::Viewer;
use vugface_core::make::Said;

fn open() -> Viewer {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../unaos/libs/cad/doc_core/tests/typed/contour-metal.vug");
    Viewer::open(p.to_str().unwrap(), (960, 640), vugface_core::view::Preset::Una).expect("opens")
}

#[test]
fn a_program_is_checked_off_the_input_path() {
    let mut v = open();
    let end = Instant::now() + Duration::from_secs(120);
    assert!(v.key("q"));
    v.pump_make();
    while matches!(v.view.make.shown.as_ref().unwrap().said, Said::Checking(_)) {
        assert!(Instant::now() < end, "the check ends");
        std::thread::sleep(Duration::from_millis(5));
        v.pump_make();
    }
    assert!(matches!(v.view.make.shown.as_ref().unwrap().said, Said::Checked(_)));
    assert!(v.maker.is_none());
    // Closed while it runs: nothing waits, nothing is shown, and the worker is collected.
    v.key("q");
    v.key("q");
    v.pump_make();
    assert!(v.maker.is_some());
    v.key("q");
    v.pump_make();
    while v.maker.is_some() {
        assert!(Instant::now() < end, "the worker ends");
        std::thread::sleep(Duration::from_millis(5));
        v.pump_make();
    }
    assert!(v.view.make.shown.is_none());
}
