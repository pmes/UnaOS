// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE FIT CHECK (R141 point 2, "be helpful!") on a core-only volume: every verdict a closed form, every sentence a
//! person reads pinned (R6: sizes and plain words, never blocks). Blocks are 1 MB here so the words read naturally.

use usage_core::fit::{Job, Need, OptionKind, Verdict, fit, fit_words, need_blocks};
use usage_core::held::{Costs, Facts, MemHeld, Totals, Version};
use usage_core::model::{Budget, Config, Usage, Who, build};
use usage_core::{Blocks, candidates};

const NOW: u64 = 1_800_000_000;
const DAY: u64 = 86_400;
const MB: u64 = 1_000_000;
const PLAIN: Costs = Costs { unit: MB, per_file_blocks: 0, write_margin: 0 };

fn vol(costs: Costs) -> MemHeld {
    let mut m = MemHeld::new(costs);
    m.totals = Some(Totals { block_count: 10_000, free: 1_000, reserve: 100 });
    m.home_list = vec!["/home/a".into()];
    m.file("/home/a/notes.txt", 0, 10, 10 * MB, NOW - DAY);
    let f = m.facts_mut("/home/a/notes.txt").unwrap();
    f.versions = vec![
        Version { seq: 1, mtime: NOW - 400 * DAY, size: 300 * MB, kept: 300, runs: vec![(100, 300)] },
        Version { seq: 2, mtime: NOW - 30 * DAY, size: 200 * MB, kept: 200, runs: vec![(400, 200)] },
    ];
    m.file("/home/a/films/holiday.mp4", 1_000, 1_000, 1_000 * MB, NOW - 3 * 365 * DAY);
    m.file("/home/a/films/new.mp4", 3_000, 600, 600 * MB, NOW - 2 * DAY);
    m.file("/home/a/.Trash/old.iso", 4_000, 900, 900 * MB, NOW - 500 * DAY);
    m.facts_mut("/home/a/.Trash/old.iso").unwrap().trashed_at = Some(NOW - 12 * DAY);
    m.meta = 5;
    m
}

fn usage(costs: Costs) -> Usage {
    let cfg = Config { now: NOW, old_days: Some(365), old_min_blocks: 500, whole_volume: true };
    build(&mut vol(costs), "/", &Budget::default(), cfg).unwrap()
}

fn job(mb: u64, who: Who) -> Job {
    Job { need: Need::Bytes { bytes: mb * MB, files: 1 }, margin_blocks: 0, other_volume: false, who }
}

#[test]
fn fits_exactly() {
    let u = usage(PLAIN);
    let a = fit(Some(1_000), PLAIN, Some(&u), &job(1_000, Who::Person));
    assert_eq!(a.verdict, Verdict::Fits { need: 1_000, free: 1_000, free_after: 0 });
    let w = fit_words(&a);
    assert_eq!(w.title, "There is room for this.");
    assert_eq!(w.body, "This needs 1 GB. 1 GB is free; 0 bytes will be left.");
    assert!(w.options.is_empty() && w.enough.is_none());
}

#[test]
fn short_by_one_block_takes_the_trash_first() {
    let u = usage(PLAIN);
    let a = fit(Some(1_000), PLAIN, Some(&u), &job(1_001, Who::Person));
    assert_eq!(a.verdict, Verdict::Short { need: 1_001, free: 1_000, short_by: 1 });
    assert_eq!(a.smallest, Some(vec![0]));
    let w = fit_words(&a);
    assert_eq!(w.body, "This needs 1 GB. 1 GB is free: 1 MB more is needed.");
    assert_eq!(
        w.options,
        vec![
            "Empty the Trash: frees 900 MB. This cannot be undone.",
            "Remove the 2 oldest kept versions: frees 500 MB. The oldest was replaced 13 months ago. This cannot be undone.",
            "Move \u{201c}holiday.mp4\u{201d} to the Trash and empty it: frees 1 GB. Not changed for 3 years.",
        ]
    );
    assert_eq!(w.enough.as_deref(), Some("Emptying the Trash frees 900 MB, enough on its own."));
}

#[test]
fn one_option_alone_suffices() {
    let u = usage(PLAIN);
    let a = fit(Some(1_000), PLAIN, Some(&u), &job(1_800, Who::Person));
    assert_eq!(a.smallest, Some(vec![0]));
    assert_eq!(a.smallest_frees, 900);
}

#[test]
fn the_smallest_pair_keeps_only_the_versions_it_needs() {
    let u = usage(PLAIN);
    let a = fit(Some(1_000), PLAIN, Some(&u), &job(2_200, Who::Person)); // short 1200: Trash 900 + the oldest version 300
    assert_eq!(a.smallest, Some(vec![0, 1]));
    assert_eq!(a.smallest_frees, 1_200);
    assert!(matches!(a.options[1].kind, OptionKind::KeptVersions { count: 1, .. }));
    let w = fit_words(&a);
    assert_eq!(
        w.enough.as_deref(),
        Some("Emptying the Trash and removing the oldest kept version together free 1.2 GB, enough for this.")
    );
    assert_eq!(w.options[1], "Remove the oldest kept version: frees 300 MB. The oldest was replaced 13 months ago. This cannot be undone.");
}

#[test]
fn nothing_suffices_says_how_much_is_still_missing() {
    let u = usage(PLAIN);
    // Everything removable: Trash 900 + versions 500 + the old film 1000 = 2400; short 5000.
    let a = fit(Some(1_000), PLAIN, Some(&u), &job(6_000, Who::Person));
    assert_eq!(a.missing_after_all, Some(2_600));
    assert_eq!(a.smallest, None);
    assert_eq!(fit_words(&a).enough.as_deref(), Some("Nothing here frees enough: 2.6 GB would still be missing. This will not fit here."));
    let mut j = job(6_000, Who::Person);
    j.other_volume = true;
    let b = fit(Some(1_000), PLAIN, Some(&u), &j);
    let w = fit_words(&b);
    assert_eq!(w.options.last().map(String::as_str), Some("Use another disk."));
    assert_eq!(w.enough.as_deref(), Some("Nothing here frees enough: 2.6 GB would still be missing. Use another disk."));
}

#[test]
fn unknown_size_and_unread_free_space() {
    let u = usage(PLAIN);
    let j = Job { need: Need::Unknown, margin_blocks: 0, other_volume: false, who: Who::Person };
    let a = fit(Some(1_000), PLAIN, Some(&u), &j);
    assert_eq!(a.verdict, Verdict::Unknown { free: 1_000 });
    assert_eq!(a.options.len(), 3, "the options are offered all the same");
    let w = fit_words(&a);
    assert_eq!(w.title, "The size of this is not known in advance.");
    assert_eq!(w.body, "1 GB is free. If it runs out, the job stops and says how far it got.");
    let b = fit(None, PLAIN, None, &job(10, Who::Person));
    assert_eq!(b.verdict, Verdict::FreeNotRead);
    assert_eq!(fit_words(&b).body, "This computer's free space was not read.");
}

/// R4: what the file system charges comes from its adapter. UnaFS-like charges (one block per file, one block of
/// margin) turn an exact fit into a shortfall of two.
#[test]
fn the_file_systems_charges_change_the_answer() {
    let unafs_like = Costs { unit: MB, per_file_blocks: 1, write_margin: 1 };
    assert_eq!(need_blocks(PLAIN, &job(1_000, Who::Person)), Some(1_000));
    assert_eq!(need_blocks(unafs_like, &job(1_000, Who::Person)), Some(1_002));
    let u = usage(unafs_like);
    let a = fit(Some(1_000), unafs_like, Some(&u), &job(1_000, Who::Person));
    assert_eq!(a.verdict, Verdict::Short { need: 1_002, free: 1_000, short_by: 2 });
}

/// R5 / R141: a job no person is at the controls of is never offered kept versions; it is told what they hold.
#[test]
fn an_unattended_job_is_never_offered_kept_versions() {
    let u = usage(PLAIN);
    for who in [Who::Unattended, Who::System] {
        let a = fit(Some(1_000), PLAIN, Some(&u), &job(2_200, who));
        assert!(!a.options.iter().any(|o| matches!(o.kind, OptionKind::KeptVersions { .. })), "{who:?}");
        assert_eq!(a.versions_held, 500);
        assert_eq!(a.smallest, Some(vec![0, 1]), "the Trash and the old film");
        let w = fit_words(&a);
        assert!(w.options.iter().all(|l| !l.starts_with("Remove the")));
        assert_eq!(w.options.last().map(String::as_str), Some("Kept versions hold 500 MB; a person can free them."));
        assert_eq!(w.enough.as_deref(), Some("Emptying the Trash and removing \u{201c}holiday.mp4\u{201d} together free 1.9 GB, enough for this."));
    }
}

#[test]
fn no_word_a_person_reads_names_the_machinery() {
    let u = usage(PLAIN);
    let mut lines = Vec::new();
    for mb in [10, 1_000, 1_001, 2_200, 6_000] {
        for who in [Who::Person, Who::Unattended] {
            let w = fit_words(&fit(Some(1_000), PLAIN, Some(&u), &job(mb, who)));
            lines.push(w.title);
            lines.push(w.body);
            lines.extend(w.options);
            lines.extend(w.enough);
        }
    }
    // The view's own words: every cell and row label in each variant, the list, the status line.
    let mut f = usage_core::face::Face::new(u.clone(), 800, 500);
    for _ in 0..3 {
        lines.push(f.status());
        lines.push(f.crumbs());
        lines.extend(f.rows().iter().map(|r| r.label.clone()));
        lines.extend(f.cells().iter().map(|c| c.item.label.clone()));
        lines.extend(f.pane_lines());
        f.input(usage_core::face::Input::Key(usage_core::face::Key::Char('h'), usage_core::face::Mods::default()));
    }
    assert!(lines.iter().any(|l| l == "Held back for safety"), "the read includes the parts' labels");
    for c in candidates(&u) {
        lines.push(usage_core::face::candidate_line(&u, &c));
    }
    for l in &lines {
        let low = l.to_lowercase();
        for bad in ["block", "inode", "reserve", "overhead", "seq"] {
            assert!(!low.contains(bad), "{bad:?} in {l:?}");
        }
    }
    assert!(lines.len() > 30);
}

#[test]
fn the_host_shape_counts_without_runs() {
    let mut m = MemHeld::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 });
    m.counted("/a/one", 8, 4096, NOW);
    m.put("/a/link", Facts { id: 0, kind: matrix_core::Kind::File, mtime: NOW, size: 4096, own: Blocks::Count(8), versions: vec![], trashed_at: None, link_id: Some(77) });
    m.put("/b/link", Facts { id: 0, kind: matrix_core::Kind::File, mtime: NOW, size: 4096, own: Blocks::Count(8), versions: vec![], trashed_at: None, link_id: Some(77) });
    let cfg = Config { now: NOW, old_days: None, old_min_blocks: 0, whole_volume: false };
    let u = build(&mut m, "/", &Budget::default(), cfg).unwrap();
    assert_eq!(u.nodes[u.root].blocks, 16, "a hard link counted once");
    assert!(u.parts.is_none());
}
