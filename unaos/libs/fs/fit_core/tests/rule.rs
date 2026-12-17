// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-FIT (LEDGER SR1459): the leaf's rule in closed form (usage_core's own tests pin it through its re-exports).

use fit_core::{Costs, Need, Verdict, blocks, need_blocks, size, verdict, verdict_words};

const C: Costs = Costs { unit: 4096, per_file_blocks: 1, write_margin: 1 };

#[test]
fn fitcore_rule_closed_form() {
    let n = Need::Bytes { bytes: 4096 * 3 + 1, files: 2 };
    assert_eq!(need_blocks(C, n, 5), Some(4 + 2 + 1 + 5), "rounded up, a block a file, the write margin, the caller's");
    assert_eq!(verdict(Some(12), C, n, 5), Verdict::Fits { need: 12, free: 12, free_after: 0 });
    assert_eq!(verdict(Some(11), C, n, 5), Verdict::Short { need: 12, free: 11, short_by: 1 });
    assert_eq!(verdict(None, C, n, 5), Verdict::FreeNotRead);
    assert_eq!(verdict(Some(11), C, Need::Unknown, 0), Verdict::Unknown { free: 11 });
    assert_eq!(size(999), "999 bytes");
    assert_eq!(size(1), "1 byte");
    assert_eq!(size(4_500_000), "4.5 MB");
    assert_eq!(blocks(2, 4096), "8 KB");
    assert_eq!(verdict_words(Verdict::Short { need: 12, free: 11, short_by: 1 }, 4096).1, "This needs 49 KB. 45 KB is free: 4 KB more is needed.");
}
