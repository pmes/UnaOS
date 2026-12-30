//! The font database (AETHERFONT, SR61): every outline face under the host's font directories, read with
//! `font_core` (sfnt + `name` + `OS/2`), indexed by family name, and the CSS Fonts 4 face selection over it.
//!
//! - Discovery: fontconfig's `<dir>`s ([`crate::fontconfig::Config`]) walked for `.ttf/.otf/.ttc/.otc`; each
//!   face of a collection is a record. Bitmap-only faces (no `glyf`/`CFF`, e.g. CBDT emoji) and Type 1 files
//!   are not readable by font_core and are skipped.
//! - Family lookup (Chromium on Linux, `FontCache::GetFontPlatformData` → Skia's fontconfig interface): an
//!   installed family of that name; else, for the names Skia lets fontconfig substitute freely (`sans`,
//!   `serif`, `monospace`), fontconfig's first installed alias; else a metric-compatible alias only
//!   (Skia's `FontEquivClass`: Arial ≡ Liberation Sans ≡ Arimo, Times New Roman ≡ Liberation Serif ≡ Tinos,
//!   …), found through fontconfig's alias expansion. Any other substitute is refused, so the next family
//!   of the CSS list is tried.
//! - Generic families map through ONE per-OS table, [`generics_for`] (AETHER-MACGENERICS, SR418): on Linux
//!   Chromium's Linux defaults (`standard`/`serif` "Times New Roman", `sans-serif` "Arial", `monospace`
//!   "Monospace", `cursive` "Comic Sans MS", `fantasy` "Impact", `system-ui` "sans"), on macOS Chromium-mac's
//!   (Times, Helvetica, Courier, Apple Chancery, Papyrus, the SF system face), each a candidate list tried
//!   through [`FontDb::resolve_family`].
//! - Face selection inside a family: css-fonts-4 §5.2 (font-stretch, then font-style, then font-weight),
//!   then synthesis as Blink's primary road decides it: bold when the wanted weight exceeds the face's by more than 200,
//!   oblique when italic/oblique is wanted and the face is upright (the fallback and webfont roads: [`synthesis_threshold`]).
//! - Per-character system fallback: the faces in the order fontconfig sorts `sans-serif` (its alias rules
//!   applied in configuration order), which is the list `gfx::GetFontForCharacter` walks for a character
//!   none of the CSS families covers.

use crate::fontconfig::{family_eq, Config};
use font_core::Font;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// font-style, as matched (css-fonts-4 §2.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Slant {
    #[default]
    Normal,
    Italic,
    Oblique,
}

/// The selection-relevant facts of one face.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub weight: f32,
    pub slant: Slant,
    /// font-stretch as a percentage (usWidthClass 1..9 → 50..200 %).
    pub stretch: f32,
}

impl Default for Style {
    fn default() -> Self {
        Style { weight: 400.0, slant: Slant::Normal, stretch: 100.0 }
    }
}

/// One discovered face.
#[derive(Clone, Debug)]
pub struct FaceInfo {
    pub path: PathBuf,
    pub index: u32,
    /// Family names (name IDs 1 and 16, every language), English first.
    pub families: Vec<String>,
    /// Full names (4) and PostScript names (6), for `@font-face local()`.
    pub full_names: Vec<String>,
    pub style: Style,
}

/// usWidthClass → percentage (OpenType OS/2).
pub fn width_class_percent(w: u16) -> f32 {
    match w {
        1 => 50.0,
        2 => 62.5,
        3 => 75.0,
        4 => 87.5,
        6 => 112.5,
        7 => 125.0,
        8 => 150.0,
        9 => 200.0,
        _ => 100.0,
    }
}

/// The selection style of a parsed face: OS/2 weight/width; italic from fsSelection bit 0 (or head.macStyle
/// bit 1), oblique from fsSelection bit 9.
pub fn style_of(f: &Font) -> Style {
    let (weight, stretch, sel) = match f.os2 {
        Some(o) => (o.weight_class, o.width_class, o.fs_selection),
        None => (if f.mac_style & 1 != 0 { 700 } else { 400 }, 5, 0),
    };
    let italic = sel & 1 != 0 || f.mac_style & 2 != 0;
    let slant = if sel & (1 << 9) != 0 {
        Slant::Oblique
    } else if italic {
        Slant::Italic
    } else {
        Slant::Normal
    };
    // Some legacy fonts store weight classes 1..9.
    let weight = if (1..=9).contains(&weight) { weight * 100 } else { weight.clamp(1, 1000) };
    Style { weight: weight as f32, slant, stretch: width_class_percent(stretch) }
}

/// Indexes every face of one font file from its headers only (AETHER-FONTDB-LAZY (SR419): [`faces_in_header`]);
/// the full bytes load on first use through [`crate::load_face`].
pub fn faces_in_file(path: &Path) -> Vec<FaceInfo> {
    faces_in_header(path).0
}

/// Every face of a font file held whole in memory.
pub fn faces_in_bytes(data: &[u8], path: &Path) -> Vec<FaceInfo> {
    let mut out = Vec::new();
    for i in 0..Font::face_count(data).min(64) {
        let Ok(f) = Font::parse_face(data, i) else { continue };
        if matches!(f.outlines, font_core::Outlines::None) {
            continue;
        }
        out.extend(face_record(&f, path, i));
    }
    out
}

/// The index record of one parsed face (AETHER-FONTDB-LAZY (SR419): the ONE builder both the whole-file and the
/// header path use): family names (IDs 1 and 16), full and PostScript names, the selection style.
fn face_record(f: &Font, path: &Path, index: u32) -> Option<FaceInfo> {
    let families = font_core::name::family_names(f);
    if families.is_empty() {
        return None;
    }
    let mut full_names = font_core::name::values(f, font_core::name::FULL_NAME);
    full_names.extend(font_core::name::values(f, font_core::name::POSTSCRIPT));
    Some(FaceInfo { path: path.to_path_buf(), index, families, full_names, style: style_of(f) })
}

fn walk_dir(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if depth > 16 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk_dir(&p, out, depth + 1);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc" | "otc"))
        {
            out.push(p);
        }
    }
}

/// css-fonts-4 §5.2 step 4: the index of the face that best matches `want` (None when `cands` is empty).
pub fn match_style(cands: &[Style], want: Style) -> Option<usize> {
    if cands.is_empty() {
        return None;
    }
    let mut idx: Vec<usize> = (0..cands.len()).collect();
    // font-stretch: ≤ 100% prefers narrower (closest first), then wider; > 100% the reverse.
    let pick_stretch = |idx: &[usize]| -> f32 {
        let w = want.stretch;
        let narrower = idx
            .iter()
            .map(|&i| cands[i].stretch)
            .filter(|&s| s <= w)
            .fold(None, |a: Option<f32>, s| Some(a.map_or(s, |a| a.max(s))));
        let wider = idx
            .iter()
            .map(|&i| cands[i].stretch)
            .filter(|&s| s > w)
            .fold(None, |a: Option<f32>, s| Some(a.map_or(s, |a| a.min(s))));
        if w <= 100.0 {
            narrower.or(wider).unwrap()
        } else {
            wider.or(narrower).unwrap()
        }
    };
    let s = pick_stretch(&idx);
    idx.retain(|&i| cands[i].stretch == s);
    // font-style: italic → italic, oblique, normal; oblique → oblique, italic, normal; normal → normal,
    // oblique, italic.
    let order: [Slant; 3] = match want.slant {
        Slant::Italic => [Slant::Italic, Slant::Oblique, Slant::Normal],
        Slant::Oblique => [Slant::Oblique, Slant::Italic, Slant::Normal],
        Slant::Normal => [Slant::Normal, Slant::Oblique, Slant::Italic],
    };
    if let Some(sl) = order.iter().find(|sl| idx.iter().any(|&i| cands[i].slant == **sl)) {
        idx.retain(|&i| cands[i].slant == *sl);
    }
    // font-weight.
    let w = want.weight;
    let ws: Vec<(usize, f32)> = idx.iter().map(|&i| (i, cands[i].weight)).collect();
    if let Some(&(i, _)) = ws.iter().find(|(_, x)| *x == w) {
        return Some(i);
    }
    let below = |lim: f32| ws.iter().filter(|(_, x)| *x < lim).max_by(|a, b| a.1.total_cmp(&b.1)).map(|p| p.0);
    let above = |lim: f32| ws.iter().filter(|(_, x)| *x > lim).min_by(|a, b| a.1.total_cmp(&b.1)).map(|p| p.0);
    let r = if (400.0..=500.0).contains(&w) {
        ws.iter()
            .filter(|(_, x)| *x > w && *x <= 500.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|p| p.0)
            .or_else(|| below(w))
            .or_else(|| above(500.0))
    } else if w < 400.0 {
        below(w).or_else(|| above(w))
    } else {
        above(w).or_else(|| below(w))
    };
    r.or(Some(idx[0]))
}

/// Blink's PRIMARY-road synthesis decision for a chosen face (font_cache_skia.cc `FontCache::CreateFontPlatformData`): (synthetic bold, synthetic oblique).
pub fn synthesis(face: Style, want: Style) -> (bool, bool) {
    let bold = want.weight > face.weight + 200.0;
    let oblique = want.slant != Slant::Normal && face.slant == Slant::Normal;
    (bold, oblique)
}

/// Skia's `FontEquivClass` (SkFontConfigInterface_direct.cpp): families whose metrics are interchangeable,
/// so a fontconfig substitute within the class is accepted.
const EQUIV: &[&[&str]] = &[
    &["Arial", "Arimo", "Liberation Sans"],
    &["Times New Roman", "Tinos", "Liberation Serif"],
    &["Courier New", "Cousine", "Liberation Mono"],
    &["Symbol", "Symbol Neu"],
    &["MS PGothic", "ＭＳ Ｐゴシック", "Noto Sans CJK JP", "IPAPGothic", "MotoyaG04Gothic"],
    &["MS Gothic", "ＭＳ ゴシック", "Noto Sans Mono CJK JP", "IPAGothic", "MotoyaG04GothicMono"],
    &["MS PMincho", "ＭＳ Ｐ明朝", "IPAPMincho", "MotoyaG04Mincho"],
    &["MS Mincho", "ＭＳ 明朝", "IPAMincho", "MotoyaG04MinchoMono"],
    &["SimSun", "宋体", "Song ASC"],
    &["NSimSun", "新宋体", "Song ASC"],
    &["SimHei", "黑体", "Noto Sans CJK SC", "Source Han Sans SC"],
    &["PMingLiU", "新細明體", "AR PL UMing TW"],
    &["MingLiU", "細明體", "AR PL UMing TW MBE"],
    &["Cambria", "Caladea"],
    &["Calibri", "Carlito"],
];

fn equivalent(a: &str, b: &str) -> bool {
    EQUIV.iter().any(|class| class.iter().any(|x| family_eq(x, a)) && class.iter().any(|x| family_eq(x, b)))
}

/// A family name Skia lets fontconfig substitute for freely (`IsFallbackFontAllowed`).
fn substitutable(name: &str) -> bool {
    ["sans", "serif", "monospace"].iter().any(|g| name.eq_ignore_ascii_case(g))
}

/// The database: faces, config, and the derived orders.
pub struct FontDb {
    pub faces: Vec<FaceInfo>,
    pub config: Config,
    /// Family-name resolution cache: lower-cased CSS name → canonical installed family (or none).
    resolved: Mutex<HashMap<String, Option<String>>>,
    /// The per-character fallback order (face indices): fontconfig's sort of `sans-serif`.
    fallback: OnceLock<Vec<usize>>,
    /// AETHER-FONTDB-LAZY (SR419): the bytes `discover` read to build the index (0 for [`FontDb::from_faces`]).
    bytes_read: u64,
    /// AETHERFONTDBFALLBACK (SR425): each face's coverage from its `cmap` table alone, read on first need by [`FontDb::covers`]
    /// (None = file unreadable, empty = no cmap), and the bytes those bounded reads took; AETHERFONTDBCACHECMAP (SR697): ranges, seeded from the index.
    cmaps: Vec<OnceLock<Option<crate::db_cache::Coverage>>>,
    scan_bytes: AtomicU64,
    /// AETHERFONTDBCACHE (SR684): what the persisted index answered for this discovery (Off for [`FontDb::from_faces`]).
    cache: crate::db_cache::State,
}

impl FontDb {
    /// Builds the database from fontconfig's directories (once per process: [`db`]).
    /// AETHER-FONTDB-LAZY (SR419): each file is indexed from its headers ([`faces_in_header`]), never read whole.
    pub fn discover(config: Config) -> FontDb {
        let t0 = std::time::Instant::now();
        let mut files = Vec::new();
        for d in &config.dirs {
            walk_dir(d, &mut files, 0);
        }
        files.dedup();
        let (cached, seeds, cache, dups) = crate::db_cache::load(&config, &files); // AETHERFONTDBCACHE (SR684): a hit skips the header reads
        let mut faces = Vec::new();
        let mut bytes_read = 0u64;
        for f in files.iter().filter(|_| cached.is_none()) {
            let (v, n) = faces_in_header(f);
            faces.extend(v);
            bytes_read += n;
        }
        let mut swept = 0; let faces = cached.unwrap_or_else(|| { swept = crate::db_cache::store(&config, &files, &faces, cache, &[]); faces }); // AETHERFONTDBCACHE (SR684); AETHERFONTDBCACHESWEEP (SR770): the swept count
        let compacted = crate::db_cache::compact(&config, &files, &faces, cache, dups, &seeds, &mut swept); // AETHERFONTDBCACHECOMPACT (SR791): the hit arm's one rewrite
        eprintln!(
            "[fonts] discover files={} bytes_read={} faces={} ms={} cache={}",
            files.len(),
            bytes_read / 1024,
            faces.len(),
            t0.elapsed().as_millis(),
            crate::db_cache::compact_word(crate::db_cache::cache_word(cache, swept), compacted)
        );
        let (cmaps, scan_bytes) = (crate::db_cache::seed(faces.len(), seeds), AtomicU64::new(0)); // AETHERFONTDBFALLBACK (SR425); AETHERFONTDBCACHECMAP (SR697) seeds
        FontDb { faces, config, resolved: Mutex::new(HashMap::new()), fallback: OnceLock::new(), bytes_read, cmaps, scan_bytes, cache }
    }

    /// A database over explicit faces (tests).
    pub fn from_faces(faces: Vec<FaceInfo>, config: Config) -> FontDb {
        let (cmaps, scan_bytes) = ((0..faces.len()).map(|_| OnceLock::new()).collect(), AtomicU64::new(0)); // AETHERFONTDBFALLBACK (SR425)
        FontDb { faces, config, resolved: Mutex::new(HashMap::new()), fallback: OnceLock::new(), bytes_read: 0, cmaps, scan_bytes, cache: crate::db_cache::State::Off }
    }

    /// AETHER-FONTDB-LAZY (SR419): the bytes [`FontDb::discover`] read to index the faces.
    pub fn discover_bytes(&self) -> u64 {
        self.bytes_read
    }

    /// The faces of an installed family (exact name, fontconfig comparison).
    pub fn family_faces(&self, family: &str) -> Vec<usize> {
        (0..self.faces.len()).filter(|&i| self.faces[i].families.iter().any(|f| family_eq(f, family))).collect()
    }

    fn installed(&self, family: &str) -> Option<String> {
        self.faces.iter().find_map(|f| f.families.iter().find(|n| family_eq(n, family)).cloned())
    }

    /// The installed family a CSS family NAME resolves to (see the module comment), or None when Chromium
    /// would move on to the next family of the list.
    pub fn resolve_family(&self, name: &str) -> Option<String> {
        let key = name.to_lowercase();
        if let Some(r) = self.resolved.lock().ok().and_then(|m| m.get(&key).cloned()) {
            return r;
        }
        let r = self.installed(name).or_else(|| {
            // The generic that a configuration gives a name it does not know is for a generic name alone: Skia takes no stranger for another.
            let expanded = self.config.expand_by(&[name], substitutable(name));
            expanded.iter().find_map(|cand| {
                let inst = self.installed(cand)?;
                (substitutable(name) || equivalent(name, &inst)).then_some(inst)
            })
        });
        if let Ok(mut m) = self.resolved.lock() {
            m.insert(key, r.clone());
        }
        r
    }

    /// The best face of `family` for `want`, with its synthesis flags.
    pub fn select(&self, family: &str, want: Style) -> Option<(usize, bool, bool)> {
        let idx = self.family_faces(family);
        let styles: Vec<Style> = idx.iter().map(|&i| self.faces[i].style).collect();
        let k = fc_match_style(&styles, want)?; // AETHERFALLBACKFCPATTERN (SR780): fontconfig's slant / weight / width distance (Chromium Linux matchFamilyName and the fallback FcFontSort); webfont.rs keeps match_style (css-fonts-4 §5.2)
        let (b, o) = synthesis(styles[k], want);
        Some((idx[k], b, o))
    }

    /// Faces in fontconfig's `sans-serif` sort order: by the first family of the alias-expanded pattern each
    /// face answers to; faces answering to none follow, those covering basic Latin (fontconfig's `en` lang
    /// test) first, then in discovery order.
    pub fn fallback_order(&self) -> &[usize] {
        self.fallback.get_or_init(|| {
            let (t0, b0) = (std::time::Instant::now(), self.scan_bytes()); // AETHERFONTDBFALLBACK (SR425)
            let mut scanned = 0usize;
            let expanded = self.config.expand(&["sans-serif"]);
            let rank = |f: &FaceInfo| -> usize {
                f.families
                    .iter()
                    .filter_map(|n| expanded.iter().position(|e| family_eq(e, n)))
                    .min()
                    .unwrap_or(usize::MAX)
            };
            let mut idx: Vec<(usize, usize, (f32, f32, f32), usize)> = self
                .faces
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let r = rank(f);
                    // inside one family the regular face first (the pattern asks for weight 400, roman)
                    let st =
                        fc_default_key(f.style); // AETHERFALLBACKFCPATTERNORDER (SR787): fontconfig's distance to the default pattern
                    (r, if r == usize::MAX { scanned += 1; latin_rank(self, i) } else { 0 }, st, i)
                })
                .collect();
            idx.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let kb = (self.scan_bytes() - b0) / 1024;
            eprintln!("[fonts] fallback faces={scanned} bytes_read={kb} ms={}", t0.elapsed().as_millis());
            idx.into_iter().map(|t| t.3).collect()
        })
    }
}

/// 0 when the face's cmap covers a–z (fontconfig's `en` orthography), else 1; 2 when its file is unreadable.
/// AETHERFONTDBFALLBACK (SR425): read through [`FontDb::covers`] (the cmap table alone), never a whole load.
fn latin_rank(db: &FontDb, i: usize) -> usize {
    match ('a'..='z').map(|c| db.covers(i, c)).try_fold(true, |all, v| v.map(|v| all && v)) {
        None => 2,
        Some(true) => 0,
        Some(false) => 1,
    }
}

/// The process-wide database, discovered on first use.
pub fn db() -> &'static FontDb {
    static DB: OnceLock<FontDb> = OnceLock::new();
    DB.get_or_init(|| FontDb::discover(Config { cache_dir: CACHE_DIR.get().cloned().or_else(default_cache_dir), ..Config::system() })) // AETHERFONTDBCACHE (SR684); AETHERFONTDBCACHESHARED (SR738): the XDG default when unset
}

// AETHER-FONTDB-LAZY (SR419): discovery from the headers. A face file is indexed from its table directory and the
// five tables a record needs (`head`, `maxp`, `hhea`, `name`, `OS/2`), each read by offset; font_core parses them
// from a small sfnt assembled of those tables, so the name / OS/2 / head parsers stay font_core's own. The full
// bytes load on first use (`crate::load_face` -> `file_bytes`).

/// A table larger than this is treated as absent (a `name` or `OS/2` table is a few KB).
const HEADER_TABLE_CAP: u32 = 4 << 20;

/// Bounded reads of one font file, counting the bytes read.
struct HeaderReader {
    file: std::fs::File,
    len: u64,
    read: u64,
}

impl HeaderReader {
    fn open(path: &Path) -> Option<HeaderReader> {
        let file = std::fs::File::open(path).ok()?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        Some(HeaderReader { file, len, read: 0 })
    }

    fn at(&mut self, off: u64, len: usize) -> Option<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        if off.checked_add(len as u64)? > self.len {
            return None;
        }
        self.file.seek(SeekFrom::Start(off)).ok()?;
        let mut v = vec![0u8; len];
        self.file.read_exact(&mut v).ok()?;
        self.read += len as u64;
        Some(v)
    }

    /// The table-directory offset of every face of the file (a TTC's offset table, at most 64, else the one sfnt
    /// at 0). AETHERFONTDBFALLBACK (SR425): this, [`Self::directory`], [`Self::entry`] and [`Self::table`] are
    /// SR419's reads lifted out of `faces_in_header` / `face_from_header` so the fallback scan's cmap read
    /// ([`face_cmap`]) goes through the same ONE bounded reader.
    fn face_dirs(&mut self) -> Vec<u32> {
        match self.at(0, 12) {
            Some(h) if be32(&h, 0) == Some(0x7474_6366) => {
                let n = be32(&h, 8).unwrap_or(0).min(64) as usize;
                self.at(12, 4 * n).map(|o| (0..n).filter_map(|i| be32(&o, 4 * i)).collect()).unwrap_or_default()
            }
            Some(_) => vec![0],
            None => Vec::new(),
        }
    }

    /// The face directory at `dir`: its sfnt version and its 16-byte table records.
    fn directory(&mut self, dir: u64) -> Option<(u32, Vec<u8>)> {
        let hdr = self.at(dir, 12)?;
        let version = be32(&hdr, 0)?;
        let num_tables = be16(&hdr, 4)? as usize;
        Some((version, self.at(dir + 12, 16 * num_tables)?))
    }

    /// (offset, length) of the first record of `tag` whose range lies in the file, as `Font::table` finds it.
    fn entry(&self, recs: &[u8], tag: &[u8; 4]) -> Option<(u32, u32)> {
        let e = recs.chunks_exact(16).find(|e| &e[..4] == tag)?;
        let (off, len) = (be32(e, 8)?, be32(e, 12)?);
        (off as u64 + len as u64 <= self.len).then_some((off, len))
    }

    /// A table's bytes by `tag`, read by offset (absent, past the file or over [`HEADER_TABLE_CAP`]: None).
    fn table(&mut self, recs: &[u8], tag: &[u8; 4]) -> Option<Vec<u8>> {
        let (off, len) = self.entry(recs, tag)?;
        if len > HEADER_TABLE_CAP {
            return None;
        }
        self.at(off as u64, len as usize)
    }
}

fn be16(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

fn be32(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

/// Every face of one font file, indexed from its headers, and the bytes read to do it. A face is skipped exactly
/// where `Font::parse_face` and the outline check of [`faces_in_bytes`] skip it, except that the outline tables'
/// CONTENT is not read: a face whose `CFF ` or glyph data is malformed is indexed and fails at `load_face`.
pub fn faces_in_header(path: &Path) -> (Vec<FaceInfo>, u64) {
    let Some(mut r) = HeaderReader::open(path) else { return (Vec::new(), 0) };
    let dirs = r.face_dirs();
    let mut out = Vec::new();
    for (i, &dir) in dirs.iter().enumerate() {
        if let Some(face) = face_from_header(&mut r, path, dir as u64, i as u32) {
            out.push(face);
        }
    }
    (out, r.read)
}

/// One face of a file from its table directory at `dir`.
fn face_from_header(r: &mut HeaderReader, path: &Path, dir: u64, index: u32) -> Option<FaceInfo> {
    let (version, recs) = r.directory(dir)?;
    let entry = |r: &HeaderReader, tag: &[u8; 4]| r.entry(&recs, tag);
    let head = r.table(&recs, b"head")?;
    let maxp = r.table(&recs, b"maxp")?;
    let mut hhea = r.table(&recs, b"hhea")?;
    let name = r.table(&recs, b"name");
    let os2 = r.table(&recs, b"OS/2");
    // The skips `parse_face` makes beyond what it checks itself below: `hmtx` must hold numberOfHMetrics entries;
    // outlines are `glyf` + a long-enough `loca`, else `CFF ` (font.rs's outline rule).
    let num_glyphs = be16(&maxp, 4)? as usize;
    let num_hmetrics = be16(&hhea, 34)? as usize;
    if num_hmetrics == 0 || (entry(r, b"hmtx").map_or(0, |e| e.1) as usize) < 4 * num_hmetrics {
        return None;
    }
    let long = be16(&head, 50)? as i16 == 1;
    let outlines = match (entry(r, b"glyf"), entry(r, b"loca")) {
        (Some(_), Some(loca)) => loca.1 as usize >= (num_glyphs + 1) * if long { 4 } else { 2 },
        _ => entry(r, b"CFF ").is_some(),
    };
    if !outlines {
        return None;
    }
    // The header-only sfnt: the real tables, `hhea` claiming one metric and a 4-byte `hmtx` to hold it.
    hhea[34..36].copy_from_slice(&1u16.to_be_bytes());
    let hmtx = [0u8; 4];
    let mut tables: Vec<(&[u8; 4], &[u8])> =
        vec![(b"head", head.as_slice()), (b"maxp", maxp.as_slice()), (b"hhea", hhea.as_slice()), (b"hmtx", &hmtx[..])];
    if let Some(n) = &name {
        tables.push((b"name", n.as_slice()));
    }
    if let Some(o) = &os2 {
        tables.push((b"OS/2", o.as_slice()));
    }
    let sfnt = header_sfnt(version, &tables);
    let f = Font::parse_face(&sfnt, 0).ok()?;
    face_record(&f, path, index)
}

/// An sfnt of `tables` (offset table, directory, 4-aligned table data; checksums and the binary-search fields are
/// zero: `Font::parse_face` reads neither).
fn header_sfnt(version: u32, tables: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let n = tables.len();
    let mut out = Vec::new();
    out.extend_from_slice(&version.to_be_bytes());
    out.extend_from_slice(&(n as u16).to_be_bytes());
    out.extend_from_slice(&[0u8; 6]);
    let mut off = 12 + 16 * n;
    for (tag, data) in tables {
        out.extend_from_slice(*tag);
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&(off as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        off += data.len().next_multiple_of(4);
    }
    for (_, data) in tables {
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

// AETHERFONTDBFALLBACK (SR425): the per-character fallback's coverage from each face's cmap table alone, read
// through SR419's bounded reader; the whole file loads (`crate::load_face` -> `file_bytes`) only for the face picked.

/// Face `index`'s `cmap` table alone (its directory, then the table by offset; empty when absent, past the file or
/// over [`HEADER_TABLE_CAP`]), and the bytes read; None when the file or the face's directory is unreadable.
pub fn face_cmap(path: &Path, index: u32) -> Option<(Vec<u8>, u64)> {
    let mut r = HeaderReader::open(path)?;
    let dir = *r.face_dirs().get(index as usize)?;
    let (_, recs) = r.directory(dir as u64)?;
    let cmap = r.table(&recs, b"cmap").unwrap_or_default();
    Some((cmap, r.read))
}

impl FontDb {
    /// The face's cmap coverage (empty when it has none), read once with [`face_cmap`] unless the index seeded it.
    fn cmap_of(&self, i: usize) -> Option<std::borrow::Cow<'_, [(u32, u32)]>> {
        let read = || -> Option<crate::db_cache::Coverage> {
            let f = self.faces.get(i)?;
            let (t, n) = crate::db_cache::read_coverage(&self.config, self.cache, f)?; // AETHERFONTDBCACHECMAP (SR697)
            self.scan_bytes.fetch_add(n, Ordering::Relaxed);
            Some(t)
        };
        match self.cmaps.get(i) {
            Some(cell) => cell.get_or_init(read).as_deref().map(std::borrow::Cow::Borrowed),
            None => read().map(|b| std::borrow::Cow::Owned(b.into_vec())),
        }
    }

    /// Whether face `i` maps `c` (as `Font::glyph_index(c) != 0` would on the whole face); None when its file
    /// is unreadable.
    pub fn covers(&self, i: usize, c: char) -> Option<bool> {
        Some(crate::db_cache::covered(&self.cmap_of(i)?, c)) // AETHERFONTDBCACHECMAP (SR697): the held ranges
    }

    /// The bytes the bounded cmap reads have taken so far.
    pub fn scan_bytes(&self) -> u64 {
        self.scan_bytes.load(Ordering::Relaxed)
    }
}

// AETHER-MACGENERICS (SR418): the CSS generic families, ONE table per OS, keyed by the generic's CSS keyword.
// Linux: Chromium Linux's WebFontFamilySettings names, one candidate each (byte-identical to the names Aether
// handed the resolver before this table). macOS: Chromium-mac's (locale_settings_mac.grd: Times, Helvetica,
// Courier, Apple Chancery, Papyrus; system-ui the CoreText UI face, SFNS.ttf; ui-monospace SF Mono, then Menlo),
// each followed by the faces a stock Mac also carries. A stock Mac has no fonts.conf, so no alias rescues a name.
const LINUX_GENERICS: &[(&str, &[&str])] = &[
    ("serif", &["Times New Roman"]),
    ("sans-serif", &["Arial"]),
    ("monospace", &["Monospace"]),
    ("cursive", &["Comic Sans MS"]),
    ("fantasy", &["Impact"]),
    ("system-ui", &["sans"]),
];

const MACOS_GENERICS: &[(&str, &[&str])] = &[
    ("serif", &["Times", "Times New Roman"]),
    ("sans-serif", &["Helvetica", "Arial"]),
    ("monospace", &["Courier", "Menlo", "Courier New"]),
    ("cursive", &["Apple Chancery", "Comic Sans MS"]),
    ("fantasy", &["Papyrus", "Impact"]),
    ("system-ui", &["System Font", ".SF NS", "SF Pro", "Helvetica Neue", "Helvetica"]),
    // reached once Aether parses the ui-* generics (AETHER-UIGENERICS, owed)
    ("ui-monospace", &["SF Mono", ".SF NS Mono", "Menlo"]),
];

/// The generic-family table of an OS: (CSS keyword, candidate family names in preference order).
pub fn generics_for(macos: bool) -> &'static [(&'static str, &'static [&'static str])] {
    if macos { MACOS_GENERICS } else { LINUX_GENERICS }
}

impl FontDb {
    /// The family name a generic keyword hands the resolver on that OS: the first candidate
    /// [`FontDb::resolve_family`] answers, else the first candidate (a miss stays a miss downstream); a keyword
    /// the table has no row for is returned as itself (resolved as an ordinary family name).
    pub fn generic_in(&self, macos: bool, keyword: &'static str) -> &'static str {
        let Some((_, cands)) = generics_for(macos).iter().find(|(k, _)| k.eq_ignore_ascii_case(keyword)) else {
            return keyword;
        };
        cands.iter().copied().find(|c| self.resolve_family(c).is_some()).unwrap_or(cands[0])
    }
}

/// The family name a generic keyword resolves through on this host ([`FontDb::generic_in`] over the process
/// database). The first call logs the picks once:
/// `[fonts] generics os=<linux|macos> sans=<face|none> serif=<face|none> mono=<face|none> ui=<face|none>`.
pub fn generic_family(keyword: &'static str) -> &'static str {
    let d = db();
    let macos = cfg!(target_os = "macos");
    static LOG: std::sync::Once = std::sync::Once::new();
    LOG.call_once(|| {
        let pick = |k: &'static str| d.resolve_family(d.generic_in(macos, k)).unwrap_or_else(|| "none".to_string());
        eprintln!(
            "[fonts] generics os={} sans={} serif={} mono={} ui={}",
            if macos { "macos" } else { "linux" },
            pick("sans-serif"),
            pick("serif"),
            pick("monospace"),
            pick("system-ui")
        );
    });
    d.generic_in(macos, keyword)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(weight: f32, slant: Slant, stretch: f32) -> Style {
        Style { weight, slant, stretch }
    }

    /// css-fonts-4 §5.2 known answers.
    #[test]
    fn match_style_kat() {
        let n = Slant::Normal;
        let fam =
            [st(300.0, n, 100.0), st(400.0, n, 100.0), st(500.0, n, 100.0), st(700.0, n, 100.0), st(900.0, n, 100.0)];
        let pick = |w: f32| fam[match_style(&fam, st(w, n, 100.0)).unwrap()].weight;
        assert_eq!(pick(400.0), 400.0);
        assert_eq!(pick(450.0), 500.0, "400..500: heavier up to 500 first");
        assert_eq!(pick(600.0), 700.0, "> 500: heavier first");
        assert_eq!(pick(950.0), 900.0, "then lighter");
        assert_eq!(pick(350.0), 300.0, "< 400: lighter first");
        assert_eq!(pick(200.0), 300.0, "then heavier");
        let two = [st(300.0, n, 100.0), st(700.0, n, 100.0)];
        assert_eq!(two[match_style(&two, st(450.0, n, 100.0)).unwrap()].weight, 300.0, "450: lighter before > 500");
        // style: italic falls back to oblique before normal; normal prefers oblique over italic
        let sl = [st(400.0, Slant::Normal, 100.0), st(400.0, Slant::Oblique, 100.0), st(400.0, Slant::Italic, 100.0)];
        assert_eq!(sl[match_style(&sl[..2], st(400.0, Slant::Italic, 100.0)).unwrap()].slant, Slant::Oblique);
        let oi = [sl[1], sl[2]];
        assert_eq!(oi[match_style(&oi, st(400.0, Slant::Normal, 100.0)).unwrap()].slant, Slant::Oblique);
        // stretch is decided before style and weight: ≤ 100% narrower first, > 100% wider first
        let sw = [st(400.0, n, 75.0), st(700.0, n, 100.0), st(400.0, n, 125.0)];
        assert_eq!(sw[match_style(&sw, st(400.0, n, 87.5)).unwrap()].stretch, 75.0);
        assert_eq!(sw[match_style(&sw, st(400.0, n, 112.5)).unwrap()].stretch, 125.0);
        assert_eq!(sw[match_style(&sw, st(400.0, n, 100.0)).unwrap()].weight, 700.0, "the only 100% face");
        // Blink's synthesis
        assert_eq!(synthesis(st(400.0, n, 100.0), st(700.0, Slant::Italic, 100.0)), (true, true));
        assert_eq!(synthesis(st(500.0, n, 100.0), st(700.0, n, 100.0)), (false, false), "700 is not > 500 + 200");
        assert_eq!(synthesis(st(400.0, Slant::Italic, 100.0), st(400.0, Slant::Oblique, 100.0)), (false, false));
    }

    #[test]
    fn style_of_dejavu() {
        let Ok(d) = std::fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf") else { return crate::test_fetch::skipped("DejaVuSans-Bold.ttf is not installed here") };
        let f = Font::parse(&d).unwrap();
        assert_eq!(style_of(&f), st(700.0, Slant::Normal, 100.0));
        let Ok(d) = std::fs::read("/usr/share/fonts/truetype/liberation/LiberationSerif-Italic.ttf") else { return crate::test_fetch::skipped("LiberationSerif-Italic.ttf is not installed here") };
        assert_eq!(style_of(&Font::parse(&d).unwrap()).slant, Slant::Italic);
    }

    /// Family resolution as Chromium does it on this host, and the fallback order against `fc-match -s`.
    #[test]
    fn resolution_and_fallback_vs_fontconfig() {
        let db = db();
        if !crate::test_fetch::has_font("") {
            return;
        }
        let has = |f: &str| {
            let here = crate::test_fetch::has_font(f);
            assert!(!here || db.installed(f).is_some(), "{f} is installed and not in the database");
            here
        };
        if has("Liberation Sans") {
            assert_eq!(db.resolve_family("Arial").as_deref(), Some("Liberation Sans"), "metric-compatible");
            assert_eq!(db.resolve_family("arial").as_deref(), Some("Liberation Sans"));
        }
        if has("Liberation Serif") {
            assert_eq!(db.resolve_family("Times New Roman").as_deref(), Some("Liberation Serif"));
        }
        if has("DejaVu Sans Mono") {
            assert_eq!(db.resolve_family("Monospace").as_deref(), Some("DejaVu Sans Mono"), "fontconfig's monospace");
        }
        assert_eq!(db.resolve_family("Helvetica Neue"), None, "a non-equivalent substitute is refused");
        assert_eq!(db.resolve_family("NoSuchFamily"), None);
        // fc-match -s sans-serif is the oracle for the fallback order (skipped without fontconfig's tools), for the families that the
        // host's configuration names. Behind them come those it does not name, in an order of fontconfig's own that is not ours
        // (HOST-REDS-10, SR2092): `own_faces_fallback_vs_fontconfig` judges that place with one face in it.
        let Some((of, wd)) = fallback_vs_fc(db, db.fallback_order(), None) else { return crate::test_fetch::skipped("fontconfig's fc-match is not here") };
        assert_eq!(of, wd, "family order (typographic family) of the first fc-match -s sans-serif faces");
        if wd.is_empty() {
            crate::test_fetch::skipped("no family that the configuration names for sans-serif is here");
        }
    }

    /// TEXT-HOST-SANS (LEDGER SR2091): `sans`, which is what `system-ui` is on Linux, is the configuration's sans-serif. By the rule of
    /// the stock fonts.conf, and by that of 49-sansserif.conf where the first is not there; a name no rule knows is still nobody's.
    #[test]
    fn sans_is_the_sans_serif_of_the_configuration() {
        let to = r#"<match target="pattern"><test qual="any" name="family"><string>sans</string></test><edit name="family" mode="assign" binding="same"><string>sans-serif</string></edit></match>"#;
        let last = r#"<match target="pattern"><test qual="all" name="family" compare="not_eq"><string>sans-serif</string></test><edit name="family" mode="append_last"><string>sans-serif</string></edit></match>"#;
        let alias = "<alias><family>sans-serif</family><prefer><family>Desk Sans</family><family>Noto Sans CJK SC</family></prefer></alias>";
        for rules in [to.to_string() + last, to.to_string(), last.to_string()] {
            let mut c = Config::default();
            c.read_str(&format!("<fontconfig>{rules}{alias}</fontconfig>"), Path::new("/etc/fonts"));
            let d = fake_db(&["Other", "Noto Sans CJK SC", "Desk Sans"], c);
            for name in ["sans", "Sans", d.generic_in(false, "system-ui")] {
                assert_eq!(d.resolve_family(name).as_deref(), Some("Desk Sans"), "{name}: {rules}");
            }
            for name in ["NoSuchFamily", "Helvetica Neue", "sans-seriff"] {
                assert_eq!(d.resolve_family(name), None, "{name}: {rules}");
            }
            // SimHei may have Noto Sans CJK SC in its place (Skia's table), but only from a rule about SimHei: fontconfig's own answer here
            // is Desk Sans, which Skia refuses.
            assert_eq!(d.resolve_family("SimHei"), None, "{rules}");
        }
        assert_eq!(fake_db(&["Desk Sans"], Config::default()).resolve_family("sans"), None, "no configuration names one");
    }

    /// TEXT-HOST-SANS (SR2091): the same questions to fc-match, with the same configuration and the faces of the tree.
    #[test]
    fn own_faces_families_vs_fontconfig() {
        let (db, file) = own_config("families");
        for (name, want) in [("sans", "Noto Sans"), ("serif", "Inter Variable"), ("monospace", "JetBrains Mono"), (db.generic_in(false, "system-ui"), "Noto Sans"), ("Nobody", "Noto Sans")] {
            let first = db.config.expand(&[name]).iter().find_map(|f| db.installed(f));
            assert_eq!(first.as_deref(), Some(want), "{name}");
            assert_eq!(db.resolve_family(name).as_deref(), (name != "Nobody").then_some(want), "{name}: a stranger is taken for a generic name alone");
            match std::process::Command::new("fc-match").args(["--format", "%{family}", name]).env("FONTCONFIG_FILE", &file).output() {
                Ok(o) => assert_eq!(String::from_utf8_lossy(&o.stdout), want, "fc-match {name}"),
                Err(_) => crate::test_fetch::skipped("fontconfig's fc-match is not here"),
            }
        }
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    /// A configuration of this test's own: the three faces of the tree (fonts/), what the stock files say of `sans` and of a name they do
    /// not know (fonts.conf, 49-sansserif.conf), and one family or two for each generic. The host's fonts and files are not in it.
    fn own_config(test: &str) -> (FontDb, PathBuf) {
        let dir = std::env::temp_dir().join(format!("text-host-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let not = |g: &str| format!(r#"<test qual="all" name="family" compare="not_eq"><string>{g}</string></test>"#);
        let alias = |g: &str, to: &[&str]| format!("<alias><family>{g}</family><prefer>{}</prefer></alias>", to.iter().map(|f| format!("<family>{f}</family>")).collect::<String>());
        let text = format!(
            r#"<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd"><fontconfig><dir>{}</dir><cachedir>{}</cachedir>
            <match target="pattern"><test qual="any" name="family"><string>sans</string></test><edit name="family" mode="assign" binding="same"><string>sans-serif</string></edit></match>
            <match target="pattern">{}{}{}<edit name="family" mode="append_last"><string>sans-serif</string></edit></match>{}{}{}</fontconfig>"#,
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts").canonicalize().unwrap().display(),
            dir.join("cache").display(),
            not("sans-serif"),
            not("serif"),
            not("monospace"),
            alias("sans-serif", &["Noto Sans", "Inter Variable"]),
            alias("serif", &["Inter Variable"]),
            alias("monospace", &["JetBrains Mono"]),
        );
        let file = dir.join("fonts.conf");
        std::fs::write(&file, text).unwrap();
        let mut c = Config::default();
        c.read_file(&file, 0);
        (FontDb::discover(c), file)
    }

    /// HOST-REDS-10 (SR2092): the fallback order over faces and a configuration that are the same on every machine: the two families it
    /// names in its order, then the one it does not. Written out here, and asked of fc-match where there is one.
    #[test]
    fn own_faces_fallback_vs_fontconfig() {
        let (db, file) = own_config("fallback");
        let want = ["Noto Sans", "Inter Variable", "JetBrains Mono"];
        let ours: Vec<&str> = db.fallback_order().iter().map(|&i| db.faces[i].families[0].as_str()).collect();
        assert_eq!(ours, want);
        match fallback_vs_fc(&db, db.fallback_order(), Some(&file)) {
            Some((of, wd)) => assert_eq!((of, wd.len()), (wd, 3), "fc-match, asked with the same configuration"),
            None => crate::test_fetch::skipped("fontconfig's fc-match is not here"),
        }
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    // AETHERFONTDBORACLE (SR430): the fc-match oracle keyed on the family both sides agree on. fontconfig lists a
    // face's typographic family (name ID 16) first and the legacy family (ID 1) second, so a static cut
    // ("Inter Medium", ID 16 "Inter") is grouped under its typographic family; FaceInfo.families[0] is ID 1.
    /// fontconfig's family[0] for a face: name ID 16 (English first) when present, else name ID 1; the face's
    /// `families[0]` when it does not load.
    fn typographic_family(f: &FaceInfo) -> String {
        crate::load_face(f)
            .and_then(|face| {
                font_core::name::values(&face.font, font_core::name::TYPOGRAPHIC_FAMILY)
                    .into_iter()
                    .next()
                    .or_else(|| font_core::name::family(&face.font))
            })
            .or_else(|| f.families.first().cloned())
            .unwrap_or_default()
    }

    /// The fallback family order `ours` against `fc-match -s sans-serif`: (ours' first families, fc-match's first
    /// families), both keyed by [`typographic_family`] and consecutive-deduped, over the first six fc-match faces
    /// this database indexes. `own`: the configuration both read; None: the host's, and then of both orders only the families that it
    /// names. None without fontconfig's tools.
    fn fallback_vs_fc(db: &FontDb, ours: &[usize], own: Option<&Path>) -> Option<(Vec<String>, Vec<String>)> {
        let named = db.config.expand(&["sans-serif"]);
        let counts = |i: &usize| own.is_some() || db.faces[*i].families.iter().any(|f| named.iter().any(|n| family_eq(n, f)));
        let out = std::process::Command::new("fc-match")
            .args(["-s", "--format", "%{file}#%{index}\\n", "sans-serif"])
            .envs(own.map(|f| ("FONTCONFIG_FILE", f)))
            .output()
            .ok()?;
        let key = |f: &FaceInfo| format!("{}#{}", f.path.display(), f.index);
        let want: Vec<usize> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| db.faces.iter().position(|f| key(f) == l))
            .filter(counts)
            .collect();
        let mut wd: Vec<String> = Vec::new();
        for &i in want.iter().take(6) {
            let f = typographic_family(&db.faces[i]);
            if wd.last() != Some(&f) {
                wd.push(f);
            }
        }
        let mut of: Vec<String> = Vec::new();
        for &i in ours.iter().filter(|i| counts(i)) {
            if of.len() == wd.len() {
                break;
            }
            let f = typographic_family(&db.faces[i]);
            if of.last() != Some(&f) {
                of.push(f);
            }
        }
        Some((of, wd))
    }

    /// The oracle still fails on a wrong order: the real fallback order with the second family's first face moved
    /// to the front is rejected by the same comparison (skipped without faces, fontconfig's tools or two families).
    #[test]
    fn fontdb_oracle_rejects_swapped_order() {
        let (own, file) = own_config("swapped");
        for (db, conf) in [(&own, Some(file.as_path())), (db(), None)] {
            let order = db.fallback_order();
            let Some((_, wd)) = fallback_vs_fc(db, order, conf) else { return crate::test_fetch::skipped("fontconfig's fc-match is not here") };
            if wd.len() < 2 {
                crate::test_fetch::skipped("fewer than two of the families that the configuration names are here");
                break;
            }
            let k = order.iter().position(|&i| typographic_family(&db.faces[i]) == wd[1]).unwrap();
            let mut swapped = vec![order[k]];
            swapped.extend(order.iter().copied().filter(|&i| i != order[k]));
            let (of, wd) = fallback_vs_fc(db, &swapped, conf).unwrap();
            assert_ne!(of, wd, "a swapped fallback order must fail the fc-match oracle");
        }
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
    }

    // AETHER-FONTDB-LAZY (SR419): header-only discovery.
    fn same_records(a: &[FaceInfo], b: &[FaceInfo]) -> bool {
        a.len() == b.len()
            && a.iter().zip(b).all(|(x, y)| {
                x.path == y.path
                    && x.index == y.index
                    && x.families == y.families
                    && x.full_names == y.full_names
                    && x.style == y.style
            })
    }

    /// One small real face: indexed from far fewer bytes than the file, the same record as the whole-file read,
    /// and it still shapes a glyph once `load_face` reads it.
    #[test]
    fn fontdb_lazy_fixture_kat() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts/jetbrains-mono");
        let file = dir.join("JetBrainsMono-Variable.ttf");
        let size = std::fs::metadata(&file).expect("fixture font").len();
        let db = FontDb::discover(Config { dirs: vec![dir], ..Default::default() });
        assert_eq!(db.faces.len(), 1, "{:?}", db.faces);
        assert!(db.faces[0].families.iter().any(|f| f == "JetBrains Mono"), "{:?}", db.faces[0].families);
        let n = db.discover_bytes();
        assert!(n > 0 && n < size, "bytes_read {n} vs file {size}");
        let whole = faces_in_bytes(&std::fs::read(&file).unwrap(), &file);
        assert!(same_records(&db.faces, &whole), "{:?} vs {:?}", db.faces, whole);
        let face = crate::load_face(&db.faces[0]).expect("the lazy load");
        let g = face.glyph_for_char('A').expect("a glyph for A");
        assert!(face.font.glyph_path(g).is_some_and(|p| !p.is_empty()), "A has an outline");
    }

    /// Every face file of the host (skipped without /usr/share/fonts): the header index equals the whole-file one.
    #[test]
    fn fontdb_lazy_matches_whole_read() {
        let mut files = Vec::new();
        walk_dir(Path::new("/usr/share/fonts"), &mut files, 0);
        let (mut header_bytes, mut whole_bytes) = (0u64, 0u64);
        if files.is_empty() {
            crate::test_fetch::skipped("no font is installed here");
        }
        for p in &files {
            let Ok(data) = std::fs::read(p) else { continue };
            let (head, n) = faces_in_header(p);
            let whole = faces_in_bytes(&data, p);
            assert!(same_records(&head, &whole), "{}: {:?} vs {:?}", p.display(), head, whole);
            header_bytes += n;
            whole_bytes += data.len() as u64;
        }
        assert!(header_bytes * 10 <= whole_bytes, "header reads {header_bytes} of {whole_bytes}");
    }

    // AETHER-MACGENERICS (SR418): fake databases (no font files are read: resolution looks at family names only).
    fn fake_db(families: &[&str], config: Config) -> FontDb {
        let faces = families
            .iter()
            .map(|f| FaceInfo {
                path: PathBuf::from(format!("/fake/{f}.ttf")),
                index: 0,
                families: vec![f.to_string()],
                full_names: Vec::new(),
                style: Style::default(),
            })
            .collect();
        FontDb::from_faces(faces, config)
    }

    /// The macOS table on a stock Mac (no fonts.conf, so no aliases): Chromium-mac's picks, the next candidate
    /// when one is absent, and a miss stays a miss.
    #[test]
    fn macgenerics_macos_table_kat() {
        let d = fake_db(&["Helvetica", "Times", "Menlo"], Config::default());
        assert_eq!(d.generic_in(true, "sans-serif"), "Helvetica");
        assert_eq!(d.generic_in(true, "serif"), "Times");
        assert_eq!(d.generic_in(true, "monospace"), "Menlo", "no Courier: Menlo");
        assert_eq!(d.generic_in(true, "system-ui"), "Helvetica", "no SF face, no Helvetica Neue");
        assert_eq!(d.generic_in(true, "ui-monospace"), "Menlo");
        assert_eq!(d.generic_in(true, "cursive"), "Apple Chancery", "none installed: the first candidate");
        assert_eq!(d.resolve_family(d.generic_in(true, "cursive")), None, "a miss stays a miss");
        assert_eq!(d.generic_in(true, "math"), "math", "no row: the keyword itself");
        let d = fake_db(&["Helvetica", "Times", "Menlo", "Courier", "System Font"], Config::default());
        assert_eq!(d.generic_in(true, "monospace"), "Courier");
        assert_eq!(d.generic_in(true, "system-ui"), "System Font");
        assert_eq!(d.resolve_family(d.generic_in(true, "SANS-SERIF")).as_deref(), Some("Helvetica"));
    }

    /// The Linux table is today's six names exactly, so every Linux pick resolves as before.
    #[test]
    fn macgenerics_linux_unchanged_kat() {
        let today: &[(&'static str, &'static str)] = &[
            ("serif", "Times New Roman"),
            ("sans-serif", "Arial"),
            ("monospace", "Monospace"),
            ("cursive", "Comic Sans MS"),
            ("fantasy", "Impact"),
            ("system-ui", "sans"),
        ];
        let t = generics_for(false);
        assert_eq!(t.len(), today.len());
        for ((k, cands), (tk, tn)) in t.iter().zip(today) {
            assert_eq!((*k, *cands), (*tk, &[*tn][..]));
        }
        let mut c = Config::default();
        c.read_str(
            r#"<fontconfig>
  <alias><family>sans-serif</family><prefer><family>DejaVu Sans</family></prefer></alias>
  <alias><family>sans</family><prefer><family>DejaVu Sans</family></prefer></alias>
  <alias><family>serif</family><prefer><family>DejaVu Serif</family></prefer></alias>
  <alias><family>monospace</family><prefer><family>DejaVu Sans Mono</family></prefer></alias>
</fontconfig>"#,
            Path::new("/etc/fonts"),
        );
        let d = fake_db(&["DejaVu Sans", "DejaVu Serif", "DejaVu Sans Mono"], c);
        for (k, n) in today {
            assert_eq!(d.generic_in(false, *k), *n, "{k}: today's name");
        }
        assert_eq!(d.resolve_family(d.generic_in(false, "monospace")).as_deref(), Some("DejaVu Sans Mono"));
        assert_eq!(d.resolve_family(d.generic_in(false, "system-ui")).as_deref(), Some("DejaVu Sans"));
        assert_eq!(d.resolve_family(d.generic_in(false, "sans-serif")), None, "Arial: no metric-compatible face");
        assert_eq!(d.generic_in(false, "ui-monospace"), "ui-monospace", "no Linux row");
    }

    /// AETHERFONTDBFALLBACK (SR425) oracle: the fallback order with the Latin rank read from each WHOLE file
    /// (the pre-SR425 shape), parsed with font_core and dropped (no leak).
    fn whole_order(db: &FontDb) -> Vec<usize> {
        let expanded = db.config.expand(&["sans-serif"]);
        let mut last: Option<(PathBuf, Option<Vec<u8>>)> = None;
        let mut idx: Vec<(usize, usize, (f32, f32, f32), usize)> = Vec::new();
        for (i, f) in db.faces.iter().enumerate() {
            let r = f
                .families
                .iter()
                .filter_map(|n| expanded.iter().position(|e| family_eq(e, n)))
                .min()
                .unwrap_or(usize::MAX);
            let st = fc_default_key(f.style); // AETHERFALLBACKFCPATTERNORDER (SR787): the walk's own key
            let lr = if r == usize::MAX {
                if last.as_ref().is_none_or(|(p, _)| *p != f.path) {
                    last = Some((f.path.clone(), std::fs::read(&f.path).ok()));
                }
                let data = last.as_ref().and_then(|(_, d)| d.as_deref());
                match data.and_then(|d| Font::parse_face(d, f.index).ok()) {
                    None => 2,
                    Some(face) if ('a'..='z').all(|c| face.glyph_index(c) != 0) => 0,
                    Some(_) => 1,
                }
            } else {
                0
            };
            idx.push((r, lr, st, i));
        }
        idx.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        idx.into_iter().map(|t| t.3).collect()
    }

    /// AETHERFONTDBFALLBACK (SR425): over the repo's fixture fonts with no fonts.conf aliases (the stock-Mac
    /// case: every face unranked, so every face takes the Latin rank), the bounded cmap read gives the same
    /// fallback order as the whole-file read, reads fewer bytes than the files hold, and answers coverage as
    /// the whole parsed face does (the Symbol U+F000 rule included).
    #[test]
    fn fallback_bounded_rank_kat() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dirs = vec![root.join("fonts"), root.join("unaos/libs/text/font_core/tests/data")];
        let db = FontDb::discover(Config { dirs, ..Config::default() });
        assert!(db.faces.len() >= 3, "the fixture faces (Inter, JetBrains Mono, Noto Sans) are discovered");
        let order = db.fallback_order().to_vec();
        assert_eq!(order, whole_order(&db), "the bounded rank keeps the whole-read fallback order");
        let mut paths: Vec<&PathBuf> = db.faces.iter().map(|f| &f.path).collect();
        paths.sort();
        paths.dedup();
        let total: u64 = paths.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
        let read = db.scan_bytes();
        assert!(read > 0 && read < total, "bytes_read {read} must be > 0 and < the files' {total}");
        let chars = ['a', 'Z', '\u{e9}', '\u{416}', '\u{4e2d}', '\u{2603}', '\u{1f600}', '\u{f041}'];
        for (i, f) in db.faces.iter().enumerate() {
            let data = std::fs::read(&f.path).unwrap();
            let face = Font::parse_face(&data, f.index).unwrap();
            for c in chars {
                let want = face.glyph_index(c) != 0;
                assert_eq!(db.covers(i, c), Some(want), "{}#{} U+{:04X}", f.path.display(), f.index, c as u32);
            }
        }
    }

    /// AETHERFONTDBFALLBACK (SR425): on this host's installed set the bounded rank keeps the whole-read order.
    #[test]
    fn fallback_order_unchanged_on_host() {
        let db = db();
        if !crate::test_fetch::has_font("") {
            return;
        }
        assert_eq!(db.fallback_order(), &whole_order(db)[..], "the host's fallback order");
    }

    // ---- AETHERFALLBACKFCPATTERNORDER (LEDGER SR787): the within-family fallback order is fontconfig's (named tail block) ----

    /// A fake two-family database (ranked faces read no file): inside one family rank the faces sort by
    /// [`fc_default_key`] (slant, then FC weight, then FC width against the default pattern), the family rank
    /// first and the unaliased face last; the whole-read twin agrees.
    #[test]
    fn fallback_fc_default_order_kat() {
        let (n, i, o) = (Slant::Normal, Slant::Italic, Slant::Oblique);
        let face = |name: &str, family: &str, style: Style| FaceInfo {
            path: PathBuf::from(format!("/fake/{name}.ttf")),
            index: 0,
            families: vec![family.to_string()],
            full_names: vec![name.to_string()],
            style,
        };
        let faces = vec![
            face("A-Oblique", "Fam A", st(400.0, o, 100.0)),
            face("A-Bold", "Fam A", st(700.0, n, 100.0)),
            face("B-Regular", "Fam B", st(400.0, n, 100.0)),
            face("A-Italic", "Fam A", st(400.0, i, 100.0)),
            face("A-Condensed", "Fam A", st(400.0, n, 75.0)),
            face("A-Regular", "Fam A", st(400.0, n, 100.0)),
            face("Unlisted", "Unlisted", st(400.0, n, 100.0)),
        ];
        let mut c = Config::default();
        c.read_str(
            r#"<fontconfig>
  <alias><family>sans-serif</family><prefer><family>Fam A</family><family>Fam B</family></prefer></alias>
</fontconfig>"#,
            Path::new("/etc/fonts"),
        );
        let db = FontDb::from_faces(faces, c);
        let names: Vec<&str> = db.fallback_order().iter().map(|&k| db.faces[k].full_names[0].as_str()).collect();
        assert_eq!(names, ["A-Regular", "A-Condensed", "A-Bold", "A-Italic", "A-Oblique", "B-Regular", "Unlisted"]);
        assert_eq!(db.fallback_order(), &whole_order(&db)[..], "the twin reads the same key");
    }

    /// The host's within-family order against `fc-match -a sans-serif` (the unpruned sort): over the first 30
    /// faces fc-match lists that this database indexes, grouped by consecutive first family, each group's
    /// [`fc_default_key`] sequence in fc-match's order equals the one in our fallback order (blind to the order
    /// of tied faces). Skipped without faces or fontconfig's tools.
    #[test]
    fn fallback_within_family_vs_fc_match() {
        let db = db();
        if !crate::test_fetch::has_font("") {
            return;
        }
        let Ok(out) = std::process::Command::new("fc-match")
            .args(["-a", "--format", "%{file}#%{index}\\n", "sans-serif"])
            .output()
        else {
            crate::test_fetch::skipped("fontconfig's fc-match is not here");
            return;
        };
        let key = |f: &FaceInfo| format!("{}#{}", f.path.display(), f.index);
        let mut fc: Vec<usize> = Vec::new();
        for l in String::from_utf8_lossy(&out.stdout).lines() {
            if let Some(k) = db.faces.iter().position(|f| key(f) == l) {
                if !fc.contains(&k) {
                    fc.push(k);
                }
            }
            if fc.len() == 30 {
                break;
            }
        }
        let order = db.fallback_order();
        let pos = |k: usize| order.iter().position(|&x| x == k).unwrap_or(usize::MAX);
        let mut groups = 0usize;
        let mut start = 0;
        while start < fc.len() {
            let fam = &db.faces[fc[start]].families[0];
            let end = (start..fc.len()).find(|&j| &db.faces[fc[j]].families[0] != fam).unwrap_or(fc.len());
            let group = &fc[start..end];
            let theirs: Vec<(f32, f32, f32)> = group.iter().map(|&k| fc_default_key(db.faces[k].style)).collect();
            let mut ours_idx = group.to_vec();
            ours_idx.sort_by_key(|&k| pos(k));
            let ours: Vec<(f32, f32, f32)> = ours_idx.iter().map(|&k| fc_default_key(db.faces[k].style)).collect();
            assert_eq!(ours, theirs, "{fam}: our within-family order vs fc-match -a");
            groups += 1;
            start = end;
        }
        eprintln!("[fcpattern] within-family oracle faces={} groups={groups}", fc.len());
    }
}

// ---- AETHERFONTDBCACHE (LEDGER SR684): the process database's index cache dir (named tail block) ----

/// The directory [`db`] hands `FontDb::discover` as `Config::cache_dir` (the caller's: Aether sets its data dir).
static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Sets the directory the process database persists its index in ([`crate::db_cache`]). Takes effect only when
/// called before the first [`db`] call; a second call, or one after discovery, has no effect. Unset, [`db`] uses [`default_cache_dir`].
pub fn set_cache_dir(dir: PathBuf) {
    let _ = CACHE_DIR.set(dir);
}

impl FontDb {
    /// What the persisted index answered for this discovery: `off`, `hit`, `miss` or `stale`.
    pub fn discover_cache(&self) -> &'static str {
        self.cache.as_str()
    }
}

// ---- AETHERFONTDBCACHESHARED (LEDGER SR738): the default index dir every cold caller shares (named tail block) ----

/// The index directory [`db`] uses when no caller set one ([`set_cache_dir`]): `$XDG_CACHE_HOME/unaos/fonts`, else
/// `$HOME/.cache/unaos/fonts`, else None (no index). Quartzite and every caller that never sets a dir share it.
pub fn default_cache_dir() -> Option<PathBuf> {
    let (xdg, home) = (std::env::var_os("XDG_CACHE_HOME"), std::env::var_os("HOME"));
    default_cache_dir_from(xdg.as_deref().map(Path::new), home.as_deref().map(Path::new))
}

/// The pure core of [`default_cache_dir`] (the XDG base-directory rule): an absolute `XDG_CACHE_HOME` wins (a relative
/// or empty one is ignored, as the spec says), else an absolute `HOME`'s `.cache`; a relative HOME is refused too.
pub fn default_cache_dir_from(xdg: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    let base = match xdg.filter(|p| p.is_absolute()) {
        Some(x) => x.to_path_buf(),
        None => home.filter(|p| p.is_absolute())?.join(".cache"),
    };
    Some(base.join("unaos").join("fonts"))
}

#[cfg(test)]
mod default_cache_tests {
    use super::*;

    /// The XDG rule's known answers.
    #[test]
    fn default_cache_dir_rule_kat() {
        let f = |x: Option<&str>, h: Option<&str>| default_cache_dir_from(x.map(Path::new), h.map(Path::new));
        assert_eq!(f(Some("/x"), Some("/h")), Some(PathBuf::from("/x/unaos/fonts")));
        assert_eq!(f(Some("rel"), Some("/h")), Some(PathBuf::from("/h/.cache/unaos/fonts")), "a relative XDG is ignored");
        assert_eq!(f(Some(""), Some("/h")), Some(PathBuf::from("/h/.cache/unaos/fonts")), "an empty XDG is ignored");
        assert_eq!(f(None, Some("/h")), Some(PathBuf::from("/h/.cache/unaos/fonts")));
        assert_eq!(f(None, Some("rel")), None, "a relative HOME is refused");
        assert_eq!(f(None, None), None);
    }

    /// Discover twice into the default dir under a not-yet-existing XDG root: the first is a miss that creates the
    /// dir and writes the index, the second a hit that reads no font byte. The directory is SR684's `Tmp` rule
    /// (db_cache.rs tests: `temp_dir()/text_host_fontdb_cache_<pid>_<case>`), mirrored here because `Tmp` is private.
    #[test]
    fn default_cache_dir_discover_miss_then_hit() {
        let dir = std::env::temp_dir().join(format!("text_host_fontdb_cache_{}_default", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("fonts")).unwrap();
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts/inter/InterVariable.ttf");
        std::fs::copy(&src, dir.join("fonts/InterVariable.ttf")).expect("fixture font");
        let xdg = dir.join("xdg");
        let cache_dir = default_cache_dir_from(Some(xdg.as_path()), None);
        assert_eq!(cache_dir, Some(xdg.join("unaos/fonts")));
        let cfg = || Config { dirs: vec![dir.join("fonts")], cache_dir: cache_dir.clone(), ..Config::default() };
        let a = FontDb::discover(cfg());
        assert_eq!(a.discover_cache(), "miss");
        assert!(xdg.join("unaos/fonts").join(crate::db_cache::index_file(&cfg().dirs)).is_file(), "store creates the dir and the index");
        let b = FontDb::discover(cfg());
        assert_eq!(b.discover_cache(), "hit");
        assert_eq!(b.discover_bytes(), 0, "a hit reads no font byte");
        assert_eq!(a.faces.len(), b.faces.len());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// ---- AETHERFALLBACKSYNTHTHRESHOLD (LEDGER SR745): Blink's absolute bold threshold for the fallback and webfont roads (named tail block) ----

/// Blink's `kBoldThreshold` (platform/fonts/font_selection_types.h): a request at or above it may be synthesized bold.
pub const BOLD_THRESHOLD: f32 = 600.0;

/// fontconfig's `FC_WEIGHT_BOLD` (200) as an OS/2 weight: gfx `IsFontBold` (ui/gfx/linux/fontconfig_util.cc) calls a face
/// bold at or above it, so a 600 (`FC_WEIGHT_DEMIBOLD`) face is NOT bold on Blink's fallback road.
pub const FC_BOLD_WEIGHT: f32 = 700.0;

/// Blink's ABSOLUTE synthesis decision, the rule of its fallback road (font_cache_linux.cc: `!fallback_font.is_bold &&
/// Weight() >= kBoldThreshold`; `bold_at` = [`FC_BOLD_WEIGHT`]) and of its webfont road (css_segmented_font_face.cc:
/// `capabilities.weight.maximum < kBoldThreshold && request.weight >= kBoldThreshold`; `bold_at` = [`BOLD_THRESHOLD`]):
/// (synthetic bold, synthetic oblique). Bold when the request is at least 600 and the face below `bold_at`; oblique is
/// [`synthesis`]'s own clause (Blink maps `italic` and `oblique` to one slope on every road). The primary road keeps
/// [`synthesis`]'s +200 rule (font_cache_skia.cc `FontCache::CreateFontPlatformData`).
pub fn synthesis_threshold(face: Style, want: Style, bold_at: f32) -> (bool, bool) {
    (want.weight >= BOLD_THRESHOLD && face.weight < bold_at, synthesis(face, want).1)
}

#[cfg(test)]
mod synththreshold_tests {
    use super::*;

    fn st(weight: f32, slant: Slant) -> Style {
        Style { weight, slant, stretch: 100.0 }
    }

    /// AETHERFALLBACKSYNTHTHRESHOLD (SR745): the three roads' bold boundaries and the one oblique clause.
    #[test]
    fn synththreshold_kat() {
        let n = Slant::Normal;
        let bold = |f: f32, w: f32| synthesis(st(f, n), st(w, n)).0;
        let web = |f: f32, w: f32| synthesis_threshold(st(f, n), st(w, n), BOLD_THRESHOLD).0;
        let fb = |f: f32, w: f32| synthesis_threshold(st(f, n), st(w, n), FC_BOLD_WEIGHT).0;
        // primary road (font_cache_skia.cc): more than 200 over the face, unchanged
        assert!(!bold(500.0, 700.0) && bold(499.0, 700.0) && !bold(400.0, 600.0), "primary: +200");
        // webfont road (css_segmented_font_face.cc): >= 600 on a face below 600
        for (f, w, want) in [(400.0, 600.0, true), (500.0, 700.0, true), (599.0, 600.0, true), (600.0, 700.0, false), (700.0, 900.0, false), (400.0, 599.0, false)] {
            assert_eq!(web(f, w), want, "webfont {f} -> {w}");
        }
        // fallback road (font_cache_linux.cc + gfx IsFontBold): >= 600 on a face below fontconfig bold (700)
        for (f, w, want) in [(400.0, 600.0, true), (600.0, 700.0, true), (699.0, 900.0, true), (700.0, 900.0, false), (400.0, 599.0, false)] {
            assert_eq!(fb(f, w), want, "fallback {f} -> {w}");
        }
        // oblique on every road: a slanted request on an upright face only
        for at in [BOLD_THRESHOLD, FC_BOLD_WEIGHT] {
            let ob = |f: Slant, w: Slant| synthesis_threshold(st(400.0, f), st(400.0, w), at).1;
            assert!(ob(n, Slant::Italic) && ob(n, Slant::Oblique), "roman face: synthetic oblique ({at})");
            assert!(!ob(Slant::Italic, Slant::Oblique) && !ob(Slant::Oblique, Slant::Italic), "slanted face: none ({at})");
            assert_eq!(synthesis_threshold(st(400.0, n), st(400.0, Slant::Italic), at).1, synthesis(st(400.0, n), st(400.0, Slant::Italic)).1);
        }
    }
}

// ---- AETHERFALLBACKFCPATTERN (LEDGER SR780): fontconfig's style distance for the installed-family pick (named tail block) ----

/// fontconfig's `FcWeightFromOpenTypeDouble` (fcweight.c): an OS/2 / CSS weight in FC_WEIGHT units, piecewise linear
/// over fontconfig's table (fontconfig.h: THIN 0, EXTRALIGHT 40, LIGHT 50, DEMILIGHT 55, BOOK 75, REGULAR 80, MEDIUM 100,
/// DEMIBOLD 180, BOLD 200, EXTRABOLD 205, BLACK 210, EXTRABLACK 215), clamped to 0..1000.
pub fn fc_weight(css: f32) -> f32 {
    const MAP: [(f32, f32); 13] = [
        (0.0, 0.0),
        (100.0, 0.0),
        (200.0, 40.0),
        (300.0, 50.0),
        (350.0, 55.0),
        (380.0, 75.0),
        (400.0, 80.0),
        (500.0, 100.0),
        (600.0, 180.0),
        (700.0, 200.0),
        (800.0, 205.0),
        (900.0, 210.0),
        (1000.0, 215.0),
    ];
    let w = css.clamp(0.0, 1000.0);
    let mut i = 1;
    while w > MAP[i].0 {
        i += 1;
    }
    let ((o0, f0), (o1, f1)) = (MAP[i - 1], MAP[i]);
    if w == o1 {
        return f1;
    }
    f0 + (w - o0) * (f1 - f0) / (o1 - o0)
}

/// fontconfig's FC_SLANT: ROMAN 0, ITALIC 100, OBLIQUE 110.
pub fn fc_slant(s: Slant) -> f32 {
    match s {
        Slant::Normal => 0.0,
        Slant::Italic => 100.0,
        Slant::Oblique => 110.0,
    }
}

/// fontconfig's FC_WIDTH for a stretch percentage: the usWidthClass percents map to FC_WIDTH_* (62.5 → EXTRACONDENSED
/// 63, 87.5 → SEMICONDENSED 87, 112.5 → SEMIEXPANDED 113; 50 / 75 / 100 / 125 / 150 / 200 are their own); any other
/// percentage is unchanged.
pub fn fc_width(stretch: f32) -> f32 {
    if stretch == 62.5 {
        63.0
    } else if stretch == 87.5 {
        87.0
    } else if stretch == 112.5 {
        113.0
    } else {
        stretch
    }
}

/// fontconfig's style terms for one face against a request (fcmatch.c `FcCompare`, its priority order within the style
/// terms: SLANT, then WEIGHT, then WIDTH), each |face - want| in FC units (FcCompareNumber / FcCompareRange on a static
/// face). Compared lexicographically.
pub fn fc_style_distance(face: Style, want: Style) -> (f32, f32, f32) {
    (
        (fc_slant(face.slant) - fc_slant(want.slant)).abs(),
        (fc_weight(face.weight) - fc_weight(want.weight)).abs(),
        (fc_width(face.stretch) - fc_width(want.stretch)).abs(),
    )
}

/// The index of the face fontconfig would pick for `want` within one family (the family term equal for all): the first
/// least [`fc_style_distance`] (FcFontMatch keeps the first best on a tie); None when `cands` is empty.
pub fn fc_match_style(cands: &[Style], want: Style) -> Option<usize> {
    let mut best: Option<(usize, (f32, f32, f32))> = None;
    for (i, c) in cands.iter().enumerate() {
        let d = fc_style_distance(*c, want);
        let better = match best {
            None => true,
            Some((_, b)) => d.0.total_cmp(&b.0).then(d.1.total_cmp(&b.1)).then(d.2.total_cmp(&b.2)).is_lt(),
        };
        if better {
            best = Some((i, d));
        }
    }
    best.map(|b| b.0)
}

#[cfg(test)]
mod fcpattern_tests {
    use super::*;

    fn st(weight: f32, slant: Slant, stretch: f32) -> Style {
        Style { weight, slant, stretch }
    }

    /// AETHERFALLBACKFCPATTERN (SR780): fontconfig's weight table (FcWeightFromOpenTypeDouble), the lerp between rows.
    #[test]
    fn fc_weight_kat() {
        for (css, fc) in [
            (0.0, 0.0),
            (100.0, 0.0),
            (200.0, 40.0),
            (300.0, 50.0),
            (350.0, 55.0),
            (380.0, 75.0),
            (400.0, 80.0),
            (450.0, 90.0),
            (500.0, 100.0),
            (600.0, 180.0),
            (700.0, 200.0),
            (800.0, 205.0),
            (900.0, 210.0),
            (1000.0, 215.0),
            (1100.0, 215.0),
        ] {
            assert_eq!(fc_weight(css), fc, "{css}");
        }
    }

    /// FC_SLANT and FC_WIDTH (fontconfig.h).
    #[test]
    fn fc_slant_width_kat() {
        assert_eq!((fc_slant(Slant::Normal), fc_slant(Slant::Italic), fc_slant(Slant::Oblique)), (0.0, 100.0, 110.0));
        for (p, fc) in [
            (50.0, 50.0),
            (62.5, 63.0),
            (75.0, 75.0),
            (87.5, 87.0),
            (100.0, 100.0),
            (112.5, 113.0),
            (125.0, 125.0),
            (150.0, 150.0),
            (200.0, 200.0),
            (90.0, 90.0),
        ] {
            assert_eq!(fc_width(p), fc, "{p}");
        }
    }

    /// The fontconfig pick within one family: slant, then weight (FC units), then width; the first least on a tie.
    #[test]
    fn fc_match_style_kat() {
        let (n, i, o) = (Slant::Normal, Slant::Italic, Slant::Oblique);
        let pick = |c: &[Style], w: Style| fc_match_style(c, w).unwrap();
        // italic wanted: an oblique face (10) before a roman one (100)
        assert_eq!(pick(&[st(400.0, n, 100.0), st(400.0, o, 100.0)], st(400.0, i, 100.0)), 1);
        // upright wanted over {oblique, italic}: italic (100 < 110; css-fonts-4 §5.2 would take the oblique)
        assert_eq!(pick(&[st(400.0, o, 100.0), st(400.0, i, 100.0)], st(400.0, n, 100.0)), 1);
        // slant before weight
        assert_eq!(pick(&[st(700.0, n, 100.0), st(400.0, i, 100.0)], st(700.0, i, 100.0)), 1);
        // weight before width (§5.2 decides stretch first and would take the 400 at 75%)
        assert_eq!(pick(&[st(400.0, n, 75.0), st(700.0, n, 100.0)], st(700.0, n, 75.0)), 1);
        // weight in FC units: 200 (40) is nearer 300 (50) than 100 (0) (§5.2 would go lighter)
        assert_eq!(pick(&[st(100.0, n, 100.0), st(300.0, n, 100.0)], st(200.0, n, 100.0)), 1);
        // a tie keeps the first: 300 (50) is 50 from both 100 (0) and 500 (100)
        assert_eq!(pick(&[st(100.0, n, 100.0), st(500.0, n, 100.0)], st(300.0, n, 100.0)), 0);
        // SR755's pins stand: {400, 700} at 500 / 600 / 900, {400, 600} at 700
        let two = [st(400.0, n, 100.0), st(700.0, n, 100.0)];
        for (w, k) in [(500.0, 0), (600.0, 1), (900.0, 1)] {
            assert_eq!(pick(&two, st(w, n, 100.0)), k, "{w}");
        }
        assert_eq!(pick(&[st(400.0, n, 100.0), st(600.0, n, 100.0)], st(700.0, n, 100.0)), 1);
        assert_eq!(fc_match_style(&[], st(400.0, n, 100.0)), None);
    }

    /// The installed-family pick against `fc-match` on this host: the fallback walk's first covering family, then
    /// `select` (the covering face if select's pick lacks the char), against `fc-match sans-serif:weight:slant:width:charset`.
    /// A case is skipped when fc-match's face is not indexed or not in our family (the family order is
    /// `resolution_and_fallback_vs_fontconfig`'s); skipped whole without faces or fontconfig's tools.
    #[test]
    fn fc_style_oracle_vs_fc_match() {
        let db = db();
        if !crate::test_fetch::has_font("") {
            return;
        }
        let (n, i, o) = (Slant::Normal, Slant::Italic, Slant::Oblique);
        let wants = [
            st(400.0, n, 100.0),
            st(700.0, n, 100.0),
            st(400.0, i, 100.0),
            st(700.0, i, 100.0),
            st(300.0, n, 100.0),
            st(600.0, n, 100.0),
            st(400.0, o, 100.0),
            st(700.0, n, 75.0),
        ];
        let chars = ['a', '\u{416}', '\u{4e2d}', '\u{e01}', '\u{5d0}', '\u{2603}'];
        let key = |f: &FaceInfo| format!("{}#{}", f.path.display(), f.index & 0xffff);
        let (mut compared, mut skipped) = (0usize, 0usize);
        for c in chars {
            let Some(&walk) = db.fallback_order().iter().find(|&&k| db.covers(k, c) == Some(true)) else { continue };
            let fam = db.faces[walk].families[0].clone();
            for want in wants {
                let pattern = format!(
                    "sans-serif:weight={}:slant={}:width={}:charset={:x}",
                    fc_weight(want.weight),
                    fc_slant(want.slant),
                    fc_width(want.stretch),
                    c as u32
                );
                let Ok(out) = std::process::Command::new("fc-match").args(["--format", "%{file}#%{index}", &pattern]).output() else {
                    crate::test_fetch::skipped("fontconfig's fc-match is not here");
                    return;
                };
                let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
                let Some((file, idx)) = line.rsplit_once('#') else { skipped += 1; continue };
                let Ok(idx) = idx.parse::<u32>() else { skipped += 1; continue };
                let fc_key = format!("{file}#{}", idx & 0xffff);
                let in_family = db.family_faces(&fam);
                if !in_family.iter().any(|&k| key(&db.faces[k]) == fc_key) {
                    skipped += 1;
                    continue;
                }
                let ours = db
                    .select(&fam, want)
                    .map(|p| p.0)
                    .filter(|&k| db.covers(k, c) == Some(true))
                    .unwrap_or(walk);
                assert_eq!(key(&db.faces[ours]), fc_key, "U+{:04X} {pattern}", c as u32);
                compared += 1;
            }
        }
        eprintln!("[fcpattern] style oracle compared={compared} skipped={skipped}");
    }
}

// ---- AETHERFALLBACKFCPATTERNORDER (LEDGER SR787): the fallback sort's within-family key (named tail block) ----

/// The within-family key of [`FontDb::fallback_order`] (fontconfig's `sans-serif` FcFontSort): the face's
/// [`fc_style_distance`] to fontconfig's default pattern (weight REGULAR 80, slant ROMAN 0, width NORMAL 100,
/// i.e. `Style::default()`), compared lexicographically. The fallback walk and its test twin read this ONE fn.
pub fn fc_default_key(s: Style) -> (f32, f32, f32) {
    fc_style_distance(s, Style::default())
}
