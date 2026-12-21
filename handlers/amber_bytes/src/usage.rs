// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Amber Bytes — the host face of usage_core (R139). AMBERUSAGE (SR1358): `amber usage` and `amber fit`, the host's text
//! face of `usage_core` (where a volume's space went; the check before a big job). Every number and every sentence
//! is the core's; this file opens the target, prints, and renders the core's view to a PNG.
//!
//! The outdated list is `usage_core::candidates::offered` (AMBERHOVER SR1380: only what frees something by itself).
//!
//! NOTHING IS REMOVED, by design, in this arc (the README's safety rule: a destructive verb gets its own interlock,
//! a later `--apply` arc). An image is read into RAM and mounted from the copy, so not even a mount-time repair or
//! reclaim drain can write to the person's file; a folder is walked with Matrix's `StdVolume` (the one std walker).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use unafs::{MemDevice, UnaFS};
use usage_core::candidates::{Candidate, offered, plan};
use usage_core::face::{Face, Input, Key, Mods, Target, candidate_line, paint};
use usage_core::fit::{Job, Need, fit, fit_words};
use usage_core::model::{Budget, Config, NodeKind, Usage, Who, build};
use usage_core::words;

/// What `amber usage` was asked.
#[derive(Clone, Debug)]
pub struct Opts {
    /// Levels of the tree printed.
    pub depth: usize,
    /// Children printed per folder.
    pub top: usize,
    /// "Old": not changed for this many days (None: no large-old candidates) ...
    pub old_days: Option<u64>,
    /// ... and at least this many bytes.
    pub old_min_bytes: u64,
    /// Show block counts beside the sizes.
    pub blocks: bool,
    /// Now (unix seconds): the caller's clock.
    pub now: u64,
}

/// An opened target.
pub enum Source {
    /// A UnaFS image, mounted from a copy in RAM.
    Image(Box<UnaFS<MemDevice>>),
    /// A host folder.
    Folder(PathBuf),
}

/// Open `target`: a regular file is a UnaFS image (read into RAM), a directory a host folder.
pub fn open(target: &Path) -> Result<Source, String> {
    let m = std::fs::metadata(target).map_err(|e| format!("{}: {e}", target.display()))?;
    if m.is_dir() {
        return Ok(Source::Folder(target.to_path_buf()));
    }
    let bytes = std::fs::read(target).map_err(|e| format!("{}: {e}", target.display()))?;
    let fs = UnaFS::mount(MemDevice::from_bytes(bytes)).map_err(|e| format!("{}: not a UnaFS image this build can read ({e:?})", target.display()))?;
    Ok(Source::Image(Box::new(fs)))
}

/// The usage model of an opened target.
pub fn model(src: &mut Source, o: &Opts) -> Result<Usage, String> {
    let cfg = |whole: bool, unit: u64| Config { now: o.now, old_days: o.old_days, old_min_blocks: o.old_min_bytes.div_ceil(unit.max(1)), whole_volume: whole };
    let r = match src {
        Source::Image(fs) => build(&mut usage_core::unafs_walk::UnaFsHeld::new(fs), "/", &Budget::default(), cfg(true, unafs::BLOCK_SIZE)),
        Source::Folder(p) => build(&mut matrix::StdVolume::new(p.clone()), "", &Budget::default(), cfg(false, 512)),
    };
    r.map_err(|e| format!("{e:?}"))
}

fn sz(u: &Usage, n: u64, o: &Opts) -> String {
    if o.blocks { format!("{} ({n} blocks)", words::blocks(n, u.unit())) } else { words::blocks(n, u.unit()) }
}

fn bar(n: u64, of: u64) -> String {
    let w = if of == 0 { 0 } else { ((n as u128 * 24 + of as u128 / 2) / of as u128) as usize };
    let mut s = "#".repeat(w);
    s.push_str(&".".repeat(24 - w.min(24)));
    s
}

fn tree(u: &Usage, i: usize, level: usize, of: u64, o: &Opts, out: &mut String) {
    let n = &u.nodes[i];
    let name = match n.kind {
        NodeKind::Rest { count } => words::rest(count),
        _ if n.is_trash => "Trash".to_string(),
        _ if n.name.is_empty() => if u.parts.is_some() { "/".to_string() } else { ".".to_string() },
        _ => n.name.clone(),
    };
    let mut extra = String::new();
    if n.kind == NodeKind::File && n.vers > 0 {
        let _ = write!(extra, "  (and {} kept versions: {})", n.versions.len(), sz(u, n.vers, o));
    }
    let _ = writeln!(out, "  {}{:<w$} {:>14}  {}{}", "  ".repeat(level), name, sz(u, n.blocks, o), bar(n.blocks, of), extra, w = 32usize.saturating_sub(2 * level));
    if level + 1 >= o.depth {
        return;
    }
    for &c in n.children.iter().take(o.top) {
        tree(u, c, level + 1, of, o, out);
    }
}

/// The report `amber usage` prints.
pub fn report(u: &Usage, o: &Opts) -> String {
    let mut out = String::new();
    match u.parts {
        Some(p) => {
            let _ = writeln!(out, "This disk: {}, {} used, {} free.", sz(u, p.block_count, o), sz(u, p.used, o), sz(u, p.free, o));
            let _ = writeln!(out, "Where the space is (the parts add up to the disk):");
            for (label, n) in [
                ("Files", p.files),
                ("Kept versions", p.versions),
                ("Trash", p.trash),
                ("Snapshots", p.snapshots),
                ("The file system's own share", p.overhead),
                ("Held back for safety", p.reserve),
                ("Free", p.free),
            ] {
                let _ = writeln!(out, "  {label:<30} {:>14}  {}", sz(u, n, o), bar(n, p.block_count));
            }
            let how = if p.exact { "exactly" } else { "at least: the disk is inside its safety reserve, its free space is not exact" };
            let _ = writeln!(out, "  {:<30} {:>14}  ({how})", "Together", sz(u, p.sum(), o));
        }
        None => {
            let _ = writeln!(out, "This folder: {}. {}", sz(u, u.nodes[u.root].blocks, o), words::FREE_NOT_READ);
        }
    }
    let _ = writeln!(out, "Where it went:");
    let of = u.nodes[u.root].blocks.max(1);
    tree(u, u.root, 0, of, o, &mut out);
    let c = offered(u);
    if c.is_empty() {
        let _ = writeln!(out, "Nothing here looks outdated.");
    } else {
        let _ = writeln!(out, "Outdated first (what removing each returns):");
        for (i, cd) in c.iter().enumerate() {
            let _ = writeln!(out, "  [{}] {}", i + 1, candidate_line(u, cd));
        }
        let _ = writeln!(out, "Nothing was removed. `--plan 1,2` shows what removing those would return.");
    }
    if u.listed_truncated {
        let _ = writeln!(out, "(The lists above are not complete: the walk's budget kept the largest.)");
    }
    out
}

/// The plan for the candidates numbered `picked` (1-based, as printed).
pub fn plan_report(u: &Usage, picked: &[usize], o: &Opts) -> Result<String, String> {
    let c: Vec<Candidate> = offered(u);
    let mut order = Vec::new();
    for &k in picked {
        if k == 0 || k > c.len() {
            return Err(format!("no candidate [{k}] (there are {})", c.len()));
        }
        order.push(k - 1);
    }
    let p = plan(u, &c, &order);
    let mut out = String::from("The plan (nothing is removed; each figure includes the steps before it):\n");
    for (n, (ci, cum)) in p.steps.iter().enumerate() {
        let _ = writeln!(out, "  {}. {} -> {} freed so far", n + 1, candidate_line(u, &c[*ci]), sz(u, *cum, o));
    }
    let _ = writeln!(out, "  Together: {}.", sz(u, p.total, o));
    if !p.unsure.is_empty() {
        let _ = writeln!(out, "  Not counted: {} step(s) a snapshot may keep.", p.unsure.len());
    }
    if !p.irreversible.is_empty() {
        let list: Vec<String> = p.irreversible.iter().map(|ci| (order.iter().position(|x| x == ci).unwrap_or(0) + 1).to_string()).collect();
        let _ = writeln!(out, "  Cannot be undone: step {}.", list.join(", "));
    }
    Ok(out)
}

/// `amber fit`: the check before a job of `need_bytes` in `files` new files.
pub fn fit_report(u: Option<&Usage>, free_bytes: Option<u64>, need: Option<(u64, u64)>, margin_blocks: u64, other_volume: bool, who: Who) -> String {
    let costs = u.map(|u| u.costs).unwrap_or(usage_core::Costs { unit: 1, per_file_blocks: 0, write_margin: 0 });
    let free = match (free_bytes, u.and_then(|u| u.totals)) {
        (Some(b), _) => Some(b / costs.unit.max(1)),
        (None, Some(t)) => Some(t.free),
        (None, None) => None,
    };
    let job = Job { need: need.map_or(Need::Unknown, |(bytes, files)| Need::Bytes { bytes, files }), margin_blocks, other_volume, who };
    let w = fit_words(&fit(free, costs, u, &job));
    let mut out = format!("{}\n{}\n", w.title, w.body);
    for l in &w.options {
        let _ = writeln!(out, "  - {l}");
    }
    if let Some(e) = &w.enough {
        let _ = writeln!(out, "{e}");
    }
    out
}

fn centre(f: &Face, path: &str) -> Option<(i32, i32)> {
    f.cells()
        .iter()
        .filter(|c| matches!(c.item.target, Target::Node(_)) && f.path_of(c.item.target) == Some(path))
        .max_by_key(|c| c.cell.depth)
        .map(|c| c.cell.rect.centre())
}

/// Drive the core's view with a script and paint it: `;`-separated steps `open:PATH` (double click), `select:PATH`,
/// `add:PATH` (Cmd-click), `point:PATH`, `key:c|m|h|v|back|esc|enter`. A Delete is not a step: nothing is removed.
pub fn picture(u: Usage, script: &str, w: i32, h: i32) -> Result<Vec<u8>, String> {
    let mut f = Face::new(u, w, h);
    for step in script.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (verb, arg) = step.split_once(':').ok_or_else(|| format!("bad step {step:?}"))?;
        let at = |f: &Face| centre(f, arg).ok_or_else(|| format!("{arg}: not on screen"));
        match verb {
            "open" => {
                let (x, y) = at(&f)?;
                f.input(Input::Press { x, y, clicks: 2, mods: Mods::default() });
            }
            "select" | "add" => {
                let (x, y) = at(&f)?;
                f.input(Input::Press { x, y, clicks: 1, mods: Mods { shift: false, cmd: verb == "add" } });
            }
            "point" => {
                let (x, y) = at(&f)?;
                f.input(Input::Move { x, y });
            }
            "key" => {
                let k = match arg {
                    "back" => Key::Back,
                    "esc" => Key::Esc,
                    "enter" => Key::Enter,
                    c if c.chars().count() == 1 => Key::Char(c.chars().next().unwrap_or(' ')),
                    _ => return Err(format!("bad key {arg:?}")),
                };
                f.input(Input::Key(k, Mods::default()));
            }
            _ => return Err(format!("bad step {step:?}")),
        }
    }
    let px = paint(&f, None);
    let mut e = pixel_core::png::encode::PngEncoder::new_rgba(w as u32, h as u32).map_err(|e| format!("{e:?}"))?;
    let (mut out, mut piece) = (Vec::new(), Vec::new());
    for row in px.chunks(w as usize * 4) {
        e.push_row(row).map_err(|e| format!("{e:?}"))?;
        while e.next_piece(&mut piece) {
            out.extend_from_slice(&piece);
        }
    }
    e.finish().map_err(|e| format!("{e:?}"))?;
    while e.next_piece(&mut piece) {
        out.extend_from_slice(&piece);
    }
    Ok(out)
}
