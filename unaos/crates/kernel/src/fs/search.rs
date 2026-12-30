//! CHARTER: Kernel — fs-core
//!
//! SEARCH (rmbp-ledger B417 LAUNCHER; QUARRY3 B413 joins) — **find files by name.** ONE function the
//! launcher and Quarry's search field share: [`by_name`]`(prefix, limit)`.
//!
//! NAMEINDEX (B432): on a native UnaFS `/` with its name index ready, [`query`] is ONE range scan of the
//! volume's `una:fsname` index (`UnaFS::find_names`, the shared core) per keystroke — no walk, no snapshot;
//! `src=una-name-index`. The type database (`/system/filetypes`, objects not documents) and the skip list are
//! filtered from its hits. Otherwise (a FAT root, or a volume whose index the login task is still building)
//! the old BOUNDED breadth-first walk through the VFS stands: [`snapshot`] once, [`filter`] per keystroke;
//! `src=walk`.
//!
//! Matching: the LEAF, case-insensitive — a prefix of the leaf, or of a word in it (`_ - . space` split);
//! the core's `unafs::name_match` is the same rule.
use alloc::string::String;
use alloc::vec::Vec;

/// Entries a walk visits before it stops (the snapshot says `truncated`).
pub const SNAP_BUDGET: usize = 6000;
/// Directory depth below a root.
const MAX_DEPTH: usize = 10;

/// One name the walk found.
#[derive(Clone)]
pub struct Hit {
    pub path: String,
    pub dir: bool,
}

/// A walk's result: the names, and whether the budget cut it.
pub struct Snapshot {
    pub hits: Vec<Hit>,
    pub truncated: bool,
}

/// The places a search never shows: the volumes, the type registry (objects, not documents) and the kernel's own trees.
const HIDDEN: [&str; 4] = ["/volumes", type_core::TYPES_DIR, "/proc", "/dev"];

fn skip(path: &str) -> bool {
    HIDDEN.contains(&path)
}

fn join(dir: &str, name: &str) -> String {
    if dir == "/" { alloc::format!("/{}", name) } else { alloc::format!("{}/{}", dir, name) }
}

/// Who a search answers: the person logged in, else `anon` (which reads only what everyone may).
pub fn asker() -> String {
    crate::fs::pathauth::session_principal().unwrap_or_else(|| String::from("anon"))
}

/// May `who` see the name at `path` in a search? The path door's own answer (HELDHOME SR10305: a walk listed at kernel
/// authority, so names inside other people's and set-aside homes were shown). A refused folder is not walked into.
pub fn visible(mt: &crate::fs::vfs::MountTable, path: &str, who: &str) -> bool {
    mt.may_read(path, who)
}

/// Walk the names under the session home, then `/`, breadth-first, at most `budget` entries, as the person logged in.
pub fn snapshot(budget: usize) -> Snapshot {
    snapshot_from(&home_then_root(), budget, &asker())
}

/// Where a search starts: the session home, then `/`.
pub fn home_then_root() -> Vec<String> {
    let mut roots: Vec<String> = Vec::new();
    if let Some(h) = crate::prefs::home() {
        if !h.is_empty() {
            roots.push(h);
        }
    }
    roots.push(String::from("/"));
    roots
}

/// [`snapshot`] of `roots` as `who`, to the end. For a task that may wait; a window's pass takes [`Walk::step`]s.
pub fn snapshot_from(roots: &[String], budget: usize, who: &str) -> Snapshot {
    let mut w = Walk::new(roots, budget, who, false);
    let mut hits = Vec::new();
    while !w.done() {
        hits.extend(w.step());
        crate::arch::sched::yield_now();
    }
    Snapshot { hits, truncated: w.truncated }
}

/// How long one [`Walk::step`] works before it returns (one listing or one batch may run past it).
pub const STEP_MS: u64 = 8;
/// Names asked about in one hold.
const ASK_BATCH: usize = 8;
/// Steps a listing or a batch waits for a busy volume before the walk goes on without it.
const BUSY_TRIES: u32 = 20;

/// A walk that is done in short steps (HELDHOME SR10305): a window's pass runs one, draws, and comes back.
pub struct Walk {
    pub who: String,
    pub truncated: bool,
    /// The longest step so far, ms.
    pub slowest: u64,
    /// Listings and batches the walk had to go on without: the volume stayed busy. Names may be missing.
    pub missed: usize,
    /// How often the next piece was tried.
    tries: u32,
    roots: alloc::collections::VecDeque<String>,
    queue: alloc::collections::VecDeque<(String, usize)>,
    seen: alloc::collections::BTreeSet<String>,
    /// The folder being asked about: its path, its depth, its names, the next one.
    cur: Option<(String, usize, Vec<crate::fs::vfs::NameId>, usize)>,
    found: usize,
    budget: usize,
    /// Quarry's tree: the places where volumes are mounted count as folders, and the boot volume is shown its way.
    mounts: bool,
}

impl Walk {
    pub fn new(roots: &[String], budget: usize, who: &str, mounts: bool) -> Walk {
        Walk {
            who: String::from(who),
            truncated: false,
            slowest: 0,
            missed: 0,
            tries: 0,
            roots: roots.iter().cloned().collect(),
            queue: Default::default(),
            seen: Default::default(),
            cur: None,
            found: 0,
            budget,
            mounts,
        }
    }

    pub fn done(&self) -> bool {
        self.truncated || (self.cur.is_none() && self.queue.is_empty() && self.roots.is_empty())
    }

    /// Work for [`STEP_MS`]: the names found, only those `who` may read. A refused folder is not walked into.
    pub fn step(&mut self) -> Vec<Hit> {
        let t0 = crate::arch::ms();
        let mt = crate::shell::vfs_mount_table();
        let _quiet = crate::fs::pathauth::QuietDoubts::hold();
        let mut hits = Vec::new();
        while !self.done() {
            if !self.piece(&mt, &mut hits) {
                break; // busy: the same piece again in the next step
            }
            if crate::arch::ms().saturating_sub(t0) >= STEP_MS {
                break;
            }
        }
        self.slowest = self.slowest.max(crate::arch::ms().saturating_sub(t0));
        hits
    }

    /// The volume was busy. `true`: it has been tried often enough, go on without this piece.
    fn give_up(&mut self) -> bool {
        self.tries += 1;
        if self.tries < BUSY_TRIES {
            return false;
        }
        self.tries = 0;
        self.missed += 1;
        true
    }

    /// One listing, or one batch of names. `false`: the volume was busy, and the piece is still to do.
    fn piece(&mut self, mt: &crate::fs::vfs::MountTable, hits: &mut Vec<Hit>) -> bool {
        let Some((dir, depth, ents, at)) = self.cur.as_mut() else {
            match self.queue.pop_front() {
                Some((dir, depth)) => {
                    if !self.seen.contains(&dir) {
                        let ents = match mt.names_in(&dir) {
                            Ok(v) => v,
                            Err(crate::fs::vfs::VfsError::Backend(_)) => {
                                if !self.give_up() {
                                    self.queue.push_front((dir, depth));
                                    return false;
                                }
                                Vec::new()
                            }
                            Err(_) => Vec::new(), // not a folder of this volume, or gone
                        };
                        self.tries = 0;
                        let ents = as_listed(mt, &dir, self.mounts, ents);
                        self.seen.insert(dir.clone());
                        self.cur = Some((dir, depth, ents, 0));
                    }
                }
                None => {
                    if let Some(r) = self.roots.pop_front() {
                        self.queue.push_back((r, 0));
                    }
                }
            }
            return true;
        };
        let end = (*at + ASK_BATCH).min(ents.len());
        let part = &ents[*at..end];
        let Some(answers) = mt.may_read_each(dir, part, &self.who) else {
            let last = end >= ents.len();
            if !self.give_up() {
                return false;
            }
            match self.cur.as_mut() {
                Some(c) if !last => c.3 = end,
                _ => self.cur = None,
            }
            return true;
        };
        self.tries = 0;
        for (e, yes) in part.iter().zip(answers) {
            if !yes || e.name.is_empty() {
                continue;
            }
            if self.found >= self.budget {
                self.truncated = true;
                return true;
            }
            let p = join(dir, &e.name);
            let is_dir = matches!(e.kind, crate::fs::vfs::NodeKind::Dir);
            if is_dir && !skip(&p) && *depth + 1 < MAX_DEPTH {
                self.queue.push_back((p.clone(), *depth + 1));
            }
            self.found += 1;
            hits.push(Hit { path: p, dir: is_dir });
        }
        *at = end;
        if end >= ents.len() {
            self.cur = None;
        }
        true
    }
}

/// The names `v` of `dir`. `mounts`: as Quarry lists them.
fn as_listed(mt: &crate::fs::vfs::MountTable, dir: &str, mounts: bool, v: Vec<crate::fs::vfs::NameId>) -> Vec<crate::fs::vfs::NameId> {
    #[allow(unused_mut)]
    let mut v = v;
    #[cfg(feature = "quarry")]
    if mounts {
        use crate::fs::vfs::{DirEnt, NameId, NodeKind};
        let base = dir.trim_end_matches('/');
        for m in mt.prefixes() {
            let Some(head) = m.strip_prefix(base).and_then(|t| t.strip_prefix('/')).and_then(|t| t.split('/').next()).filter(|h| !h.is_empty()) else { continue };
            // the mounted volume, not the folder it covers
            match v.iter_mut().find(|e| e.name == head) {
                Some(e) => e.id = 0,
                None => v.push(NameId { name: String::from(head), kind: NodeKind::Dir, id: 0 }),
            }
        }
        let rows = v.iter().map(|e| DirEnt { name: e.name.clone(), kind: e.kind, size: 0, mtime: None }).collect();
        let shown = crate::fs::volumes::view(dir, rows, crate::fs::volumes::boot_alias_bound());
        v = shown.into_iter().map(|r| NameId { id: v.iter().find(|e| e.name == r.name).map_or(0, |e| e.id), name: r.name, kind: r.kind }).collect();
    }
    let _ = mounts;
    v
}

/// The leaf of `path`.
pub fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// How well `prefix` names `leaf`: 2 = a prefix of the leaf, 1 = a prefix of a word in it, `None` = no.
pub fn name_match(leaf: &str, prefix: &str) -> Option<u8> {
    if prefix.is_empty() {
        return None;
    }
    let lb = leaf.as_bytes();
    let pb = prefix.as_bytes();
    let at = |i: usize| lb.len() >= i + pb.len() && lb[i..i + pb.len()].eq_ignore_ascii_case(pb);
    if at(0) {
        return Some(2);
    }
    for i in 1..lb.len() {
        if matches!(lb[i - 1], b'_' | b'-' | b'.' | b' ') && at(i) {
            return Some(1);
        }
    }
    None
}

/// The snapshot's names matching `prefix`, best first (leaf prefix, then word prefix; files before
/// directories; shallower first — the walk's order), at most `limit`.
pub fn filter(snap: &[Hit], prefix: &str, limit: usize) -> Vec<Hit> {
    let mut scored: Vec<(u8, usize, &Hit)> = Vec::new();
    for (i, h) in snap.iter().enumerate() {
        if let Some(q) = name_match(leaf(&h.path), prefix) {
            let rank = q * 2 + (!h.dir) as u8;
            scored.push((rank, i, h));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(limit).map(|(_, _, h)| h.clone()).collect()
}

/// The source word the index answers under (`src=`).
pub const SRC_INDEX: &str = "una-name-index";

/// NAMEINDEX (B432): the paths whose leaf `prefix` names, best first, at most `limit`, from UnaFS's name
/// index — `None` when `/` is not a native volume with a ready index (the caller walks).
pub fn query(prefix: &str, limit: usize) -> Option<Vec<Hit>> {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        let mt = crate::shell::vfs_mount_table();
        if !mt.volume_name("/").map(|n| n == "native").unwrap_or(false) {
            return None;
        }
        let hidden = |p: &str| HIDDEN.iter().any(|s| p == *s || (p.starts_with(s) && p.as_bytes().get(s.len()) == Some(&b'/')));
        let f = find_visible(prefix, limit, &asker(), &hidden)?; // PATHAUTH3 R2.7 (SR10269): hits the session may read
        return Some(f.hits.into_iter().map(|h| Hit { path: h.path, dir: h.dir }).collect());
    }
    #[allow(unreachable_code)]
    {
        let _ = (prefix, limit);
        None
    }
}

/// The index's names for `prefix` that `who` may read and `hidden` does not name, best first, at most `limit`. Asked
/// BEFORE the cut (HELDHOME SR10305: a cut to 64 first let names a person may not see push out their own), a few names
/// to a hold, for at most [`FIND_MS`]. `None`: no ready index.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub fn find_visible(prefix: &str, limit: usize, who: &str, hidden: &dyn Fn(&str) -> bool) -> Option<::unafs::NameFind> {
    use crate::fs::unafs::{read_authz_at, with_unafs_read, ReadAuthz};
    let _quiet = crate::fs::pathauth::QuietDoubts::hold();
    let t0 = crate::arch::ms();
    let (ids, scanned) = with_unafs_read(|fs| fs.name_ids(prefix)).ok()?.ok()??;
    let mut out = ::unafs::NameFind { indexed: true, scanned, ..Default::default() };
    for part in ids.chunks(16) {
        let had = out.hits.len();
        let mut ask = || with_unafs_read(|fs| {
            out.hits.truncate(had); // a hold that met a busy disk runs again from its start
            fs.name_hits(part, prefix, limit, &mut out, &mut |fs, id, p| !hidden(p) && matches!(read_authz_at(fs, id, who, Some(p)), ReadAuthz::Permit))
        });
        let mut enough = ask();
        for _ in 0..2 {
            if enough.is_ok() {
                break;
            }
            crate::arch::sched::yield_now();
            enough = ask(); // busy: the same names again, not without them
        }
        if !matches!(enough, Ok(Ok(false))) {
            break;
        }
        if crate::arch::ms().saturating_sub(t0) >= FIND_MS {
            serial_println!("[search] index stopped at {} ms: found {} so far, of {} names", FIND_MS, out.hits.len(), ids.len());
            break;
        }
    }
    out.cut(limit);
    Some(out)
}

/// The longest one keystroke looks through the index's names.
#[cfg(any(target_arch = "aarch64", feature = "unafs"))]
pub const FIND_MS: u64 = 250;

/// Is the index the source right now (`/` native, index ready)?
pub fn indexed() -> bool {
    #[cfg(any(target_arch = "aarch64", feature = "unafs"))]
    {
        let native = crate::shell::vfs_mount_table().volume_name("/").map(|n| n == "native").unwrap_or(false);
        return native && matches!(crate::fs::unafs::with_unafs_read(|fs| fs.name_index_ready()), Ok(Ok(true)));
    }
    #[allow(unreachable_code)]
    false
}

/// **THE seam**: the paths whose leaf `prefix` names, best first, at most `limit` — the name index's one
/// range scan, else (no index) one walk. Returns the source word too.
pub fn by_name_src(prefix: &str, limit: usize) -> (Vec<String>, &'static str) {
    if let Some(h) = query(prefix, limit) {
        return (h.into_iter().map(|h| h.path).collect(), SRC_INDEX);
    }
    let s = snapshot(SNAP_BUDGET);
    (filter(&s.hits, prefix, limit).into_iter().map(|h| h.path).collect(), "walk")
}

/// [`by_name_src`] without the source word.
pub fn by_name(prefix: &str, limit: usize) -> Vec<String> {
    by_name_src(prefix, limit).0
}
