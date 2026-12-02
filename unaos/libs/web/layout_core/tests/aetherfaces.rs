// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERFACES (LEDGER SR10252): layout_core's default `Host::intern_family_list` asks font_core's ONE generic-family
// table, and the fixed family-list ids map to and from its roles.

mod common;

use common::TH;
use layout_core::{family_id, family_role, Host, MONO, SANS, SERIF, STANDARD};

#[test]
fn default_intern_reads_the_one_table() {
    assert_eq!(TH::intern_family_list("serif"), Some(SERIF));
    assert_eq!(TH::intern_family_list("Georgia, serif"), Some(SERIF));
    assert_eq!(TH::intern_family_list("monospace"), Some(MONO));
    assert_eq!(TH::intern_family_list("\"Courier New\""), Some(MONO));
    assert_eq!(TH::intern_family_list("Arial, sans-serif"), Some(SANS));
    assert_eq!(TH::intern_family_list("Frobnitz, monospace"), Some(MONO), "the list is walked, not its first entry");
    assert_eq!(TH::intern_family_list("ui-monospace"), Some(MONO));
    assert_eq!(TH::intern_family_list("inherit"), None);
    for id in [SANS, SERIF, MONO] {
        assert_eq!(family_id(family_role(id)), id);
    }
    assert_eq!(family_role(STANDARD), font_core::ui::Role::Serif, "the standard font is a serif (Chromium's Times New Roman)");
}
