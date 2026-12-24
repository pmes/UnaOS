// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Two counted trees compared (MATRIX-TRASH-BYSIZE, LEDGER SR1857).

use usage_core::model::Usage;

/// All that a tree says, without where in memory it says it.
pub fn says(u: &Usage) -> Vec<String> {
    fn node(u: &Usage, i: usize, out: &mut Vec<String>) {
        let mut n = u.nodes[i].clone();
        let kids = std::mem::take(&mut n.children);
        n.parent = None;
        out.push(format!("{n:?}"));
        kids.into_iter().for_each(|k| node(u, k, out));
    }
    let mut out = Vec::new();
    node(u, u.root, &mut out);
    let mut v: Vec<String> = u.vfiles.iter().map(|f| format!("{f:?}")).collect();
    v.sort();
    let mut d: Vec<String> = u.trash_dirs.iter().map(|f| format!("{f:?}")).collect();
    d.sort();
    out.extend(v.into_iter().chain(d));
    out.extend(u.trash_items.iter().map(|t| format!("{t:?}")));
    // Where an old file's blocks lie is read only where there are snapshots, and there are none here.
    out.extend(u.old.iter().map(|t| format!("{:?}", usage_core::model::OldFile { runs: vec![], ..t.clone() })));
    out.push(format!("{:?} {:?} {}", u.parts, u.totals, u.entries));
    out
}

pub fn same(a: &Usage, b: &Usage, what: &str) {
    let (a, b) = (says(a), says(b));
    if let Some(i) = (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i)) {
        panic!("{what}\nmended: {:?}\nwalked: {:?}", a.get(i), b.get(i));
    }
}
