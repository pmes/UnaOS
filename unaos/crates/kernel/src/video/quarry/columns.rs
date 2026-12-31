// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Matrix — kernel-by-ruling R50
//!
//! QUARRY2 (rmbp-ledger B336) — the list view's COLUMNS and its SORT. Quarry is the Finder by ruling
//! (R50); what a Finder's list shows about a file is the Finder's business, and it is done here.
//!
//! * **TYPE** — the file's type, by its short name (`una:description` of `/system/filetypes/<mime>`, else the
//!   builtin association row: `Markdown`, `PNG image`). The type is `fs::filetype`'s: the `una:type`
//!   attribute on a volume that takes attributes (UnaFS), else the one extension table, else the sniff
//!   (only for a name the table does not know, at most [`SNIFF_CAP`] per listing, so a navigation never
//!   reads every file of a big directory). No store of its own (R79).
//! * **ORIGIN** — in the session user's Trash only: where the item was trashed from, read from
//!   `fs::trash::entries()` (TRASHTIME's `una:trash-origin` attribute on UnaFS, the `.index` on FAT).
//! * **The widths and the sort are a preference** — Principia's store through the kernel prefs path
//!   (`prefs::get/set`, namespace [`NS`]). A change is LATCHED and written on Quarry's service pass
//!   ([`service`]), never in the click router: a save is a file write.
//! * **The sort** — a header click on NAME / SIZE / MODIFIED / TYPE sorts by that column, a second
//!   click on the same column reverses it, and the header carries a chevron (`^` ascending, `v`
//!   descending). Folders stay first in either direction. The sort is STABLE (`slice::sort_by`, a merge
//!   sort): rows whose keys tie keep the order they had.
//!
//! The per-row facts live in [`COLS`] beside the model (lock order: `MODEL` then `COLS`, everywhere),
//! each tagged with the row's name so a list another path replaced (the fixtures assign `m.list`
//! directly) paints a dash rather than another file's type.
//!
//! Keys (list focus): `s` cycles the sort column, `[` / `]` narrow / widen the sorted column (TYPE when
//! sorting by name, which has no width of its own).
//!
//! Witness: `:: QUARRY2: columns=type,origin sort=name|size|mtime|type types=+markdown,+json
//! gif_frames=<n|skip> -> PASS ::` (`tests quarry2`, [`selftest`]).
//!
//! Design: `docs/dev/evidence/rmbp-1005/QUARRY2.md`.

use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering as CmpOrd;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use super::{fill, join, mtime_field, size_field, text, theme, DirEnt, Geom, Model, NodeKind, Rect, VfsTime, MODEL, PAD};
use crate::fs::pathauth::Actor;
use crate::fs::vfs::{AttrValue, VfsError, KERNEL_PRINCIPAL};

/// The preference namespace.
pub const NS: &str = "quarry";
/// Files the listing may sniff per directory read (names the extension table does not know).
pub const SNIFF_CAP: usize = 32;
/// Width bounds, in glyph columns.
const W_MIN: usize = 4;
const W_MAX: usize = 64;
/// The name column never shrinks below these to make room (size/modified, then the wide columns).
const NAME_FLOOR_SIZE: usize = 12;
const NAME_FLOOR_MOD: usize = 7;
const NAME_FLOOR_WIDE: usize = 16;

/// A list column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Col {
    Name,
    Size,
    Modified,
    Type,
    Origin,
}

impl Col {
    fn label(self) -> &'static str {
        match self {
            Col::Name => "NAME",
            Col::Size => "SIZE",
            Col::Modified => "MODIFIED",
            Col::Type => "TYPE",
            Col::Origin => "ORIGIN",
        }
    }
    fn pref_key(self) -> &'static str {
        match self {
            Col::Name => "col.name",
            Col::Size => "col.size",
            Col::Modified => "col.modified",
            Col::Type => "col.type",
            Col::Origin => "col.origin",
        }
    }
    fn sort_key(self) -> Option<SortKey> {
        match self {
            Col::Name => Some(SortKey::Name),
            Col::Size => Some(SortKey::Size),
            Col::Modified => Some(SortKey::Mtime),
            Col::Type => Some(SortKey::Type),
            Col::Origin => None,
        }
    }
}

/// What the list is sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Mtime,
    Type,
}

impl SortKey {
    pub const ALL: [SortKey; 4] = [SortKey::Name, SortKey::Size, SortKey::Mtime, SortKey::Type];
    pub fn name(self) -> &'static str {
        match self {
            SortKey::Name => "name",
            SortKey::Size => "size",
            SortKey::Mtime => "mtime",
            SortKey::Type => "type",
        }
    }
    fn parse(s: &str) -> Option<SortKey> {
        SortKey::ALL.iter().copied().find(|k| k.name() == s)
    }
    fn col(self) -> Col {
        match self {
            SortKey::Name => Col::Name,
            SortKey::Size => Col::Size,
            SortKey::Mtime => Col::Modified,
            SortKey::Type => Col::Type,
        }
    }
    fn next(self) -> SortKey {
        match self {
            SortKey::Name => SortKey::Size,
            SortKey::Size => SortKey::Mtime,
            SortKey::Mtime => SortKey::Type,
            SortKey::Type => SortKey::Name,
        }
    }
}

/// Column widths in glyph columns (the name column takes what is left).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Widths {
    pub size: usize,
    pub modified: usize,
    pub ty: usize,
    pub origin: usize,
}

pub const DEFAULT_WIDTHS: Widths = Widths { size: 9, modified: 16, ty: 12, origin: 28 };

impl Widths {
    fn of(&self, c: Col) -> usize {
        match c {
            Col::Name => 0,
            Col::Size => self.size,
            Col::Modified => self.modified,
            Col::Type => self.ty,
            Col::Origin => self.origin,
        }
    }
    fn set(&mut self, c: Col, w: usize) {
        let w = w.clamp(W_MIN, W_MAX);
        match c {
            Col::Name => {}
            Col::Size => self.size = w,
            Col::Modified => self.modified = w,
            Col::Type => self.ty = w,
            Col::Origin => self.origin = w,
        }
    }
}

/// One row's derived facts, tagged with the row's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowMeta {
    pub name: String,
    pub mime: String,
    pub type_name: String,
    pub origin: Option<String>,
    /// ATTRCOLUMNS (B402): this row's value for each of the folder's attribute columns, in view order.
    pub cells: Vec<super::attrcols::Cell>,
    /// QUARRYIO (B660): not yet read for the current listing — the facts pass fills it; the painter draws what is
    /// here (the previous listing's facts for the same name, else `...`).
    pub pending: bool,
}

/// The column state beside the model.
pub struct ColState {
    pub meta: Vec<RowMeta>,
    pub key: SortKey,
    pub desc: bool,
    pub widths: Widths,
    pub trash: bool,
    loaded: bool,
    /// QUARRYIO (B660): the folder `meta` was built for (a relist of the same folder keeps its facts on the glass).
    dir: String,
}

pub static COLS: crate::sync::Mutex<ColState> = crate::sync::Mutex::new(ColState {
    meta: Vec::new(),
    key: SortKey::Name,
    desc: false,
    widths: DEFAULT_WIDTHS,
    trash: false,
    loaded: false,
    dir: String::new(),
});

/// A change to persist on the next service pass.
static PERSIST: AtomicBool = AtomicBool::new(false);

/// Read the widths and the sort from the preference store once per boot (`prefs::get` does no I/O).
fn load(st: &mut ColState) {
    if st.loaded {
        return;
    }
    st.loaded = true;
    for c in [Col::Size, Col::Modified, Col::Type, Col::Origin] {
        if let Some(w) = crate::prefs::get(NS, c.pref_key()).and_then(|v| v.as_int()) {
            st.widths.set(c, w.max(0) as usize);
        }
    }
    if let Some(k) = crate::prefs::get(NS, "sort.key").and_then(|v| v.as_str().and_then(SortKey::parse)) {
        st.key = k;
    }
    if let Some(d) = crate::prefs::get(NS, "sort.desc").and_then(|v| v.as_bool()) {
        st.desc = d;
    }
}

/// Write the widths and the sort (only changed keys are re-saved by `prefs::set`). Quarry's service
/// pass — chained from `live::service`, never from a router.
pub fn service() {
    facts_step(); // QUARRYIO (B660), SR11068: the listing's facts, a few rows at a time, read by a task of its own with no Quarry lock held
    super::attrcols::service(); // ATTRCOLUMNS (B402): the listed folder's facts, a few files a pass
    super::folderview::service(); // FOLDERVIEW (B424): the View menu's latch, the window frame, the folder's latched view write
    if !PERSIST.swap(false, Ordering::AcqRel) {
        return;
    }
    #[cfg(all(feature = "wc", feature = "unafs", feature = "witness", target_arch = "x86_64"))]
    let _stay = super::livedir::savewit::Stay::new();
    let (w, key, desc) = {
        let st = COLS.lock();
        (st.widths, st.key, st.desc)
    };
    use crate::prefs::PrefValue;
    let mut ok = 0usize;
    for c in [Col::Size, Col::Modified, Col::Type, Col::Origin] {
        ok += crate::prefs::set(NS, c.pref_key(), PrefValue::Int(w.of(c) as i64)).is_ok() as usize;
    }
    ok += crate::prefs::set(NS, "sort.key", PrefValue::Str(String::from(key.name()))).is_ok() as usize;
    ok += crate::prefs::set(NS, "sort.desc", PrefValue::Bool(desc)).is_ok() as usize;
    serial_println!(
        "[quarry2] prefs ns={} size={} modified={} type={} origin={} sort={} desc={} ok={}/6",
        NS, w.size, w.modified, w.ty, w.origin, key.name(), desc as u8, ok
    );
}

// ── Layout ──────────────────────────────────────────────────────────────────────────────────────

/// Where each visible column sits. `cols` is in display order (NAME first, implicitly).
pub(super) struct Cols {
    pub name_x: usize,
    pub name_cols: usize,
    /// `(column, x, width in glyph columns)`.
    pub cols: Vec<(Col, usize, usize)>,
    pub clip: usize,
    pub cell_w: usize,
    /// ATTRCOLUMNS (B402): the attribute columns that fit, `(view index, x, width in glyph columns)`.
    pub attrs: Vec<(usize, usize, usize)>,
}

/// The ONE column layout: the painter and the header press both read it. Columns degrade rather
/// than overlap — SIZE, then MODIFIED (the pre-QUARRY2 thresholds exactly), then TYPE only while the name
/// keeps [`NAME_FLOOR_WIDE`] columns; the Trash takes ORIGIN and TYPE first (SMALLFIX2). Pure.
pub(super) fn layout(g: &Geom, li: Rect, lsb: usize, w: &Widths, trash: bool) -> Cols {
    layout_with(g, li, lsb, w, trash, &[])
}

/// [`layout`] plus ATTRCOLUMNS' attribute columns (`extra` = their widths, in view order): placed AFTER the
/// standard columns while the name keeps [`NAME_FLOOR_WIDE`] columns, so a chosen attribute never pushes TYPE
/// or ORIGIN out. Pure.
pub(super) fn layout_with(g: &Geom, li: Rect, lsb: usize, w: &Widths, trash: bool, extra: &[usize]) -> Cols {
    let cell_w = g.cell_w().max(1);
    let total = li.w.saturating_sub(lsb).saturating_sub(2 * PAD()) / cell_w;
    // SMALLFIX2 (B391): the Trash ranks its OWN column first — ORIGIN, then TYPE, then SIZE, MODIFIED — so a panel one
    // column short of all four (the rMBP at 2.5: the chrome cell rounds 22.5 up to 23) drops MODIFIED, never ORIGIN.
    let prio: &[Col] = if trash { &[Col::Origin, Col::Type, Col::Size, Col::Modified] } else { &[Col::Size, Col::Modified, Col::Type] };
    let mut chosen = [false; 5];
    let mut used = 0usize;
    for &c in prio {
        let floor = match c {
            Col::Size => NAME_FLOOR_SIZE,
            Col::Modified => NAME_FLOOR_MOD,
            _ => NAME_FLOOR_WIDE,
        };
        let cost = w.of(c) + 1;
        if total >= used + cost + floor {
            used += cost;
            chosen[c as usize] = true;
        }
    }
    let mut fit: Vec<usize> = Vec::new();
    for (i, &aw) in extra.iter().enumerate() {
        if total >= used + aw + 1 + NAME_FLOOR_WIDE {
            used += aw + 1;
            fit.push(i);
        }
    }
    let name_cols = if used == 0 { total.saturating_sub(2) } else { total.saturating_sub(used) };
    let name_x = li.x + PAD();
    let mut x = name_x + (name_cols + 1) * cell_w;
    let mut cols = Vec::new();
    for c in [Col::Size, Col::Modified, Col::Type, Col::Origin] {
        if chosen[c as usize] {
            cols.push((c, x, w.of(c)));
            x += (w.of(c) + 1) * cell_w;
        }
    }
    let mut attrs = Vec::new();
    for i in fit {
        attrs.push((i, x, extra[i]));
        x += (extra[i] + 1) * cell_w;
    }
    Cols { name_x, name_cols, cols, clip: li.x + li.w - lsb, cell_w, attrs }
}

/// The column under source x `sx` in the header (a column owns its gap to the next one). Pure.
pub(super) fn header_hit(c: &Cols, sx: usize) -> Option<Col> {
    if sx < c.name_x || sx >= c.clip {
        return None;
    }
    let mut hit = Col::Name;
    for &(col, x, _) in c.cols.iter() {
        if sx >= x.saturating_sub(c.cell_w) {
            hit = col;
        }
    }
    Some(hit)
}

// ── The per-row facts ───────────────────────────────────────────────────────────────────────────

/// The listing's type for `path` (`name` its leaf): the attribute when `attrs`, the table, the sniff
/// while `sniffs` lasts, else unknown. Returns the MIME string.
fn listing_mime(mt: &Actor, path: &str, e: &DirEnt, attrs: bool, sniffs: &mut usize) -> String {
    use crate::fs::filetype as ft;
    if matches!(e.kind, NodeKind::Dir) {
        return String::from(ft::DIRECTORY);
    }
    if attrs {
        if let Ok(AttrValue::Str(m)) = mt.get_attr(path, ft::TYPE_KEY) {
            if !m.is_empty() {
                return m;
            }
        }
    }
    if let Some(m) = ft::by_extension(&e.name) {
        return String::from(m);
    }
    if e.size > 0 && *sniffs < SNIFF_CAP {
        *sniffs += 1;
        let want = core::cmp::min(e.size, ft::SNIFF_LEN as u64) as usize;
        if let Ok(head) = mt.read(path, 0, want) {
            if let Some(m) = ft::sniff(&head) {
                return String::from(m);
            }
        }
    }
    String::from(ft::OCTET)
}

/// Is `cwd` the session user's Trash? SMALLFIX4 (TRASHCORE fold): the ONE rule, `trash_core::is_trash_folder`.
pub fn is_trash(cwd: &str) -> bool {
    io_note(); // QUARRYIO (B660): the mount table is a probe
    crate::fs::trash::is_trash(cwd)
}

/// Compute the facts for `list` in directory `cwd`. `origins` = the Trash's `(name, origin)` pairs
/// when the directory is the Trash (empty otherwise).
pub fn compute_meta(mt: &Actor, cwd: &str, list: &[DirEnt], origins: &[(String, String)]) -> Vec<RowMeta> {
    let attrs = !matches!(mt.list_attrs(cwd), Err(VfsError::Unsupported));
    let mut sniffs = 0usize;
    let mut names: Vec<(String, String)> = Vec::new();
    list.iter().map(|e| row_meta(mt, cwd, e, attrs, &mut sniffs, &mut names, origins)).collect()
}

/// One row's facts — I/O: the `una:type` attribute, the sniff, APPRES's first sight of a program, the registry's type
/// name (`names` caches those per listing; `sniffs` counts toward [`SNIFF_CAP`]). QUARRYIO (B660): called only with
/// no Quarry lock held ([`facts_pass`]) or off the window (the fixtures).
fn row_meta(mt: &Actor, cwd: &str, e: &DirEnt, attrs: bool, sniffs: &mut usize, names: &mut Vec<(String, String)>, origins: &[(String, String)]) -> RowMeta {
    let path = join(cwd, &e.name);
    let mime = listing_mime(mt, &path, e, attrs, sniffs);
    if mime == crate::fs::filetype::UNAOS_ELF { mt.sight(&path); } // APPRES (B398): first sight of a program in a listing
    let type_name = match names.iter().find(|(m, _)| *m == mime) {
        Some((_, n)) => n.clone(),
        None => {
            let n = mt.type_name(&mime);
            names.push((mime.clone(), n.clone()));
            n
        }
    };
    let origin = origins.iter().find(|(n, _)| n.eq_ignore_ascii_case(&e.name)).map(|(_, o)| o.clone());
    RowMeta { name: e.name.clone(), mime, type_name, origin, cells: Vec::new(), pending: false }
}

/// A row whose facts are not read yet (pure): a folder is a folder, a known extension names its type; the rest waits.
pub(super) fn pending_row(e: &DirEnt) -> RowMeta {
    use crate::fs::filetype as ft;
    let mime = if matches!(e.kind, NodeKind::Dir) { ft::DIRECTORY } else { ft::by_extension(&e.name).unwrap_or("") };
    RowMeta { name: e.name.clone(), mime: String::from(mime), type_name: String::new(), origin: None, cells: Vec::new(), pending: true }
}

fn time_key(t: Option<&VfsTime>) -> (u16, u8, u8, u8, u8, u8) {
    t.map(|t| (t.year, t.month, t.day, t.hour, t.min, t.sec)).unwrap_or((0, 0, 0, 0, 0, 0))
}

/// Order two rows by `key` (folders first in either direction; `desc` reverses the key only). Pure.
pub fn cmp_rows(a: &DirEnt, am: Option<&RowMeta>, b: &DirEnt, bm: Option<&RowMeta>, key: SortKey, desc: bool) -> CmpOrd {
    let ad = matches!(a.kind, NodeKind::Dir);
    let bd = matches!(b.kind, NodeKind::Dir);
    let k = match key {
        SortKey::Name => a.name.cmp(&b.name),
        SortKey::Size => a.size.cmp(&b.size),
        SortKey::Mtime => time_key(a.mtime.as_ref()).cmp(&time_key(b.mtime.as_ref())),
        SortKey::Type => {
            let at = am.map(|m| m.type_name.as_str()).unwrap_or("");
            let bt = bm.map(|m| m.type_name.as_str()).unwrap_or("");
            let mut ai = at.bytes().map(|c| c.to_ascii_lowercase());
            let mut bi = bt.bytes().map(|c| c.to_ascii_lowercase());
            loop {
                match (ai.next(), bi.next()) {
                    (None, None) => break CmpOrd::Equal,
                    (None, Some(_)) => break CmpOrd::Less,
                    (Some(_), None) => break CmpOrd::Greater,
                    (Some(x), Some(y)) if x != y => break x.cmp(&y),
                    _ => {}
                }
            }
        }
    };
    bd.cmp(&ad).then(if desc { k.reverse() } else { k })
}

/// Sort `list` and its facts together, STABLY (`sort_by` is a merge sort: equal keys keep their input
/// order). `meta` may be shorter or misaligned (then the type key reads as empty). Pure.
pub fn sort_rows(list: &mut Vec<DirEnt>, meta: &mut Vec<RowMeta>, key: SortKey, desc: bool) {
    let aligned = meta.len() == list.len() && meta.iter().zip(list.iter()).all(|(m, e)| m.name == e.name);
    let mut idx: Vec<usize> = (0..list.len()).collect();
    idx.sort_by(|&i, &j| {
        let (mi, mj) = if aligned { (meta.get(i), meta.get(j)) } else { (None, None) };
        cmp_rows(&list[i], mi, &list[j], mj, key, desc)
    });
    let old_l = core::mem::take(list);
    let mut slots: Vec<Option<DirEnt>> = old_l.into_iter().map(Some).collect();
    *list = idx.iter().filter_map(|&i| slots[i].take()).collect();
    if aligned {
        let old_m = core::mem::take(meta);
        let mut ms: Vec<Option<RowMeta>> = old_m.into_iter().map(Some).collect();
        *meta = idx.iter().filter_map(|&i| ms[i].take()).collect();
    }
}

/// Re-sort the model's list by the current key, keeping the selected ROW selected. No read: the expanded folders'
/// children are the inline rows already listed (QUARRYIO B660).
fn resort(m: &mut Model, st: &mut ColState) {
    resort_with(m, st, &[]);
}

/// [`resort`] with the expanded folders' children read beforehand (`livedir::read_open`, before `COLS`).
fn resort_with(m: &mut Model, st: &mut ColState, kids: &[(String, Vec<DirEnt>)]) {
    let sel = m.list.get(m.list_sel).map(|e| e.name.clone());
    match super::attrcols::sort_index() {
        Some(i) => super::attrcols::sort_rows_by(&mut m.list, &mut st.meta, i, st.desc), // ATTRCOLUMNS (B402)
        None => sort_rows(&mut m.list, &mut st.meta, st.key, st.desc),
    }
    super::livedir::resplice(m, st, kids); if let Some(n) = sel { // QUARRYLIVE (B494): the expanded folders' children, back under their parents after every sort
        if let Some(i) = m.list.iter().position(|e| e.name == n) {
            m.list_sel = i;
        }
    }
}

/// `Model::show`'s tail: install the new listing's facts as PENDING and apply the sort. Inside the model lock (the
/// listing itself was read there). QUARRYIO (B660): the folder-level reads (the Trash test, FOLDERVIEW's resolve,
/// the expanded folders' children) happen BEFORE `COLS` is taken; the per-row facts are read by [`facts_pass`] on the
/// service pass with no Quarry lock held. `COLS` is never held across a read.
pub(super) fn after_show(m: &mut Model) {
    let trash = super::livedir::pre_trash(&m.cwd).unwrap_or_else(|| is_trash(&m.cwd)); // RELISTREAD (B853): an install's pre-read (off every Quarry lock), else the probe here
    super::folderview::enter(&m.cwd); // FOLDERVIEW (B424): a new folder resolves its own view (own, inherited, default) — reads first, COLS only to apply
    let kids = super::livedir::read_open(m); // QUARRYLIVE (B494): the expanded folders' children, read before COLS
    let epoch = EPOCH.fetch_add(1, Ordering::AcqRel) + 1;
    let mut st = COLS.lock();
    load(&mut st);
    st.trash = trash;
    let old = if st.dir == m.cwd { core::mem::take(&mut st.meta) } else { Vec::new() };
    st.dir = m.cwd.clone();
    st.meta = seed(&m.list, &old);
    if m.list.is_empty() {
        FACTS_POSTED.store(false, Ordering::Release);
        return;
    }
    let st = &mut *st;
    resort_with(m, st, &kids);
    *FACTS.lock() = Facts { epoch, t0: crate::arch::ms(), passes: 0, ..Facts::EMPTY };
    FACTS_POSTED.store(true, Ordering::Release);
}

/// The new listing's facts: the previous listing's for the same name (marked pending — a relist keeps its types on
/// the glass while they are re-read), else a pending row. Pure.
fn seed(list: &[DirEnt], old: &[RowMeta]) -> Vec<RowMeta> {
    list.iter()
        .map(|e| match old.iter().find(|o| o.name == e.name) {
            Some(o) => RowMeta { pending: true, ..o.clone() },
            None => pending_row(e),
        })
        .collect()
}

// ── QUARRYIO (B660): the facts pass ─────────────────────────────────────────────────────────────

/// Rows whose facts one service pass reads (ATTRCOLUMNS' refresh takes the same bite, `attrcols::PER_PASS`).
const FACTS_PER_PASS: usize = 4;
/// Service passes the fixture runs at most to drain a listing's facts.
const FACTS_PASS_CAP: usize = 64;

/// The listing epoch: bumped by every [`after_show`]; a pass's reads install only into the epoch they were taken in.
static EPOCH: AtomicU64 = AtomicU64::new(0);
/// Up while a listed row's facts may be pending (raised by [`after_show`] and `livedir::resplice`; lowered by the
/// pass that finds none).
pub(super) static FACTS_POSTED: AtomicBool = AtomicBool::new(false);

/// One listing's folder-level context, read once per epoch by the pass (never across a read: a leaf lock).
struct Facts {
    epoch: u64,
    /// The context is read for `epoch` (the next fields are valid).
    ready: bool,
    cwd: String,
    attrs: bool,
    origins: Vec<(String, String)>,
    names: Vec<(String, String)>,
    keys: Vec<String>,
    sniffs: usize,
    scanned: usize,
    t0: u64,
    passes: usize,
}

impl Facts {
    const EMPTY: Facts = Facts {
        epoch: 0,
        ready: false,
        cwd: String::new(),
        attrs: false,
        origins: Vec::new(),
        names: Vec::new(),
        keys: Vec::new(),
        sniffs: 0,
        scanned: 0,
        t0: 0,
        passes: 0,
    };
}

static FACTS: crate::sync::Mutex<Facts> = crate::sync::Mutex::new(Facts::EMPTY);

/// Quarry's facts pass. Snapshot (MODEL → COLS, no I/O) up to [`FACTS_PER_PASS`] pending rows, release every Quarry
/// lock, read, then re-take MODEL → COLS → ATTRS and install by name into the same epoch. The pass that leaves
/// nothing pending applies FOLDERVIEW's attribute sort, re-sorts and prints the listing line. `true` = it read.
pub(super) fn facts_pass() -> bool {
    facts_plan().and_then(facts_read).is_some_and(|got| {
        facts_land(got);
        true
    })
}

/// The service's step: the drawing task never waits for the disk (SR11068). It asks the reader, and a later pass puts the answer in; the
/// rows stand without their facts meanwhile. A read for a folder that was left is thrown away by its epoch.
fn facts_step() {
    if crate::arch::sched::current_id().is_none() {
        let _ = facts_pass(); // no scheduler: nobody to ask
        return;
    }
    if let Some(got) = FACTS_READER.take().flatten() {
        facts_land(got);
    }
    if !FACTS_READER.going() {
        if let Some(plan) = facts_plan() {
            FACTS_READER.start(plan, facts_task);
        }
    }
}

pub(super) static FACTS_READER: super::livedir::Reader<FactsPlan, Option<FactsRead>> = super::livedir::Reader::new("quarry-rows");

fn facts_task(_: usize) {
    FACTS_READER.work(facts_read);
}

/// What is to be read, and for which listing.
pub(super) struct FactsPlan {
    epoch: u64,
    cwd: String,
    trash: bool,
    rows: Vec<DirEnt>,
    files: Option<Vec<DirEnt>>,
}

pub(super) struct FactsRead {
    epoch: u64,
    cwd: String,
    got: Vec<RowMeta>,
    avail: Vec<(String, &'static str)>,
}

/// Snapshot (MODEL → COLS): what is pending, in which folder and epoch. No read.
fn facts_plan() -> Option<FactsPlan> {
    if !FACTS_POSTED.load(Ordering::Acquire) {
        return None;
    }
    let g = MODEL.lock();
    let Some(m) = g.as_ref() else {
        FACTS_POSTED.store(false, Ordering::Release);
        return None;
    };
    let st = COLS.lock();
    let epoch = EPOCH.load(Ordering::Acquire);
    let rows: Vec<DirEnt> = m
        .list
        .iter()
        .enumerate()
        .filter(|(i, e)| st.meta.get(*i).map_or(true, |mm| mm.name != e.name || mm.pending))
        .map(|(_, e)| e.clone())
        .take(FACTS_PER_PASS)
        .collect();
    let need_ctx = { let f = FACTS.lock(); f.epoch != epoch || !f.ready };
    let files: Option<Vec<DirEnt>> = need_ctx.then(|| m.list.iter().filter(|e| !e.name.contains('/')).cloned().collect());
    Some(FactsPlan { epoch, cwd: m.cwd.clone(), trash: st.trash, rows, files })
}

/// The reads, with NO Quarry lock held. `None`: nobody is at the glass, or a newer listing took the context.
fn facts_read(plan: FactsPlan) -> Option<FactsRead> {
    let FactsPlan { epoch, cwd, trash, rows, files } = plan;
    let _svc = ServiceMark::new();
    let Ok(mt) = Actor::person() else {
        FACTS_POSTED.store(false, Ordering::Release); // QUARRYPRINCIPAL C3 (SR10298): nobody at the glass; the next listing posts it again
        return None;
    };
    io_note();
    if let Some(files) = files {
        let attrs = !matches!(mt.list_attrs(&cwd), Err(VfsError::Unsupported));
        let origins: Vec<(String, String)> = if trash {
            crate::fs::trash::entries().inspect_err(|_| crate::video::quarry::live::ops::trash_unread()).unwrap_or_default().into_iter().map(|e| (e.name, e.orig)).collect()
        } else {
            Vec::new()
        };
        let keys = super::attrcols::begin(&mt, &cwd, attrs, &files); // ATTRCOLUMNS (B402): the folder's `una:view` and its refresh queue
        let mut f = FACTS.lock();
        let (t0, passes) = if f.epoch == epoch { (f.t0, f.passes) } else { (crate::arch::ms(), 0) };
        *f = Facts { epoch, ready: true, cwd: cwd.clone(), attrs, origins, names: Vec::new(), keys, sniffs: 0, scanned: 0, t0, passes };
    }
    let (attrs, origins, mut names, keys, mut sniffs, scanned) = {
        let f = FACTS.lock();
        if f.epoch != epoch || f.cwd != cwd {
            return None; // a newer listing took the context; its own pass reads
        }
        (f.attrs, f.origins.clone(), f.names.clone(), f.keys.clone(), f.sniffs, f.scanned)
    };
    let mut got: Vec<RowMeta> = Vec::with_capacity(rows.len());
    for e in rows.iter() {
        io_note();
        got.push(row_meta(&mt, &cwd, e, attrs, &mut sniffs, &mut names, &origins));
    }
    let take = rows.len().min(super::attrcols::SCAN_CAP.saturating_sub(scanned));
    let avail = if attrs && take > 0 { super::attrcols::scan(&mt, &cwd, &rows[..take], &keys, &mut got[..take]) } else { Vec::new() };
    {
        let mut f = FACTS.lock();
        if f.epoch == epoch {
            f.names = names;
            f.sniffs = sniffs;
            f.scanned = scanned + take;
            f.passes += 1;
        }
    }
    Some(FactsRead { epoch, cwd, got, avail })
}

/// Install, by name, into the same epoch. No read.
fn facts_land(read: FactsRead) {
    let FactsRead { epoch, cwd, got, avail } = read;
    let mut g = MODEL.lock();
    let Some(m) = g.as_mut() else { return };
    let mut st = COLS.lock();
    if EPOCH.load(Ordering::Acquire) != epoch || m.cwd != cwd {
        return; // the folder moved under the read: the new listing's pending rows are read by the next pass
    }
    if st.meta.len() != m.list.len() {
        let old = core::mem::take(&mut st.meta);
        st.meta = seed(&m.list, &old);
    }
    for r in got.into_iter() {
        if let Some(i) = m.list.iter().position(|e| e.name == r.name) {
            if let Some(slot) = st.meta.get_mut(i) {
                *slot = r;
            }
        }
    }
    super::attrcols::merge_avail(&cwd, avail);
    let left = st.meta.iter().zip(m.list.iter()).filter(|(mm, e)| mm.pending || mm.name != e.name).count();
    if left == 0 {
        FACTS_POSTED.store(false, Ordering::Release);
        super::folderview::after_attrs(); // FOLDERVIEW (B424): the folder's attribute-column sort, once its keys are read
        let st = &mut *st;
        resort(m, st);
        let typed = st.meta.iter().filter(|r| r.mime != crate::fs::filetype::OCTET).count();
        let (n_or, passes, ms) = { let f = FACTS.lock(); (f.origins.len(), f.passes, crate::arch::ms().saturating_sub(f.t0)) };
        serial_println!(
            "[quarry2] list cwd={} rows={} typed={} trash={} origins={} sort={} desc={}",
            m.cwd, m.list.len(), typed, st.trash as u8, n_or, st.key.name(), st.desc as u8
        );
        serial_println!("[quarryio] facts dir={} rows={} passes={} ms={} (read by a task of its own, no Quarry lock held)", m.cwd, m.list.len(), passes, ms);
    }
    drop(st);
    drop(g);
    super::repaint();
}

/// Rows still pending in the open window (the fixture's count).
fn pending_now() -> usize {
    let g = MODEL.lock();
    let Some(m) = g.as_ref() else { return 0 };
    let st = COLS.lock();
    m.list.iter().enumerate().filter(|(i, e)| st.meta.get(*i).map_or(true, |mm| mm.pending || mm.name != e.name)).count()
}

// ── QUARRYIO (B660): the read witness ───────────────────────────────────────────────────────────

/// The task inside `repaint` (`current_id + 1`; 0 = none) and the task inside [`facts_pass`]'s reads.
static PAINTER: AtomicU64 = AtomicU64::new(0);
static SERVICER: AtomicU64 = AtomicU64::new(0);
/// Reads at Quarry's seams: inside a paint, inside the facts pass, elsewhere (the listing's own read).
static IO_PAINT: AtomicUsize = AtomicUsize::new(0);
static IO_SERVICE: AtomicUsize = AtomicUsize::new(0);
static IO_OTHER: AtomicUsize = AtomicUsize::new(0);
/// The most Quarry locks held at a read, and the reads that found `COLS` held.
static HOLDS_MAX: AtomicUsize = AtomicUsize::new(0);
static COLS_IN_IO: AtomicUsize = AtomicUsize::new(0);

fn here() -> u64 {
    crate::arch::sched::current_id().map_or(u64::MAX, |t| t + 1)
}

/// `repaint`'s bracket: this task is painting while the guard lives.
pub(super) struct PaintMark;
impl PaintMark {
    pub(super) fn new() -> PaintMark {
        PAINTER.store(here(), Ordering::Release);
        PaintMark
    }
}
impl Drop for PaintMark {
    fn drop(&mut self) {
        PAINTER.store(0, Ordering::Release);
    }
}

struct ServiceMark;
impl ServiceMark {
    fn new() -> ServiceMark {
        SERVICER.store(here(), Ordering::Release);
        ServiceMark
    }
}
impl Drop for ServiceMark {
    fn drop(&mut self) {
        SERVICER.store(0, Ordering::Release);
    }
}

/// Is the calling task inside Quarry's paint?
pub(super) fn painting() -> bool {
    PAINTER.load(Ordering::Acquire) == here()
}

/// One read at a Quarry seam (a directory read, a facts row, a folder-level read): counted by where it ran and by
/// the Quarry locks held at it (`is_locked` is global — see the fixture's honest limit).
pub(super) fn io_note() {
    let me = here();
    if super::livedir::on_reader() {
        // a reader holds no lock of Quarry's: one held now is the painter's
        if SERVICER.load(Ordering::Acquire) == me { &IO_SERVICE } else { &IO_OTHER }.fetch_add(1, Ordering::Relaxed);
        return;
    }
    if PAINTER.load(Ordering::Acquire) == me {
        IO_PAINT.fetch_add(1, Ordering::Relaxed);
    } else if SERVICER.load(Ordering::Acquire) == me {
        IO_SERVICE.fetch_add(1, Ordering::Relaxed);
    } else {
        IO_OTHER.fetch_add(1, Ordering::Relaxed);
    }
    let cols = COLS.is_locked();
    let holds = MODEL.is_locked() as usize + cols as usize + super::attrcols::ATTRS.is_locked() as usize;
    HOLDS_MAX.fetch_max(holds, Ordering::Relaxed);
    if cols {
        COLS_IN_IO.fetch_add(1, Ordering::Relaxed);
    }
}

/// `tests quarryio` — open Quarry on a scratch folder under the home (five files: three typed by name, two by their
/// bytes), drain the facts on the service pass, then paint [`QIO_PAINTS`] times, counting the reads at Quarry's seams.
/// `:: QUARRYIO: paints=<n> io_in_paint=0 io_in_service=<n> holds_max=<n> cols_in_io=0 pending=0 -> PASS ::`.
const QIO_PAINTS: usize = 8;
pub fn quarryio_selftest() {
    use crate::fs::vfs::KERNEL_PRINCIPAL as P;
    let t = crate::shell::vfs_mount_table();
    let base = super::ops::home_dir();
    let dir = join(&base, "QIOTMP");
    // FIXTURESAFE (SR10275): QIOTMP is this run's own (op_mkdir, an exclusive create) or the fixture SKIPs and leaves it
    // as it is; before, an existing <home>/QIOTMP tree was deleted whole first.
    if crate::fs::fixture::taken(&t, &dir) {
        serial_println!(":: QUARRYIO: base={} -> SKIP reason={} ::", base, crate::fs::fixture::taken_why_dir(&t, &dir));
        return;
    }
    if super::ops::op_mkdir(&dir).is_err() {
        serial_println!(":: QUARRYIO: base={} reason=mkdir -> SKIP ::", base);
        return;
    }
    let files: [(&str, &[u8]); 5] = [
        ("A.MD", b"# QUARRYIO\n"),
        ("B.TXT", b"plain\n"),
        ("C.JSON", b"{\"k\":1}\n"),
        ("DNOTE", b"# sniffed markdown\n- row\n"),
        ("EJSON", b"{\"sniffed\":true}\n"),
    ];
    for (n, body) in files.iter() {
        let p = join(&dir, n);
        let _ = t.create(&p, NodeKind::File, P).and_then(|_| t.write(&p, 0, body, P));
    }
    let was_open = super::is_open();
    if !super::open_at(&dir) {
        let _ = super::ops::op_delete(&dir);
        serial_println!(":: QUARRYIO: reason=no-window -> SKIP ::");
        return;
    }
    for c in [&IO_PAINT, &IO_SERVICE, &IO_OTHER, &HOLDS_MAX, &COLS_IN_IO] {
        c.store(0, Ordering::Relaxed);
    }
    // A fresh listing of the folder AFTER the counters reset, so its facts are read inside the count (by this task's
    // passes below, or by the render task's own service pass — both are the service pass).
    if let Some(m) = MODEL.lock().as_mut() {
        let c = m.cwd.clone();
        m.invalidate();
        m.show(&c);
    }
    let pend0 = pending_now();
    let mut passes = 0usize;
    while pending_now() > 0 && passes < FACTS_PASS_CAP {
        if !facts_pass() && !FACTS_POSTED.load(Ordering::Acquire) {
            break;
        }
        passes += 1;
    }
    let pending = pending_now();
    let p0 = super::PAINTS.load(Ordering::Relaxed);
    for _ in 0..QIO_PAINTS {
        super::repaint();
    }
    let paints = super::PAINTS.load(Ordering::Relaxed).saturating_sub(p0);
    let (in_paint, in_svc, other) = (IO_PAINT.load(Ordering::Relaxed), IO_SERVICE.load(Ordering::Relaxed), IO_OTHER.load(Ordering::Relaxed));
    let (holds, cols) = (HOLDS_MAX.load(Ordering::Relaxed), COLS_IN_IO.load(Ordering::Relaxed));
    let typed = {
        let g = MODEL.lock();
        let st = COLS.lock();
        g.as_ref().map_or(0, |m| m.list.iter().zip(st.meta.iter()).filter(|(e, mm)| mm.name == e.name && !mm.pending && !mm.type_name.is_empty()).count())
    };
    let rl = relist_leg(&dir); // QUARRYRELIST (B824): the live relist reads off MODEL (file tail)
    if was_open {
        let _ = super::open_at(&base);
    } else {
        super::close();
    }
    let _ = super::ops::op_delete(&dir);
    let ok = in_paint == 0 && in_svc > 0 && cols == 0 && pending == 0 && paints >= QIO_PAINTS && rl.ok;
    serial_println!(
        ":: QUARRYIO: paints={} io_in_paint={} io_in_service={} holds_max={} cols_in_io={} pending={} -> {} :: dir={} passes={} pending_at_open={} typed={} io_other={} {}",
        paints, in_paint, in_svc, holds, cols, pending, if ok { "PASS" } else { "FAIL" }, dir, passes, pend0, typed, other, rl.terms
    );
}

/// A press on the list HEADER (`sx` in source pixels). Sorts by the column under it; a second press on
/// the sorted column reverses. Returns whether the model changed.
pub(super) fn header_press(m: &mut Model, sx: usize) -> bool {
    let g = m.geom;
    let li = g.list_pane().inner();
    let lsb = if m.list.len() > m.list_visible() { super::SBW() } else { 0 };
    let mut st = COLS.lock();
    load(&mut st);
    let c = layout_with(&g, li, lsb, &st.widths, st.trash, &super::attrcols::widths());
    if let Some(i) = super::attrcols::header_hit(&c, sx) {
        // ATTRCOLUMNS (B402): a press on an attribute column sorts by it; a second press reverses.
        st.desc = if super::attrcols::sort_index() == Some(i) { !st.desc } else { false };
        super::attrcols::set_sort(Some(i));
        let st = &mut *st;
        resort(m, st);
        serial_println!("[attrcols] header press col={} sort=attr desc={}", super::attrcols::key_at(i).unwrap_or_default(), st.desc as u8);
        super::folderview::changed(); // FOLDERVIEW (B424): the folder's sort, latched
        return true;
    }
    let Some(col) = header_hit(&c, sx) else { return false };
    super::attrcols::set_sort(None);
    let Some(key) = col.sort_key() else {
        serial_println!("[quarry2] header press col={} -> not sortable", col.label());
        return false;
    };
    if st.key == key {
        st.desc = !st.desc;
    } else {
        st.key = key;
        st.desc = false;
    }
    let st = &mut *st;
    resort(m, st);
    super::folderview::changed(); // FOLDERVIEW (B424): the FOLDER's view (the default is `View ▸ Use as Default`)
    serial_println!("[quarry2] header press col={} sort={} desc={}", col.label(), st.key.name(), st.desc as u8);
    true
}

/// List-focus keys: `s` cycles the sort column, `[` / `]` narrow / widen the sorted column. `true`
/// when consumed (the caller repaints).
pub(super) fn key(c: u8) -> bool {
    if !matches!(c, b's' | b'[' | b']') {
        return false;
    }
    let mut guard = MODEL.lock();
    let Some(m) = guard.as_mut() else { return false };
    if m.focus != super::Pane::List || m.err.is_some() {
        return false;
    }
    let mut st = COLS.lock();
    load(&mut st);
    match c {
        b's' => {
            super::attrcols::set_sort(None);
            st.key = st.key.next();
            st.desc = false;
            let st = &mut *st;
            resort(m, st);
        }
        _ => {
            let col = if st.key == SortKey::Name { Col::Type } else { st.key.col() };
            let w = st.widths.of(col);
            let nw = if c == b'[' { w.saturating_sub(1) } else { w + 1 };
            st.widths.set(col, nw);
        }
    }
    super::folderview::changed(); // FOLDERVIEW (B424): the FOLDER's view (the default is `View ▸ Use as Default`)
    serial_println!(
        "[quarry2] key={} sort={} desc={} widths={},{},{},{}",
        c as char, st.key.name(), st.desc as u8, st.widths.size, st.widths.modified, st.widths.ty, st.widths.origin
    );
    m.settle();
    true
}

// ── The painter ─────────────────────────────────────────────────────────────────────────────────

fn clipped(s: &str, n: usize) -> Vec<u8> {
    let mut v: Vec<u8> = s.bytes().map(|b| if (0x20..0x7f).contains(&b) { b } else { b'?' }).collect();
    v.truncate(n);
    v
}

/// The list pane's header and body (the pane fill, keyline and scrollbar stay `repaint_locked`'s).
/// Returns the body's top y.
pub(super) fn paint_list(m: &Model, px: &mut [u32], li: Rect, lsb: usize, lvis: usize) -> usize {
    let g = &m.geom;
    let row_h = g.row_h();
    let st = COLS.lock();
    let c = layout_with(g, li, lsb, &st.widths, st.trash, &super::attrcols::widths());
    let clip = c.clip;
    let first_attr = c.attrs.first().map(|t| t.1).unwrap_or(clip).min(clip);
    let next_x = |i: usize| c.cols.get(i + 1).map(|t| t.1).unwrap_or(first_attr).min(clip);
    let size_x = c.cols.first().map(|t| t.1).unwrap_or(first_attr);

    // Header — outside the scrolled band by construction, so a scrolled list never loses its columns.
    fill(px, g, li.x, li.y, li.w, row_h, theme::surface_window());
    fill(px, g, li.x, li.y + row_h - 1, li.w, 1, theme::line_subtle());
    let chev = if st.desc { " v" } else { " ^" };
    let label = |col: Col| -> Vec<u8> {
        let mut s = Vec::from(col.label().as_bytes());
        if col.sort_key() == Some(st.key) {
            s.extend_from_slice(chev.as_bytes());
        }
        s
    };
    text(px, g, c.name_x, li.y + g.ts, &label(Col::Name), size_x.min(clip), theme::text_secondary());
    for (i, &(col, x, _)) in c.cols.iter().enumerate() {
        text(px, g, x, li.y + g.ts, &label(col), next_x(i), theme::text_secondary());
    }
    super::attrcols::paint_header(px, g, &c, li.y + g.ts, if st.desc { chev } else { " ^" }); // ATTRCOLUMNS (B402)
    let body_y = li.y + row_h;
    if let Some(e) = &m.err {
        text(px, g, c.name_x, body_y + g.ts, e.as_bytes(), clip, theme::accent_pressed());
        return body_y;
    }
    for r in 0..lvis {
        let i = m.list_scroll + r;
        if i >= m.list.len() {
            break;
        }
        let ent = &m.list[i];
        let meta = st.meta.get(i).filter(|mm| mm.name == ent.name);
        let y = body_y + r * row_h;
        let sel = i == m.list_sel;
        if sel {
            let col = if m.focus == super::Pane::List { theme::accent() } else { theme::line_strong() };
            fill(px, g, li.x, y, li.w - lsb, row_h, col);
        } else if m.hover == super::Hover::List(i) {
            super::hover_wash(px, g, li.x, y, li.w - lsb, row_h); // QUARRYHOVER (B647): the kit's hover wash under the pointer
        }
        let ink = if sel && m.focus == super::Pane::List { theme::surface_window() } else { theme::text_primary() };
        let dir = matches!(ent.kind, NodeKind::Dir);
        let mut nm: Vec<u8> = Vec::new();
        nm.extend_from_slice(super::livedir::leaf_of(&ent.name).as_bytes()); // QUARRYLIVE (B494): an inline row draws its leaf
        // `ls -F`'s two marks: `/` descends, `*` RUNS (see the pre-QUARRY2 painter's note).
        if dir {
            nm.push(crate::fs::rootdisk::mark(&m.cwd, &ent.name)); // ROOTDISK (B390, R94): the root's links draw `@`
        } else if super::is_executable(&ent.name) {
            nm.push(b'*');
        }
        nm.truncate(c.name_cols);
        let nx0 = super::livedir::mark(px, g, c.name_x, y, row_h, ent, ink); let nx = text(px, g, nx0, y + g.ts, &nm, size_x.min(clip), ink); if dir && crate::fs::bootfat::shows_lock(&m.cwd, &ent.name) { lock_glyph(px, g, nx + g.cell_w() / 2, y + g.ts, size_x.min(clip), ink); } // ROOTDISK2 (R99): the sacred boot volume draws a lock (read-only)
       
        if !dir && meta.map(|mm| mm.mime == crate::fs::filetype::UNAOS_ELF).unwrap_or(false) { let (ix, sz) = (super::livedir::name_x(g, c.name_x, ent) + (nm.len() + 1) * g.cell_w(), row_h.saturating_sub(4)); if ix + sz <= size_x.min(clip) { crate::fs::appres::blit_path_icon(px, g.w, g.h, ix, y + 2, sz, &join(&m.cwd, &ent.name)); } } // APPRES (B398): the program's icon (its own, else the generic one) after its name
        for (k, &(col, x, w)) in c.cols.iter().enumerate() {
            let cell: Vec<u8> = match col {
                Col::Size => {
                    if dir {
                        alloc::format!("{:>1$}", "--", w).into_bytes()
                    } else {
                        size_field(ent.size, w).into_bytes()
                    }
                }
                Col::Modified => mtime_field(ent.mtime.as_ref()).into_bytes(),
                Col::Type => clipped(meta.map(|mm| if mm.pending && mm.type_name.is_empty() { "..." } else { mm.type_name.as_str() }).unwrap_or("-"), w), // QUARRYIO (B660): a row not yet read paints as pending
                Col::Origin => clipped(meta.and_then(|mm| mm.origin.as_deref()).unwrap_or("-"), w),
                Col::Name => Vec::new(),
            };
            text(px, g, x, y + g.ts, &cell, next_x(k), ink);
        }
        super::attrcols::paint_cells(px, g, &c, meta, y + g.ts, ink); // ATTRCOLUMNS (B402): typed cells
    }
    body_y
}

// ── The fixture ─────────────────────────────────────────────────────────────────────────────────

/// `tests quarry2` registration, once.
pub fn ensure_tests() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register("quarry2", selftest); super::folderview::ensure_tests(); // FOLDERVIEW (B424): `tests folderview`
        // FACETANIM (B358): `tests facetanim` rides this registration (no tests.rs line).
        #[cfg(feature = "facet")]
        crate::tests::register("facetanim", crate::video::facet::anim::selftest);
    }
}

fn ent(name: &str, dir: bool, size: u64, min: u8) -> DirEnt {
    DirEnt {
        name: String::from(name),
        kind: if dir { NodeKind::Dir } else { NodeKind::File },
        size,
        mtime: Some(VfsTime { year: 2026, month: 10, day: 4, hour: 12, min, sec: 0 }),
    }
}

fn meta_of(list: &[DirEnt], ty: &[&str]) -> Vec<RowMeta> {
    list.iter()
        .zip(ty.iter())
        .map(|(e, t)| RowMeta { name: e.name.clone(), mime: String::new(), type_name: String::from(*t), origin: None, cells: Vec::new(), pending: false })
        .collect()
}

fn names(list: &[DirEnt]) -> String {
    let mut s = String::new();
    for (i, e) in list.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&e.name);
    }
    s
}

/// Leg: the column layout carries TYPE everywhere and ORIGIN in the Trash on the bench panel, the
/// header press maps back onto the painter's columns, and the narrow panel degrades. `Err` names it.
fn leg_columns() -> Result<&'static str, String> {
    // SMALLFIX2 (B391): the fixture is the bench panel in LOGICAL px. Since UIMETRICS Quarry is physical px at the dpi
    // scale, and KFONTPPI (merge16) re-latched the rMBP from 1.0 to 2.5 — so a physical 1920x1200 fixture was a
    // 768x480-logical panel on which TYPE correctly degrades (flights 24/25: `plain list cols=[Size, Modified]`).
    let (bw, bh) = (crate::ui::px(1920), crate::ui::px(1200));
    let big = super::geometry(bw, bh).ok_or("no geometry for the logical 1920x1200 bench panel")?;
    let li = big.list_pane().inner();
    let c = layout(&big, li, 0, &DEFAULT_WIDTHS, false);
    let has = |c: &Cols, k: Col| c.cols.iter().any(|t| t.0 == k);
    if !has(&c, Col::Type) || has(&c, Col::Origin) {
        return Err(alloc::format!("plain list cols={:?}", c.cols.iter().map(|t| t.0).collect::<Vec<_>>()));
    }
    let t = layout(&big, li, 0, &DEFAULT_WIDTHS, true);
    let names_of = |c: &Cols| c.cols.iter().map(|t| t.0.label()).collect::<Vec<_>>().join("+");
    let s2 = crate::video::dpi::s2();
    serial_println!("[quarry2] fixture panel={}x{} scale={}.{} plain={} trash={}", bw, bh, s2 / 2, if s2 % 2 == 1 { 5 } else { 0 }, names_of(&c), names_of(&t));
    if !has(&t, Col::Type) || !has(&t, Col::Origin) {
        return Err(alloc::format!("trash list cols={:?} name_cols={}", t.cols.iter().map(|t| t.0).collect::<Vec<_>>(), t.name_cols));
    }
    for &(col, x, _) in t.cols.iter() {
        if header_hit(&t, x + 1) != Some(col) {
            return Err(alloc::format!("header hit at x={} is not {:?}", x + 1, col));
        }
    }
    if header_hit(&t, t.name_x + 1) != Some(Col::Name) {
        return Err(String::from("header hit on NAME"));
    }
    let small = super::geometry(crate::ui::px(640), crate::ui::px(480)).ok_or("no geometry for the logical 640x480 panel")?; // SMALLFIX2: logical, as above
    let s = layout(&small, small.list_pane().inner(), 0, &DEFAULT_WIDTHS, true);
    if s.name_cols < NAME_FLOOR_MOD.min(NAME_FLOOR_SIZE) && !s.cols.is_empty() {
        return Err(alloc::format!("small panel squeezed the name to {}", s.name_cols));
    }
    Ok("type,origin")
}

/// Leg: every sort key orders correctly, folders stay first, desc reverses, and ties keep their order.
fn leg_sort() -> Result<&'static str, String> {
    let base = alloc::vec![
        ent("b.txt", false, 300, 3),
        ent("DIR", true, 0, 9),
        ent("a.png", false, 100, 5),
        ent("c.md", false, 100, 1),
    ];
    let ty = ["Plain text", "Folder", "PNG image", "Markdown"];
    let cases: [(SortKey, bool, &str); 5] = [
        (SortKey::Name, false, "DIR,a.png,b.txt,c.md"),
        (SortKey::Size, false, "DIR,a.png,c.md,b.txt"), // a.png and c.md tie at 100: input order kept
        (SortKey::Mtime, false, "DIR,c.md,b.txt,a.png"),
        (SortKey::Type, false, "DIR,c.md,b.txt,a.png"),
        (SortKey::Size, true, "DIR,b.txt,a.png,c.md"), // desc: tie still in input order
    ];
    for (key, desc, want) in cases.iter() {
        let mut l = base.clone();
        let mut mm = meta_of(&l, &ty);
        sort_rows(&mut l, &mut mm, *key, *desc);
        let got = names(&l);
        if got != *want {
            return Err(alloc::format!("sort={} desc={} got {} want {}", key.name(), desc, got, want));
        }
        if mm.iter().zip(l.iter()).any(|(m, e)| m.name != e.name) {
            return Err(alloc::format!("sort={} left the facts misaligned", key.name()));
        }
    }
    // Stability, from the other side: ties under `size` keep a REVERSED input order too.
    let mut l = alloc::vec![ent("z", false, 7, 0), ent("y", false, 7, 0), ent("x", false, 7, 0)];
    let mut mm = Vec::new();
    sort_rows(&mut l, &mut mm, SortKey::Size, false);
    if names(&l) != "z,y,x" {
        return Err(alloc::format!("unstable: {}", names(&l)));
    }
    Ok("name|size|mtime|type")
}

/// Leg: the two new types — sniff, extension, the association, and the two renderers.
fn leg_types() -> Result<&'static str, String> {
    use crate::fs::assoc;
    use crate::fs::filetype as ft;
    let checks: [(&[u8], &str); 7] = [
        (b"# Title\n\nbody\n", ft::TEXT_MARKDOWN),
        (b"---\ntitle: x\n---\n# y\n", ft::TEXT_MARKDOWN),
        (b"{\"a\": 1}\n", ft::APP_JSON),
        (b"  [1, 2, {\"k\": true}]", ft::APP_JSON),
        (b"{ not json", ft::TEXT_PLAIN),
        (b"GIF89a\x01\x00\x01\x00\x00\x00\x00", ft::IMAGE_GIF),
        (b"hello\n", ft::TEXT_PLAIN),
    ];
    for (b, want) in checks.iter() {
        let got = ft::sniff(b).unwrap_or("none");
        if got != *want {
            return Err(alloc::format!("sniff {:?} -> {} want {}", core::str::from_utf8(&b[..b.len().min(12)]).unwrap_or("?"), got, want));
        }
    }
    for (n, want) in [("A.MD", ft::TEXT_MARKDOWN), ("b.markdown", ft::TEXT_MARKDOWN), ("c.JSON", ft::APP_JSON), ("d.gif", ft::IMAGE_GIF)] {
        if ft::by_extension(n) != Some(want) {
            return Err(alloc::format!("extension {} -> {:?}", n, ft::by_extension(n)));
        }
    }
    for (mime, op) in [(ft::TEXT_MARKDOWN, "markdown"), (ft::APP_JSON, "json"), (ft::IMAGE_GIF, "facet")] {
        match assoc::registrants_in(&crate::shell::vfs_mount_table(), mime).first() {
            Some(r) if r.opener == op => {} // FILETYPES (B423): the first registrant, by its own resources
            other => return Err(alloc::format!("assoc {} -> {:?}", mime, other.map(|r| r.opener.clone()))),
        }
        if op != "facet" && !super::openers::available(op) {
            return Err(alloc::format!("opener {} not available", op));
        }
    }
    let md = crate::video::fileview::richtext::markdown(b"# Head\n\n- one\n  - two\n1. three\nplain **bold** end\n");
    let t = core::str::from_utf8(&md.text).unwrap_or("");
    let bold = md.spans.iter().filter(|s| s.bold).count();
    if !t.starts_with("Head\n") || !t.contains("\n  - one\n    - two\n  1. three\n") || !t.contains("plain bold end") || bold < 2 {
        return Err(alloc::format!("markdown render text={:?} bold={}", t, bold));
    }
    let js = crate::video::fileview::richtext::json(b"{\"a\":[1,true,null],\"b\":{\"c\":\"x\"}}");
    let want = "{\n  \"a\": [\n    1,\n    true,\n    null\n  ],\n  \"b\": {\n    \"c\": \"x\"\n  }\n}\n";
    let jt = core::str::from_utf8(&js.text).unwrap_or("");
    if jt != want || js.spans.len() < 6 || js.note.is_some() {
        return Err(alloc::format!("json render {:?} spans={} note={:?}", jt, js.spans.len(), js.note));
    }
    let bad = crate::video::fileview::richtext::json(b"{\"a\": [1, }");
    if bad.note.is_none() {
        return Err(String::from("invalid json rendered without a note"));
    }
    Ok("+markdown,+json")
}

/// RENDERWEDGE (B520): the disk leg's scratch file, released on EVERY path. Flight 28's `tests quarry2` stopped
/// after `[trash] op=trash ok=1` and never printed its restore: a leg that leaves `Q2NOTE.MD` in the user's Trash
/// leaves the Trash non-empty for every later reader (the Dock's, Quarry's). Created right after the `create`, so
/// every `?`, every early `return` and the end unlink the file — restored out of the Trash first if it is there.
struct Scratch {
    md: String,
    trashed: Option<String>,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let mt = crate::shell::vfs_mount_table();
        if let Some(name) = self.trashed.take() {
            if crate::fs::trash::restore(&name).is_err() {
                let _ = mt.unlink(&join(&crate::fs::trash::trash_dir(), &name), KERNEL_PRINCIPAL);
            }
        }
        let _ = mt.unlink(&self.md, KERNEL_PRINCIPAL);
    }
}

/// The disk leg's bound (RENDERWEDGE B520). Flight 28 ran it in about 2 s (12:27:53 → the trash at :55); the
/// shell job waits at most this for it and then reports `disk FAIL: timeout` — the leg is abandoned on its own
/// task, the shell is not.
const DISK_BOUND_MS: u64 = 10_000;

/// Leg (needs a home volume): a real Markdown file comes out `Markdown` in the listing's facts, and a
/// trashed file's row carries its origin. `Ok(None)` = no volume (SKIP). Runs on its own task under
/// [`DISK_BOUND_MS`] ([`crate::video::renderwedge::run_bounded`]); the file is a [`Scratch`].
fn leg_disk() -> Result<Option<(String, String)>, String> {
    let mt = Actor::kernel();
    let home = crate::fs::trash::home_base();
    let dir = [home.as_str(), "/home"].iter().copied().find(|d| matches!(mt.stat(d), Ok(s) if matches!(s.kind, NodeKind::Dir)));
    let Some(dir) = dir else { return Ok(None) };
    let md = join(dir, "Q2NOTE.MD");
    // FIXTURESAFE (SR10275): a Q2NOTE.MD already in the home (the person's) skips the leg and is left as it is; before, it
    // was written over and then unlinked. `Scratch` releases only the file this run made.
    if crate::fs::fixture::taken(&crate::shell::vfs_mount_table(), &md) {
        serial_println!("[quarry2] disk leg -> SKIP reason={}", crate::fs::fixture::taken_why(&crate::shell::vfs_mount_table(), &md));
        return Ok(None);
    }
    let body = b"# QUARRY2\n- a list\n";
    let put = mt.put_file(&md, body); // VFSPUTREST (rmbp-ledger B969): the ONE VFS whole-file writer
    let mut scratch = Scratch { md: md.clone(), trashed: None }; // from here, every exit releases the file
    put.map_err(|e| alloc::format!("put {}: {:?}", md, e))?;
    let list = alloc::vec![DirEnt { name: String::from("Q2NOTE.MD"), kind: NodeKind::File, size: body.len() as u64, mtime: None }];
    let meta = compute_meta(&mt, dir, &list, &[]);
    let ty = meta.first().map(|m| m.type_name.clone()).unwrap_or_default();
    if meta.first().map(|m| m.mime.as_str()) != Some(crate::fs::filetype::TEXT_MARKDOWN) {
        return Err(alloc::format!("listing typed {} as {:?}", md, meta.first().map(|m| m.mime.clone())));
    }
    // ORIGIN: trash the file, read the Trash's facts, restore it, delete it.
    let origin = match crate::fs::trash::trash(&md) {
        Ok(name) => {
            scratch.trashed = Some(name.clone());
            let td = crate::fs::trash::trash_dir();
            let origins: Vec<(String, String)> = crate::fs::trash::entries().unwrap_or_default().into_iter().map(|e| (e.name, e.orig)).collect();
            let tl = alloc::vec![DirEnt { name: name.clone(), kind: NodeKind::File, size: body.len() as u64, mtime: None }];
            let tm = compute_meta(&mt, &td, &tl, &origins);
            let got = tm.first().and_then(|m| m.origin.clone()).unwrap_or_default();
            if crate::fs::trash::restore(&name).is_ok() {
                scratch.trashed = None;
            }
            if !got.eq_ignore_ascii_case(&md) {
                return Err(alloc::format!("origin of {} read {:?} want {} (store={})", name, got, md, crate::fs::trash::store_name()));
            }
            alloc::format!("ok({})", crate::fs::trash::store_name())
        }
        Err(e) => alloc::format!("skip({})", e),
    };
    drop(scratch);
    Ok(Some((ty, origin)))
}

/// M5 — `tests quarry2`.
///
/// `:: QUARRY2: columns=type,origin sort=name|size|mtime|type types=+markdown,+json gif_frames=<n|skip> -> PASS ::`
pub fn selftest() {
    let mut fails: Vec<String> = Vec::new();
    let mut take = |r: Result<&'static str, String>, what: &str| -> String {
        match r {
            Ok(s) => String::from(s),
            Err(e) => {
                serial_println!("[quarry2] fixture {} FAIL: {}", what, e);
                fails.push(String::from(what));
                String::from("FAIL")
            }
        }
    };
    let columns = take(leg_columns(), "columns");
    let sort = take(leg_sort(), "sort");
    let types = take(leg_types(), "types");
    #[cfg(feature = "facet")]
    let (gif, stepper) = match crate::video::facet::anim::selftest_leg() {
        Ok((frames, stepper)) => (frames.map(|n| alloc::format!("{}", n)).unwrap_or_else(|| String::from("skip")), String::from(stepper)),
        Err(e) => {
            serial_println!("[quarry2] fixture frames FAIL: {}", e);
            fails.push(String::from("frames"));
            (String::from("FAIL"), String::from("FAIL"))
        }
    };
    #[cfg(not(feature = "facet"))]
    let (gif, stepper) = (String::from("skip"), String::from("skip(no-facet)"));
    let (disk_ty, origin) = match crate::video::renderwedge::run_bounded("quarry2-disk", leg_disk, DISK_BOUND_MS) {
        crate::video::renderwedge::Bounded::Done(Ok(Some((t, o)))) => (t, o),
        crate::video::renderwedge::Bounded::Done(Ok(None)) => (String::from("skip"), String::from("skip(no-volume)")),
        crate::video::renderwedge::Bounded::Done(Err(e)) => {
            serial_println!("[quarry2] fixture disk FAIL: {}", e);
            fails.push(String::from("disk"));
            (String::from("FAIL"), String::from("FAIL"))
        }
        crate::video::renderwedge::Bounded::Timeout(t) => {
            // RENDERWEDGE (B520): flight 28's wedge — the leg never came back; the shell job does.
            serial_println!("[quarry2] fixture disk FAIL: timeout ms={} job={} holder={} (the leg is abandoned on its own task)", t.ms, t.job_tid, t.holder);
            fails.push(String::from("disk"));
            (String::from("FAIL"), String::from("FAIL(timeout)"))
        }
    };
    serial_println!(
        ":: QUARRY2: columns={} sort={} types={} gif_frames={} stepper={} listing_type={} origin={} -> {} ::",
        columns,
        sort,
        types,
        gif,
        stepper,
        disk_ty.replace(' ', "_"),
        origin,
        if fails.is_empty() { "PASS" } else { "FAIL" }
    );
}

/// ROOTDISK2 (B401, R99 "Quarry shows `boot` with a lock glyph"): a padlock one glyph cell wide after the name — a
/// shackle (two posts and a bar) over a solid body, in the row's ink; clipped at `max_x`.
fn lock_glyph(px: &mut [u32], g: &Geom, x: usize, y: usize, max_x: usize, ink: u32) {
    let (w, h) = (g.cell_w().max(5), g.cell_h().max(8));
    if x + w > max_x {
        return;
    }
    let t = (w / 6).max(1);
    let body_y = y + h * 9 / 20;
    let body_h = (h * 8 / 20).max(3);
    let top = y + h * 3 / 20;
    fill(px, g, x, body_y, w, body_h, ink);
    fill(px, g, x + t, top, w.saturating_sub(2 * t), t, ink);
    fill(px, g, x + t, top, t, body_y - top, ink);
    fill(px, g, x + w - 2 * t, top, t, body_y - top, ink);
}

/// FOLDERVIEW (B424): `View ▸ Use as Default` — the current widths and sort become Principia's default, written on
/// the next service pass (the same latched write QUARRY2's header press used to make).
pub(super) fn persist_default() {
    PERSIST.store(true, Ordering::Release);
}

// ── QUARRYRELIST (rmbp-ledger B824): `tests quarryio`'s relist leg ──────────────────────────────────────────────

/// Rows in the relist leg's probe folder, and the bound on the install's MODEL hold.
const RELIST_ROWS: usize = 200;
const RELIST_HELD_US: u64 = 5_000;

/// The leg's verdict and its line terms.
struct RelistLeg {
    ok: bool,
    terms: String,
}

/// `<dir>/RELIST` with [`RELIST_ROWS`] files, opened in the window, then `livedir::relist_probe`: declined under a
/// PaintMark, a read the generation outlived dropped, a relist read off the lock with its MODEL hold under the bound.
/// `relist_rows=<n> relist_held_us=<n> off_lock=<ok|FAIL> paint_defer=<ok|FAIL> stale=<dropped|FAIL>`.
fn relist_leg(dir: &str) -> RelistLeg {
    use crate::fs::vfs::KERNEL_PRINCIPAL as P;
    let t = crate::shell::vfs_mount_table();
    let sub = join(dir, "RELIST");
    if super::ops::op_mkdir(&sub).is_err() {
        return RelistLeg { ok: false, terms: String::from("relist=FAIL(mkdir)") };
    }
    for i in 0..RELIST_ROWS {
        let _ = t.create(&join(&sub, &alloc::format!("R{:03}", i)), NodeKind::File, P);
    }
    if !super::open_at(&sub) {
        return RelistLeg { ok: false, terms: String::from("relist=FAIL(open)") };
    }
    let bump_at = join(&sub, "BUMP");
    let bump = || {
        let _ = crate::shell::vfs_mount_table().create(&bump_at, NodeKind::File, P);
    };
    let p = super::livedir::relist_probe(&bump);
    let (rows, held, locked) = p.done.as_ref().map_or((0, u64::MAX, usize::MAX), |d| (d.rows, d.held_us, d.locked_reads));
    let off_lock = p.done.is_some() && locked == 0;
    let nl = nav_leg(dir, &sub, p.done.as_ref().map(|d| d.show_io)); // NAVREAD (B834): a navigation into RELIST, read off MODEL (file tail)
    let ok = off_lock && p.paint_defer && p.stale_dropped && rows > RELIST_ROWS && held <= RELIST_HELD_US && nl.ok;
    let terms = alloc::format!(
        "relist_rows={} relist_held_us={} off_lock={} paint_defer={} stale={} {}",
        rows,
        if held == u64::MAX { String::from("-") } else { alloc::format!("{}", held) },
        if off_lock { "ok" } else { "FAIL" },
        if p.paint_defer { "ok" } else { "FAIL" },
        if p.stale_dropped { "dropped" } else { "FAIL" },
        nl.terms
    );
    RelistLeg { ok, terms }
}

// ── NAVREAD (rmbp-ledger B834): `tests quarryio`'s navigation leg ───────────────────────────────────────────────

/// From `dir` (QIOTMP) into `sub` (RELIST, [`RELIST_ROWS`] files + BUMP) through `livedir::nav_probe`: deferred under the
/// Door, declined under a PaintMark, a superseded read dropped, the newer one installed off the lock under the bound.
/// `nav_rows=<n> nav_held_us=<n> nav_off_lock=<ok|FAIL> nav_deferred=<ok|FAIL> nav_paint_defer=<ok|FAIL> nav_stale=<dropped|FAIL>`.
/// RELISTREAD (B853): then the keys' doors, a dropped Back's history, a deferred disclosure, a negative entry, and
/// every install's show free of folder reads under MODEL (`relist_show_io` = the relist leg's install's).
fn nav_leg(dir: &str, sub: &str, relist_show_io: Option<u64>) -> RelistLeg {
    if !super::open_at(dir) {
        return RelistLeg { ok: false, terms: String::from("nav=FAIL(open)") };
    }
    let p = super::livedir::nav_probe(sub);
    let (rows, held, locked) = p.done.as_ref().map_or((0, u64::MAX, usize::MAX), |d| (d.rows, d.held_us, d.locked_reads));
    let off_lock = p.done.is_some() && locked == 0 && p.cwd_ok;
    // NAVTRAVEL (B841): Back from `sub` to `dir`, deferred and installed as a TRAVEL; EXPANDREAD: a cold tree row's
    // expand deferred and spliced off the lock — both under NAVREAD's bound.
    let tp = super::livedir::travel_probe(dir);
    let nav_travel = tp.deferred && tp.cwd_ok && tp.history == 1 && tp.done.as_ref().map_or(false, |d| d.locked_reads == 0 && d.held_us <= RELIST_HELD_US);
    let xp = super::livedir::expand_probe();
    let (xheld, xlocked) = xp.done.as_ref().map_or((u64::MAX, usize::MAX), |d| (d.held_us, d.locked_reads));
    let expand_ok = xp.deferred && xlocked == 0 && xheld <= RELIST_HELD_US;
    // RELISTREAD (B853): KEYTRAVEL, TRAVELDROP, DISCLOSEREAD, RELISTERR, SHOWFOLDERIO — each install under the bound.
    let under = |d: &Option<super::livedir::Navigated>| d.as_ref().map_or(false, |d| d.held_us <= RELIST_HELD_US);
    let kp = super::livedir::key_probe(dir, sub);
    let key_ok = kp.forward_ok && kp.left_ok && under(&kp.forward) && under(&kp.left);
    let drop_ok = super::livedir::drop_probe(dir);
    let _ = super::open_at(dir);
    let leaf = sub.rsplit('/').next().unwrap_or(sub);
    let dp = super::livedir::disclose_probe(leaf);
    let (disc_ok, disc_held, disc_term) = match &dp {
        None => (true, u64::MAX, alloc::format!("skip(view={})", super::toolbar::mode_name(super::toolbar::view()))),
        Some((deferred, done)) => {
            let held = done.as_ref().map_or(u64::MAX, |d| d.held_us);
            let ok = *deferred && done.as_ref().map_or(false, |d| d.kids > RELIST_ROWS && d.locked_reads == 0) && held <= RELIST_HELD_US;
            (ok, held, String::from(if ok { "ok" } else { "FAIL" }))
        }
    };
    let (neg_ok, neg) = super::livedir::neg_probe(&join(dir, "GONE"));
    let neg_ok = neg_ok && under(&neg);
    let _ = super::open_at(dir);
    let show_io_ok = relist_show_io == Some(0)
        && [&p.done, &tp.done, &kp.forward, &kp.left, &neg].iter().all(|d| d.as_ref().map_or(false, |d| d.show_io == 0));
    let ok = off_lock && p.deferred && p.paint_defer && p.stale_dropped && rows > RELIST_ROWS && held <= RELIST_HELD_US && nav_travel && expand_ok
        && key_ok && drop_ok && disc_ok && neg_ok && show_io_ok;
    let okw = |b: bool| if b { "ok" } else { "FAIL" };
    let terms = alloc::format!(
        "nav_rows={} nav_held_us={} nav_off_lock={} nav_deferred={} nav_paint_defer={} nav_stale={} nav_travel={} history={} expand_deferred={} expand_held_us={} key_travel={} drop_history={} disclose_deferred={} disclose_held_us={} neg_cache={} show_io_off_lock={}",
        rows,
        if held == u64::MAX { String::from("-") } else { alloc::format!("{}", held) },
        if off_lock { "ok" } else { "FAIL" },
        if p.deferred { "ok" } else { "FAIL" },
        if p.paint_defer { "ok" } else { "FAIL" },
        if p.stale_dropped { "dropped" } else { "FAIL" },
        if nav_travel { "ok" } else { "FAIL" },
        tp.history,
        if expand_ok { "ok" } else { "FAIL" },
        if xheld == u64::MAX { String::from("-") } else { alloc::format!("{}", xheld) },
        okw(key_ok),
        okw(drop_ok),
        disc_term,
        if disc_held == u64::MAX { String::from("-") } else { alloc::format!("{}", disc_held) },
        okw(neg_ok),
        okw(show_io_ok)
    );
    RelistLeg { ok, terms }
}

/// `tests saveturn`: the six values as they are, others in their place, and those of `t`.
#[cfg(all(feature = "wc", feature = "unafs", feature = "witness", target_arch = "x86_64"))]
pub(super) mod six {
    use super::*;
    pub type Six = ([usize; 4], SortKey, bool);
    const FOUR: [Col; 4] = [Col::Size, Col::Modified, Col::Type, Col::Origin];

    pub fn now() -> Six {
        let st = COLS.lock();
        (FOUR.map(|c| st.widths.of(c)), st.key, st.desc)
    }

    /// Put them in the window and have them written, as the View menu's "Use as Default" does.
    pub fn put(v: &Six) {
        {
            let mut st = COLS.lock();
            for (c, w) in FOUR.into_iter().zip(v.0) {
                st.widths.set(c, w);
            }
            (st.key, st.desc) = (v.1, v.2);
        }
        persist_default();
    }

    pub fn other(v: &Six) -> Six {
        let key = if v.1 == SortKey::Size { SortKey::Mtime } else { SortKey::Size };
        (v.0.map(|w| if w > W_MIN + 1 { w - 1 } else { w + 1 }), key, !v.2)
    }

    /// How many of the six `t` (the files) holds.
    pub fn found(t: &prefs_core::PrefTree, v: &Six) -> usize {
        let int = |c: Col| t.get(NS, c.pref_key()).and_then(|x| x.as_int());
        FOUR.into_iter().zip(v.0).filter(|(c, w)| int(*c) == Some(*w as i64)).count()
            + t.get(NS, "sort.key").and_then(|x| x.as_str().map(|s| s == v.1.name())).unwrap_or(false) as usize
            + (t.get(NS, "sort.desc").and_then(|x| x.as_bool()) == Some(v.2)) as usize
    }

    pub fn asked() -> bool {
        PERSIST.load(Ordering::Acquire)
    }
}
