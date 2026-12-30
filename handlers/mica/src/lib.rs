// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Mica — CODEX §2's **Ledger** (structured data). UNAOSVOLUME (rmbp-ledger B427): the jobs live on the UnaOS
//! volume, one file per record under `/jobs`, their fields TYPED attributes (`job:*`, `jobs_core`), and Mica is
//! the ONLY writer (R79: one store, one writer; the kernel reads `/jobs` through its VFS). The git text —
//! `docs/dev/STATUS.tsv`, the ledgers' status cells — is the volume's EXPORT, byte-identical to what
//! `tools/status-check.py` reads, so the gate keeps running on the export until UnaOS runs it.
//!
//! The verbs (`mica jobs …`, `src/main.rs`): build, add, cite, verify, list, query, export, witness.
//! Design: `docs/dev/evidence/rmbp-1005/unaosvolume.md`.

use anyhow::{Result, anyhow, bail};
use jobs_core::{self as jc, Kind, Record};
use std::path::Path;
use unafs::{BlockDevice, UnaFS};

// SELFSTAGE (LEDGER SR2226): reading the git text and the flights, and filling a volume, is one code with the card's builder.
use unafs_stage::jobs::read_record;
pub use unafs_stage::host::{flight_files, flight_files_of, flight_md, owed_from_repo, verify, verify_all, witness, witness_on};
pub use unafs_stage::jobs::{Sources, Witness, load, mem_volume, mkdirs, populate, read_owed, size_mb_for, store, write_owed};

fn fe<E: core::fmt::Debug>(e: E) -> anyhow::Error {
    anyhow!("unafs: {e:?}")
}

/// VIEW (JOBSUI, rmbp-ledger B511) — Mica's Jobs view: the counts at the top, the queue's open items by rank below
/// (name, track, status, the flight that last touched it). The SAME `jobs_core` shape the kernel draws (the `jobs`
/// verb, Quarry's status line under `/jobs`); `track` narrows the items to one queue, `n` caps them.
pub fn view_lines(records: &[Record], track: Option<&str>, n: usize) -> Vec<String> {
    let c = jc::census(records);
    let mut out = vec![jc::counts_line(Some([c.records as u64, c.claims as u64, c.ledger as u64, c.queue as u64]))];
    let rank = |t: &str| jc::QUEUES.iter().position(|(q, _)| *q == t).unwrap_or(usize::MAX);
    let mut items: Vec<&Record> = records
        .iter()
        .filter(|r| r.kind == Kind::Queue && track.is_none_or(|t| r.track == t) && jc::shown_open(r.get(jc::K_STATUS), &r.body))
        .collect();
    items.sort_by_key(|r| (rank(&r.track), r.seq));
    for (i, r) in items.iter().take(n).enumerate() {
        let flight = jc::last_flight(r.get(jc::K_FLIGHT), &r.body);
        out.push(jc::item_row(i + 1, &jc::queue_name(&r.id).1, &r.track, r.get(jc::K_STATUS), &flight));
    }
    out
}

/// QUERY: `status=confirmed flight=f24` (or UnaFS syntax) over the volume's index → the matching records' paths.
pub fn query<D: BlockDevice>(fs: &mut UnaFS<D>, q: &str) -> Result<Vec<String>> {
    let text = jc::query_text(q).map_err(|e| anyhow!(e))?;
    let hits = fs.query(&text).map_err(fe)?;
    let mut out: Vec<String> =
        hits.into_iter().map(|h| h.path).filter(|p| p.starts_with(jc::ROOT)).collect();
    out.sort();
    Ok(out)
}

/// ADD a claim: the next `ST<n>`, status `open` (a claim is born open; `cite` moves it).
pub fn add_claim<D: BlockDevice>(fs: &mut UnaFS<D>, claim: &str, set_by: &str, refs: &str) -> Result<Record> {
    if claim.is_empty() || set_by.is_empty() || claim.contains(['\t', '\n']) || set_by.contains(['\t', '\n']) {
        bail!("a claim and a set-by are required, without tabs or newlines");
    }
    let all = load(fs)?;
    let id = jc::next_claim_id(&all);
    let seq = all.iter().filter(|r| r.kind == Kind::Claim).map(|r| r.seq).max().unwrap_or(0) + 1;
    let mut r = Record::new(Kind::Claim, &id, "", seq, claim.to_string());
    r.set(jc::K_STATUS, "open");
    r.set(jc::K_SET_BY, set_by);
    r.set(jc::K_REFS, refs);
    store(fs, &r)?;
    fs.commit().map_err(fe)?;
    Ok(r)
}

/// CITE a claim on the volume: the gate's rules first (`jobs_core::cite`), the line verified on the flight's capture.
pub fn cite_claim<D: BlockDevice>(
    repo: &Path,
    fs: &mut UnaFS<D>,
    id: &str,
    status: &str,
    flight: &str,
    line: &str,
    set_by: &str,
) -> Result<Record> {
    let path = format!("{}/{}/{}", jc::ROOT, jc::STATUS_DIR, id);
    let ino = fs.resolve_path(&path).map_err(|_| anyhow!("{path}: no such claim"))?;
    let mut r = read_record(fs, ino)?.ok_or_else(|| anyhow!("{path}: not a job record"))?;
    let mut probe = r.clone();
    probe.set(jc::K_FLIGHT, flight);
    probe.set(jc::K_LINE, line);
    let verified = verify(repo, &probe).unwrap_or(true);
    jc::cite(&mut r, status, flight, line, verified, set_by).map_err(|e| anyhow!("{id}: {e}"))?;
    store(fs, &r)?;
    fs.commit().map_err(fe)?;
    Ok(r)
}

// ── JOBSNEXT (rmbp-ledger B506): next / cut / land / owed ──────────────────────────────────────────────────────
// Peter, 2026-10-07: "why do i have to tell you that there's more to do after every single boot". The ranking is
// `jobs_core::rank_next` (the kernel's `jobs next` calls the same function); Mica adds the repo's halves: the
// flight's §3 from `docs/dev/evidence/**/FLIGHT<n>.md`, the brief path, and the writes (`/jobs/owed`, cut, land).

/// The brief an arc has: `docs/dev/evidence/**/<NAME>.md` (case-insensitive stem), repo-relative, newest folder first.
pub struct Briefs(Vec<(String, String)>);

impl Briefs {
    pub fn index(repo: &Path) -> Briefs {
        fn rec(repo: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    rec(repo, &p, out);
                } else if let Some(stem) = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(".md")) {
                    let rel = p.strip_prefix(repo).unwrap_or(&p).to_string_lossy().to_string();
                    out.push((stem.to_ascii_uppercase(), rel));
                }
            }
        }
        let mut v = Vec::new();
        rec(repo, &repo.join("docs/dev/evidence"), &mut v);
        v.sort_by(|a, b| b.1.cmp(&a.1));
        Briefs(v)
    }
    pub fn get(&self, name: &str) -> &str {
        if name.is_empty() {
            return "";
        }
        self.0.iter().find(|(s, _)| s == &name.to_ascii_uppercase()).map(|(_, p)| p.as_str()).unwrap_or("")
    }
}

/// `mica jobs next`: the header and the ranked rows (the same `jobs_core` lines the kernel prints, plus the brief).
pub fn next_lines(records: &[Record], flight: &str, owed: &[String], track: &str, n: usize, briefs: &Briefs) -> Vec<String> {
    let ranked = jc::rank_next(records, owed, track, n);
    let mut out = vec![jc::next_header(records, &ranked, flight, owed.len(), track)];
    for (k, t) in ranked.iter().enumerate() {
        out.push(jc::next_row(records, k + 1, t, briefs.get(&t.name)));
    }
    out
}

/// Find one record by id (`<id>` or `<track>/<id>`; a claim by `ST<n>`). Refuses an id two tracks share.
pub fn find<D: BlockDevice>(fs: &mut UnaFS<D>, want: &str, track: &str) -> Result<Record> {
    let (t, id) = want.split_once('/').unwrap_or((track, want));
    let all = load(fs)?;
    let hits: Vec<&Record> = all.iter().filter(|r| r.id == id && (t.is_empty() || r.track == t || r.kind == Kind::Claim)).collect();
    match hits.as_slice() {
        [r] => Ok((*r).clone()),
        [] => bail!("{want}: no such job (track {})", if t.is_empty() { "any" } else { t }),
        _ => bail!("{want}: {} records carry this id — name it <track>/<id>", hits.len()),
    }
}

/// CUT: the executor's cut — `job:status=open`, `job:arc`, `job:branch` (a cut item leaves `next`).
pub fn cut<D: BlockDevice>(fs: &mut UnaFS<D>, want: &str, track: &str, arc: &str, branch: &str) -> Result<Record> {
    if branch.is_empty() || branch.contains(['\t', '\n']) || arc.contains(['\t', '\n']) {
        bail!("cut needs --branch <executor branch> (and an --arc without tabs)");
    }
    let mut r = find(fs, want, track)?;
    if r.kind == Kind::Claim {
        bail!("{}: a claim is cited, not cut", r.id);
    }
    r.set(jc::K_STATUS, "open");
    if !arc.is_empty() {
        r.set(jc::K_ARC, arc);
    }
    r.set(jc::K_BRANCH, branch);
    store(fs, &r)?;
    fs.commit().map_err(fe)?;
    Ok(r)
}

/// LAND: the hand-back — `job:status` (the closed set) and `job:tip`. The row's TEXT is untouched, so the ledger
/// cell and STATUS.tsv still come from `export` (the gate reads the export).
pub fn land<D: BlockDevice>(fs: &mut UnaFS<D>, want: &str, track: &str, status: &str, tip: &str) -> Result<Record> {
    if !jc::status_ok(status) || status == "-" {
        bail!("status '{status}' not in {}", jc::STATUSES[..jc::STATUSES.len() - 1].join("/"));
    }
    if tip.len() < 7 || !tip.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("--tip '{tip}' is not a commit sha");
    }
    let mut r = find(fs, want, track)?;
    if r.kind == Kind::Claim {
        bail!("{}: a claim is cited (`mica jobs cite`), not landed", r.id);
    }
    r.set(jc::K_STATUS, status);
    r.set(jc::K_TIP, tip);
    store(fs, &r)?;
    fs.commit().map_err(fe)?;
    Ok(r)
}
