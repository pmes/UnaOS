//! Aether's text stack (AETHERFONT, SR61): font discovery, CSS font matching, shaping, measuring and glyph
//! rasterization, all on UnaOS's own `font_core` (FONTCORE SR48 + FONTBIDI SR56) — no font-kit, no
//! FreeType, no fontconfig library.
//!
//! - [`db`]: the host's faces (fontconfig's directories read as paths), family resolution as Chromium does it
//!   on Linux, css-fonts-4 §5.2 face selection, synthesis, and the per-character fallback order.
//! - [`webfont`]: `@font-face` faces (css-fonts-4 §4), fetched through the page's loader, matched before
//!   installed families.
//! - [`FontSel`]: what a text run asks for (family list id, weight, style, stretch); [`face`] its primary
//!   face, [`run_faces`] the fallback stack a text needs.
//! - [`shape`]: `font_core::shape_fallback` (bidi UAX #9, per-cluster fallback, GSUB/GPOS, kerning,
//!   ligatures) behind a cache, and the [`shape::Advancer`] the line breaker measures with.
//! - [`raster`]: glyph coverage from font_core's rasterizer in Skia's analytic-AA mode with Skia's A8
//!   pre-blend, quarter-pixel x origins, synthetic bold (FreeType's embolden, Skia's strength) and oblique
//!   (Skia's skew of −1/4).
//! - [`lines`]: the css-text-3 line breaker shared by measurer and painter.

pub mod lines;
pub mod shape;
pub mod webfont;

// QUARTZFONT (SR64): discovery, the face database, the loaded-face store and the rasterizer moved to the
// shared `libs/text_host` crate (quartzite's chrome is their second user); re-exported at their old paths.
pub use text_host::{db, fontconfig, raster};
pub use text_host::{line_metrics, load_face, load_face_synth, next_face_id, Face, Metrics};
use text_host::needs_glyph;

use db::{Slant, Style};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// What a text run asks for. `family` is a family-LIST id ([`family_list`]); the first four are fixed:
/// [`SANS`], [`SERIF`], [`MONO`] (each exactly that one generic) and [`STANDARD`] (the initial value,
/// Chromium's standard font "Times New Roman").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontSel {
    pub family: u16,
    pub weight: u16,
    pub italic: bool,
    /// font-stretch in percent.
    pub stretch: u16,
    /// AETHERFONTSYNTHESISPROPERTY (SR750): the font-synthesis mask (layout_core `NO_SYNTH_WEIGHT` / `NO_SYNTH_STYLE` bits set = `none`; 0 = `weight style`).
    pub no_synth: u8,
}

impl Default for FontSel {
    fn default() -> Self {
        FontSel { family: STANDARD, weight: 400, italic: false, stretch: 100, no_synth: 0 }
    }
}

impl FontSel {
    pub fn new(family: u16, weight: u16, italic: bool) -> Self {
        FontSel { family, weight, italic, stretch: 100, no_synth: 0 }
    }
    pub fn style(&self) -> Style {
        Style {
            weight: self.weight as f32,
            slant: if self.italic { Slant::Italic } else { Slant::Normal },
            stretch: self.stretch as f32,
        }
    }
}

pub const SANS: u16 = 0;
pub const SERIF: u16 = 1;
pub const MONO: u16 = 2;
pub const STANDARD: u16 = 3;

/// css-fonts-4 §4.2 `<generic-family>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Generic {
    Serif,
    SansSerif,
    Monospace,
    Cursive,
    Fantasy,
    SystemUi,
}

impl Generic {
    pub fn keyword(self) -> &'static str {
        match self {
            Generic::Serif => "serif",
            Generic::SansSerif => "sans-serif",
            Generic::Monospace => "monospace",
            Generic::Cursive => "cursive",
            Generic::Fantasy => "fantasy",
            Generic::SystemUi => "system-ui",
        }
    }
    /// The family the generic resolves through on this host (AETHERMACGENERICS, SR418): text_host's ONE per-OS
    /// table, `db::generics_for` — on Linux Chromium's Linux defaults (`WebFontFamilySettings`; `system-ui` the
    /// desktop's font, fontconfig's `sans`), on macOS Chromium-mac's (Helvetica, Times, Courier, the SF face).
    pub fn family_name(self) -> &'static str {
        text_host::db::generic_family(self.keyword())
    }
}

/// One entry of a `font-family` list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    Generic(Generic),
    Named(String),
}

/// Parses a `font-family` value (css-fonts-4 §2.1): comma-separated `<family-name>` (a string, or a
/// sequence of identifiers joined by single spaces) or `<generic-family>` keywords. None when invalid.
pub fn parse_family_list(value: &str) -> Option<Vec<Family>> {
    let mut out = Vec::new();
    for item in split_commas(value) {
        let item = item.trim();
        if item.is_empty() {
            return None;
        }
        if let Some(q) = item.chars().next().filter(|c| *c == '"' || *c == '\'') {
            let inner = item.strip_prefix(q)?.strip_suffix(q)?;
            out.push(Family::Named(unescape_css(inner)));
            continue;
        }
        // css-fonts-4 §2.1: an unquoted name is a sequence of identifiers; a word that is not one (`12px`, `#x`, `2`)
        // makes the whole declaration invalid (AETHERCSSOMFONTFAMILYUSED SR1024: it used to intern as a name)
        let ident = |w: &str| {
            let b = w.strip_prefix('-').unwrap_or(w);
            !b.is_empty()
                && !b.starts_with(|c: char| c.is_ascii_digit())
                && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '\\' || !c.is_ascii())
        };
        if !item.split_whitespace().all(ident) {
            return None;
        }
        let words: Vec<String> = item.split_whitespace().map(unescape_css).collect();
        if words.len() == 1 {
            let g = if reserved_family_word(&words[0]) { return None } else { generic_of(&words[0]) }; // AETHERCSSOMFONTFAMILYQUOTEDGENERIC (SR1107): ONE table, Generic::keyword(); CSS-wide words and `default` cannot be family names
            if let Some(g) = g {
                out.push(Family::Generic(g));
                continue;
            }
        }
        out.push(Family::Named(words.join(" ")));
    }
    (!out.is_empty()).then_some(out)
}

fn split_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut q, mut start) = (None, 0);
    let b: Vec<(usize, char)> = s.char_indices().collect();
    let mut k = 0;
    while k < b.len() {
        let (i, c) = b[k];
        match (q, c) {
            (_, '\\') => k += 1,
            (None, '"' | '\'') => q = Some(c),
            (Some(o), c) if c == o => q = None,
            (None, ',') => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        k += 1;
    }
    out.push(&s[start..]);
    out
}

fn unescape_css(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut hex = String::new();
        while hex.len() < 6 && it.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
            hex.push(it.next().unwrap());
        }
        if hex.is_empty() {
            if let Some(n) = it.next() {
                out.push(n);
            }
        } else {
            if it.peek().is_some_and(|c| c.is_whitespace()) {
                it.next();
            }
            out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).unwrap_or('\u{FFFD}'));
        }
    }
    out
}

/// Chromium's computed-value serialization of a family list (`ComputedStyleUtils::ValueForFontFamily`):
/// generics as keywords; a name unquoted when it is one CSS identifier, else a quoted string.
pub fn serialize_family_list(list: &[Family]) -> String {
    list.iter()
        .map(|f| match f {
            Family::Generic(g) => g.keyword().to_string(),
            Family::Named(n) => {
                let ident = !needs_quotes(n) && !n.is_empty() // AETHERCSSOMFONTFAMILYQUOTEDGENERIC (SR1107): a name read as a generic / CSS-wide word unquoted stays quoted
                    && !n.starts_with(|c: char| c.is_ascii_digit())
                    && !n.starts_with("--")
                    && !(n.starts_with('-') && n[1..].starts_with(|c: char| c.is_ascii_digit()))
                    && n.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_' || !c.is_ascii());
                if ident {
                    n.clone()
                } else {
                    format!("\"{}\"", n.replace('\\', "\\\\").replace('"', "\\\""))
                }
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

struct Registry {
    lists: Vec<Vec<Family>>,
    index: HashMap<Vec<Family>, u16>,
}

fn registry() -> &'static Mutex<Registry> {
    static R: OnceLock<Mutex<Registry>> = OnceLock::new();
    R.get_or_init(|| {
        let lists = vec![
            vec![Family::Generic(Generic::SansSerif)],
            vec![Family::Generic(Generic::Serif)],
            vec![Family::Generic(Generic::Monospace)],
            vec![Family::Named("Times New Roman".into())],
        ];
        let index = lists.iter().enumerate().map(|(i, l)| (l.clone(), i as u16)).collect();
        Mutex::new(Registry { lists, index })
    })
}

/// The id of a family list (interned; the fixed ids for the single generics and the standard font).
pub fn intern_family_list(list: Vec<Family>) -> u16 {
    let mut r = registry().lock().unwrap();
    if let Some(&i) = r.index.get(&list) {
        return i;
    }
    if r.lists.len() >= u16::MAX as usize {
        return SANS;
    }
    let i = r.lists.len() as u16;
    r.index.insert(list.clone(), i);
    r.lists.push(list);
    i
}

/// The family list of an id.
pub fn family_list(id: u16) -> Vec<Family> {
    let r = registry().lock().unwrap();
    r.lists.get(id as usize).cloned().unwrap_or_else(|| r.lists[0].clone())
}

type FaceKey = (usize, bool, bool);

fn db_face(k: FaceKey, want: Style) -> Option<&'static Face> {
    let d = db::db();
    styled_face(d.faces.get(k.0)?, k.1, k.2, want)
}

/// The face a family NAME gives for `want`: an `@font-face` family first (css-fonts-4 §4.1: author faces
/// shadow installed families of the same name), else the installed family it resolves to.
fn named_face(name: &str, want: Style) -> Option<&'static Face> {
    if let Some(f) = webfont::select(name, want) {
        return Some(f);
    }
    let d = db::db();
    let fam = d.resolve_family(name)?;
    db_face(d.select(&fam, want)?, want)
}

type StackCache = (u64, HashMap<FontSel, std::rc::Rc<Vec<&'static Face>>>);
type FallbackCache = (u64, HashMap<(char, u16, bool), Option<&'static Face>>);

thread_local! {
    static STACKS: std::cell::RefCell<StackCache> = std::cell::RefCell::new((0, HashMap::new()));
    static FALLBACK: std::cell::RefCell<FallbackCache> = std::cell::RefCell::new((0, HashMap::new()));
}

/// The faces of a selection's family list, in list order, each family once (absent families skipped),
/// then the standard font — Blink's `FontFallbackList` order before platform fallback.
pub fn stack(sel: &FontSel) -> std::rc::Rc<Vec<&'static Face>> {
    let generation = webfont::generation();
    if let Some(s) = STACKS.with(|c| {
        let c = c.borrow();
        (c.0 == generation).then(|| c.1.get(sel).cloned()).flatten()
    }) {
        return s;
    }
    let want = sel.style();
    let mut faces: Vec<&'static Face> = Vec::new();
    fn push(faces: &mut Vec<&'static Face>, f: Option<&'static Face>) {
        if let Some(f) = f {
            if !faces.iter().any(|x| x.id == f.id) {
                faces.push(f);
            }
        }
    }
    for fam in family_list(sel.family) {
        match fam {
            Family::Generic(g) => push(&mut faces, named_face(g.family_name(), want)),
            Family::Named(n) => {
                // an author family contributes every face of its unicode-range subsets
                let web = webfont::select_all(&n, want);
                if web.is_empty() {
                    push(&mut faces, named_family_face(&n, want));
                }
                for f in web {
                    push(&mut faces, Some(f));
                }
            }
        }
    }
    push(&mut faces, named_face(Generic::Serif.family_name(), want));
    if faces.is_empty() {
        // Blink's last resort (FontCache::GetLastResortFallbackFont): "Sans", then "Arial".
        push(&mut faces, named_face("sans", want));
        push(&mut faces, named_face("Arial", want));
    }
    if faces.is_empty() {
        let d = db::db();
        push(&mut faces, d.fallback_order().first().and_then(|&i| text_host::cover_face(&d.faces[i], want)));
    }
    let rc = std::rc::Rc::new(faces.into_iter().map(|f| synthesis_gate(f, sel.no_synth)).collect::<Vec<_>>());
    STACKS.with(|c| {
        let mut c = c.borrow_mut();
        if c.0 != generation {
            *c = (generation, HashMap::new());
        }
        c.1.insert(*sel, rc.clone());
    });
    rc
}

/// The primary face of a selection (its first available family).
pub fn face(sel: &FontSel) -> Option<&'static Face> {
    stack(sel).first().copied()
}

/// Platform fallback for one character (`gfx::GetFontForCharacter`): the first face in fontconfig's
/// `sans-serif` order whose cmap has it, as the style-matched face of its family (synthesized when the
/// family lacks the weight/slant).
pub fn fallback_for(c: char, sel: &FontSel) -> Option<&'static Face> {
    let key = (c, sel.weight, sel.italic);
    let generation = webfont::generation();
    if let Some(r) = FALLBACK.with(|m| {
        let m = m.borrow();
        (m.0 == generation).then(|| m.1.get(&key).copied()).flatten()
    }) {
        return r;
    }
    let d = db::db();
    let mut found = None;
    for &i in d.fallback_order() {
        let info = &d.faces[i];
        if d.covers(i, c) != Some(true) {
            continue; // AETHERFONTDBFALLBACK (SR425): the bounded cmap read decides; only the face that has `c` loads whole
        }
        let Some(f) = load_face(info) else { continue };
        let fam = info.families[0].clone();
        found = d.select(&fam, sel.style()).and_then(|k| db_face(k, sel.style())).filter(|g| g.font.glyph_index(c) != 0).or_else(|| text_host::cover_face(info, sel.style())).or(Some(f));
        break;
    }
    // FONTHINT (SR62): Chromium draws a platform-fallback face with the default render params (hinting off
    // under --font-render-hinting=none), not the face's fontconfig hintstyle — measured: Loma reached as the
    // Thai fallback of `sans-serif` renders unhinted, the same face named directly renders hintslight. A distinct
    // face id (not among the installed faces) carries that through the glyph caches.
    let found = found.map(fallback_variant);
    FALLBACK.with(|m| {
        let mut m = m.borrow_mut();
        if m.0 != generation {
            *m = (generation, HashMap::new());
        }
        m.1.insert(key, found);
    });
    found
}

/// The fallback-use twin of an installed face: same font and synthesis, its own id, never hinted.
fn fallback_variant(face: &'static Face) -> &'static Face {
    static V: OnceLock<Mutex<HashMap<u32, &'static Face>>> = OnceLock::new();
    let m = V.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut m) = m.lock() else { return face };
    m.entry(face.id).or_insert_with(|| {
        Box::leak(Box::new(Face {
            id: next_face_id(),
            font: face.font,
            synth_bold: face.synth_bold,
            synth_oblique: face.synth_oblique,
            family: face.family.clone(),
            style: face.style,
        }))
    })
}

/// The face list `text` is shaped over: the selection's stack, then (in fallback order) a platform face for
/// each character no face of the stack has.
pub fn run_faces(sel: &FontSel, text: &str) -> Vec<&'static Face> {
    let st = stack(sel);
    let mut faces: Vec<&'static Face> = st.iter().copied().collect();
    let n = faces.len();
    for c in text.chars() {
        if !needs_glyph(c) || faces.iter().any(|f| f.font.glyph_index(c) != 0 && webfont::face_allows(f, c)) { // AETHERFONTFACEURANGESHAPING (SR1260): a char only out-of-range web faces cover takes the system fallback
            continue;
        }
        if let Some(f) = fallback_for(c, sel).map(|f| synthesis_gate(f, sel.no_synth)) {
            if !faces[n..].iter().any(|x| x.id == f.id) {
                faces.push(f);
            }
        }
    }
    faces
}

/// The used line height: `mult` x size, `-mult` px when negative (a length), or (0 = `normal`) the rounded
/// metrics sum.
pub fn line_height(font: &Face, size: f32, mult: f32) -> f32 {
    if mult < 0.0 {
        layout_core::paint::line_height_length_px(mult)
    } else if mult > 0.0 {
        size * mult
    } else {
        let (a, d, g) = line_metrics(font, size);
        a + d + g
    }
}

/// Offset from a line box's top to its baseline: the half-leading model of CSS 2.2 §10.8.1 — the glyph area
/// (A + D) is centred in the line box, so (line-height - (A + D)) / 2 sits above the ascent.
pub fn baseline_offset(font: &Face, size: f32, mult: f32) -> f32 {
    let (a, d, _) = line_metrics(font, size);
    let lh = line_height(font, size, mult);
    ((lh - (a + d)) / 2.0).floor() + a
}

/// Text-decoration geometry at a size, in px: the underline's top below the baseline, the line-through's
/// top above it, and the shared thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecoMetrics {
    pub underline_offset: f32,
    pub line_through_offset: f32,
    /// AETHERCSSTEXTDECORATIONOVERLINE (SR1128): the overline's top above the baseline: the ascent in whole px (the top of
    /// the inline box, as Blink paints it: recalled, not measured; AETHER-CSS-TEXT-DECORATION-OVERLINE-METRIC-CHROMIUM owed).
    pub overline_offset: f32,
    pub thickness: f32,
}

/// css-text-decor-3/4 §2–3 as Blink paints `text-decoration-thickness: auto` and `text-underline-position:
/// auto` (measured against Chromium on 6 faces × 12 sizes, AETHERFONT.md "decorations"): the thickness is
/// max(1, size/10) — the face's `post` underline metrics are not consulted — painted as whole rows (floor);
/// the underline's top sits max(1, ⌈thickness/2⌉) below the baseline; the line-through's top is
/// round(−ascent/3 − thickness/2) from the baseline, with the ascent in whole pixels.
pub fn decoration_metrics(face: &Face, size: f32) -> DecoMetrics {
    let th = (size / 10.0).max(1.0);
    let thickness = th.floor().max(1.0);
    let underline_offset = (th / 2.0).ceil().max(1.0);
    let (asc, _, _) = line_metrics(face, size);
    let lt_top = (-(asc / 3.0) - th / 2.0 + 0.5).floor();
    DecoMetrics { underline_offset, line_through_offset: -lt_top, overline_offset: asc, thickness }
}

/// Advance of U+0020 in px (its advance in the face).
pub fn space_advance(font: &Face, size: f32) -> f32 {
    font.glyph_for_char(' ').map(|g| font.advance_em(g) * size).filter(|w| *w > 0.0).unwrap_or(size * 0.25)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chromium's decoration rows (measured; AETHERFONT.md): Liberation Sans 16/28/48 px.
    #[test]
    fn decoration_metrics_kat() {
        let Some(f) = face(&FontSel::new(SANS, 400, false)) else { return };
        if f.family != "Liberation Sans" {
            return;
        }
        let m = |s: f32| {
            let d = decoration_metrics(f, s);
            (d.underline_offset, d.thickness, -d.line_through_offset)
        };
        assert_eq!(m(16.0), (1.0, 1.0, -5.0));
        assert_eq!(m(28.0), (2.0, 2.0, -10.0));
        assert_eq!(m(48.0), (3.0, 4.0, -17.0));
        assert_eq!(m(10.0), (1.0, 1.0, -3.0));
    }

    #[test]
    fn family_list_parse_and_serialize_kat() {
        let l = parse_family_list(r#""Helvetica Neue",  Arial , sans-serif"#).unwrap();
        assert_eq!(
            l,
            vec![Family::Named("Helvetica Neue".into()), Family::Named("Arial".into()), Family::Generic(Generic::SansSerif)]
        );
        assert_eq!(serialize_family_list(&l), r#""Helvetica Neue", Arial, sans-serif"#);
        // identifier sequences collapse to single spaces; a quoted generic is a name
        let l = parse_family_list("Times   New Roman, 'serif', monospace").unwrap();
        assert_eq!(l[0], Family::Named("Times New Roman".into()));
        assert_eq!(l[1], Family::Named("serif".into()));
        assert_eq!(l[2], Family::Generic(Generic::Monospace));
        assert_eq!(serialize_family_list(&[Family::Named("Times New Roman".into())]), "\"Times New Roman\"");
        assert!(parse_family_list("inherit").is_none());
        assert!(parse_family_list("a,,b").is_none());
        assert_eq!(intern_family_list(vec![Family::Generic(Generic::Monospace)]), MONO);
        let id = intern_family_list(vec![Family::Generic(Generic::Monospace), Family::Generic(Generic::Monospace)]);
        assert!(id > STANDARD, "`monospace, monospace` is not the single generic");
    }

    #[test]
    fn stacks_resolve_like_chromium() {
        if db::db().faces.is_empty() {
            return;
        }
        let fam = |id: u16| face(&FontSel::new(id, 400, false)).map(|f| f.family.clone());
        if db::db().config.files.is_empty() && db::db().resolve_family("Inter Variable").is_some() {
            // AETHERFONTHERMETIC (SR1303): the lib-test set (TEST_GENERICS): every non-mono generic and the standard
            // font are Inter Variable, monospace JetBrains Mono, an unknown family the standard font
            for id in [STANDARD, SERIF, SANS] {
                assert_eq!(fam(id).as_deref(), Some("Inter Variable"), "id {id}");
            }
            assert_eq!(fam(MONO).as_deref(), Some("JetBrains Mono"));
            let unknown = intern_family_list(vec![Family::Named("No Such Face".into())]);
            assert_eq!(fam(unknown).as_deref(), Some("Inter Variable"), "no family matched: the standard font");
            let bold = face(&FontSel::new(SANS, 700, false)).unwrap();
            assert!(!bold.synth_bold, "the variable face is instanced at 700, not emboldened: {bold:?}");
        }
        if db::db().resolve_family("Liberation Serif").is_some() {
            assert_eq!(fam(STANDARD).as_deref(), Some("Liberation Serif"));
            assert_eq!(fam(SERIF).as_deref(), Some("Liberation Serif"));
            let unknown = intern_family_list(vec![Family::Named("No Such Face".into())]);
            assert_eq!(fam(unknown).as_deref(), Some("Liberation Serif"), "no family matched: the standard font");
        }
        if db::db().resolve_family("Liberation Sans").is_some() {
            assert_eq!(fam(SANS).as_deref(), Some("Liberation Sans"));
            let bold = face(&FontSel::new(SANS, 700, false)).unwrap();
            assert_eq!((bold.style.weight, bold.synth_bold), (700.0, false));
        }
        // synthesis where the family has no bold/italic face (WenQuanYi Zen Hei, OS/2 weight 500): Blink
        // emboldens only when the wanted weight exceeds the face's by more than 200
        if db::db().resolve_family("WenQuanYi Zen Hei").is_some() {
            let wqy = intern_family_list(vec![Family::Named("WenQuanYi Zen Hei".into())]);
            let f = face(&FontSel::new(wqy, 700, true)).unwrap();
            assert!(!f.synth_bold && f.synth_oblique, "{f:?}");
            let f = face(&FontSel::new(wqy, 900, false)).unwrap();
            assert!(f.synth_bold && !f.synth_oblique, "{f:?}");
            // CJK falls back to it from a Latin face
            let r = run_faces(&FontSel::new(SANS, 400, false), "a世");
            assert!(r.iter().any(|f| f.family == "WenQuanYi Zen Hei"), "{r:?}");
        }
    }
}

// ---- AETHERFONTDBCACHE (LEDGER SR684): the installed-font index persisted under Aether's data dir (named tail block) ----

/// Hands text_host's process font database Aether's cache directory (`<storage root>/fonts`), so a second
/// launch with an unchanged font set reads the index instead of every face's tables (`text_host::db_cache`).
/// Call before the first font use; later calls have no effect.
pub fn register_db_cache() {
    db::set_cache_dir(db_cache_dir());
}

// ---- AETHERTESTROOTS (LEDGER SR696): the font index dir under the one storage root (named tail block) ----

/// The directory [`register_db_cache`] hands text_host: `fonts/` under [`crate::storage::root_dir`] — the platform
/// data directory in production, the process's test root in a re-rooted test (`storage::init_root`, a lib
/// `TestRoot`, or a lib-test build's own process dir), so no test writes the index into the person's data dir.
pub fn db_cache_dir() -> std::path::PathBuf {
    cache_dir_for(crate::storage::root_dir(), crate::storage::root_is_platform(), db::default_cache_dir) // AETHERFONTDBCACHEONEDIR (SR746): the default in production
}

// ---- AETHERHOSTWGHT (LEDGER SR690): the installed-family face at the selection's weight / width instance (named tail block) ----

/// AETHERHOSTWGHT (SR690): the face both installed-family roads ([`named_face`], [`fallback_for`], through `db_face`)
/// draw `want` with — text_host's [`text_host::load_face_styled`]: a variable face instanced at the weight / stretch
/// (clamped to its axes; synthetic bold only where `wght` cannot reach), a static face the same object as before.
/// No size: a [`FontSel`] carries none, so `opsz` stays the face's default (owed AETHER-HOSTWGHT-OPSZ-AUTO).
pub(crate) fn styled_face(info: &db::FaceInfo, bold: bool, oblique: bool, want: Style) -> Option<&'static Face> {
    text_host::load_face_styled(info, bold, oblique, want, None)
}

#[cfg(test)]
mod testroot_tests {
    use super::*;
    use crate::storage::test_root::{process_dir, TestRoot};

    /// AETHERTESTROOTS: under a TestRoot the font index dir is the guard's `fonts/`, never the platform data
    /// directory; registering it there is harmless (set once); after the drop it is under the process's own dir.
    #[test]
    fn db_cache_dir_follows_the_root() {
        let platform = crate::storage::platform_data_dir();
        let root = TestRoot::new("aether_fontcache_kat");
        assert_eq!(db_cache_dir(), root.dir().join("fonts"));
        assert!(!db_cache_dir().starts_with(&platform), "never the platform data directory");
        register_db_cache();
        drop(root);
        assert!(db_cache_dir().starts_with(process_dir()), "a lib-test build's default root is its process dir");
        assert!(!db_cache_dir().starts_with(&platform));
    }
}

// ---- AETHERFONTDBCACHEONEDIR (LEDGER SR746): one font index dir for production, the root's for tests (named tail block) ----

/// The font index dir rule [`db_cache_dir`] applies: on the PLATFORM root (production: no re-root, not a lib-test
/// build, [`crate::storage::root_is_platform`]) text_host's shared default (`default`, i.e. `db::default_cache_dir`:
/// `$XDG_CACHE_HOME/unaos/fonts`, the dir quartzite and every cold caller use), so a machine keeps ONE index of its
/// installed faces; `<root>/fonts` when that default is unavailable (no XDG_CACHE_HOME / HOME) and always under a
/// test or re-rooted root. `default` is called only on the platform branch: a test root never reads the env.
pub fn cache_dir_for(
    root: std::path::PathBuf,
    is_platform: bool,
    default: impl FnOnce() -> Option<std::path::PathBuf>,
) -> std::path::PathBuf {
    if is_platform { default().unwrap_or_else(|| root.join("fonts")) } else { root.join("fonts") }
}

/// AETHERFONTDBCACHEONEDIR: the aether lib-test binary's boot registration — a pre-main constructor (the one
/// linker-section constructor in the tree; its fallback, should a toolchain refuse it, is a cfg(test) shim `db`
/// module that registers before delegating) that runs [`register_db_cache`] before any test thread starts, so every
/// cold reach of `db::db()` (an Aether path or a text_host-internal one: `generic_family`, raster, line) indexes
/// under the process's own dir (`storage::test_root::process_dir`), never the person's XDG cache.
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
#[used]
#[cfg_attr(target_os = "linux", unsafe(link_section = ".init_array"))]
#[cfg_attr(target_os = "macos", unsafe(link_section = "__DATA,__mod_init_func"))]
static LIBTEST_DB_CACHE: extern "C" fn() = libtest_db_cache;

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
extern "C" fn libtest_db_cache() {
    register_db_cache();
    register_test_font_set(); // AETHERFONTHERMETIC (SR1303): the vendored faces, never the machine's
}

#[cfg(test)]
mod onedir_tests {
    use super::*;
    use crate::storage::test_root::{process_dir, TestRoot};
    use std::path::PathBuf;

    /// The pure rule: platform takes the default, else (or when the default is unavailable) `<root>/fonts`;
    /// the test-root branch never asks for the default.
    #[test]
    fn cache_dir_rule_kat() {
        let root = PathBuf::from("/r");
        let x = PathBuf::from("/xdg/unaos/fonts");
        assert_eq!(cache_dir_for(root.clone(), false, || panic!("a test root never reads the default")), root.join("fonts"));
        assert_eq!(cache_dir_for(root.clone(), true, || Some(x.clone())), x);
        assert_eq!(cache_dir_for(root.clone(), true, || None), root.join("fonts"));
    }

    /// A lib-test build is never the platform root, guard held or not; under a TestRoot the dir is its `fonts/`.
    #[test]
    fn lib_test_root_is_never_platform() {
        assert!(!crate::storage::root_is_platform());
        let root = TestRoot::new("aether_onedir_kat");
        assert!(!crate::storage::root_is_platform());
        assert_eq!(db_cache_dir(), root.dir().join("fonts"));
    }

    /// The lib-test boot registration ran before any test: the process database's index dir is under the
    /// process's own dir, never text_host's XDG default (whichever test reached `db()` first).
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn lib_test_db_indexes_under_process_dir() {
        let dir = db::db().config.cache_dir.clone().expect("the lib-test build registers an index dir");
        assert!(dir.starts_with(process_dir()), "{dir:?} is under the process dir");
        if let Some(xdg) = db::default_cache_dir() {
            assert!(!dir.starts_with(&xdg), "{dir:?} is never the person's XDG cache");
        }
    }
}

// ---- AETHERFONTSYNTHESISPROPERTY (LEDGER SR750): css-fonts-4 §6 font-synthesis gates the synthesized face (named tail block) ----

/// AETHERFONTSYNTHESISPROPERTY (SR750): the face a run paints with under its font-synthesis mask — Chromium ANDs
/// `SyntheticBoldAllowed()` / `SyntheticItalicAllowed()` into every road's synthetic decision (font_cache_skia.cc
/// CreateFontPlatformData, the fallback and web-font roads); here the ONE gate over the faces [`stack`] and
/// [`run_faces`]' fallback hand on. A face whose flags the mask leaves alone is returned itself (the default mask 0
/// moves nothing); otherwise an installed face becomes its twin in text_host's loaded-face cache (the same object an
/// unsynthesized selection loads, hinting kept: [`text_host::installed_twin`]) and an `@font-face` face or fallback
/// twin its webfont `synth_variant`.
pub fn synthesis_gate(face: &'static Face, no_synth: u8) -> &'static Face {
    use layout_core::paint::{NO_SYNTH_STYLE, NO_SYNTH_WEIGHT};
    let b = face.synth_bold && no_synth & NO_SYNTH_WEIGHT == 0;
    let o = face.synth_oblique && no_synth & NO_SYNTH_STYLE == 0;
    if b == face.synth_bold && o == face.synth_oblique {
        return face;
    }
    text_host::installed_twin(face, b, o).unwrap_or_else(|| webfont::synth_variant(face, b, o))
}

// ---- AETHERCSSOMFONTFAMILYQUOTEDGENERIC (LEDGER SR1107): a family name read as a keyword unquoted serializes quoted (named tail block) ----

/// AETHERCSSOMFONTFAMILYQUOTEDGENERIC (SR1107): the six css-fonts-4 §4.2 generics, matched through [`Generic::keyword`]
/// (the ONE word table the parser and the serializer both read).
const GENERICS: [Generic; 6] =
    [Generic::Serif, Generic::SansSerif, Generic::Monospace, Generic::Cursive, Generic::Fantasy, Generic::SystemUi];

/// The generic one unquoted word names (ASCII case-insensitive), if any.
pub fn generic_of(word: &str) -> Option<Generic> {
    GENERICS.iter().copied().find(|g| g.keyword().eq_ignore_ascii_case(word))
}

/// css-fonts-4 §2.1: the CSS-wide keywords and `default` are refused as unquoted family names.
const RESERVED_FAMILY_WORDS: [&str; 6] = ["inherit", "initial", "unset", "revert", "revert-layer", "default"];

fn reserved_family_word(word: &str) -> bool {
    RESERVED_FAMILY_WORDS.iter().any(|w| w.eq_ignore_ascii_case(word))
}

/// A `Family::Named` that would re-parse as a keyword when written bare (Chromium / cssom serialize-a-string): quote it.
fn needs_quotes(name: &str) -> bool {
    generic_of(name).is_some() || reserved_family_word(name)
}

#[cfg(test)]
mod font_family_quoted_generic_tests {
    use super::*;

    /// AETHERCSSOMFONTFAMILYQUOTEDGENERIC (SR1107): a quoted generic is a NAME and serializes quoted (it printed bare).
    #[test]
    fn font_family_quoted_generic_serializes_quoted() {
        let l = parse_family_list("'serif'").unwrap();
        assert_eq!(l, vec![Family::Named("serif".into())]);
        assert_eq!(serialize_family_list(&l), r#""serif""#);
        let l = parse_family_list("'serif', serif").unwrap();
        assert_eq!(serialize_family_list(&l), r#""serif", serif"#);
        assert_eq!(serialize_family_list(&[Family::Named("Serif".into())]), r#""Serif""#);
        assert_eq!(serialize_family_list(&[Family::Named("serif foo".into())]), r#""serif foo""#, "a multi-word name stays quoted (unchanged)");
    }

    /// AETHERCSSOMFONTFAMILYQUOTEDGENERIC (SR1107): parse(serialize(x)) == x.
    #[test]
    fn font_family_quoted_generic_round_trip() {
        for v in ["'serif'", "'sans-serif'", "'inherit'", "'default'", "Arial", r#""Times New Roman""#, "'serif', serif"] {
            let l = parse_family_list(v).unwrap();
            assert_eq!(parse_family_list(&serialize_family_list(&l)), Some(l), "{v} round-trips");
        }
    }

    /// AETHERCSSOMFONTFAMILYQUOTEDGENERIC (SR1107): every keyword the parser's literal match accepted still parses.
    #[test]
    fn font_family_quoted_generic_generic_of_covers_parser() {
        for (k, g) in [
            ("serif", Generic::Serif),
            ("sans-serif", Generic::SansSerif),
            ("monospace", Generic::Monospace),
            ("cursive", Generic::Cursive),
            ("fantasy", Generic::Fantasy),
            ("system-ui", Generic::SystemUi),
        ] {
            assert_eq!(generic_of(k), Some(g));
            assert_eq!(generic_of(&k.to_ascii_uppercase()), Some(g));
            assert_eq!(parse_family_list(k), Some(vec![Family::Generic(g)]));
            assert_eq!(serialize_family_list(&[Family::Generic(g)]), k);
        }
        for w in RESERVED_FAMILY_WORDS {
            assert!(parse_family_list(w).is_none(), "{w} unquoted is refused");
            assert!(parse_family_list(&w.to_ascii_uppercase()).is_none());
            assert_eq!(parse_family_list(&format!("'{w}'")), Some(vec![Family::Named(w.into())]));
        }
    }
}

// ---- AETHERFONTSGENERICRESOLVENAMEDSERIF (LEDGER SR1120): a family NAMED like a generic resolves by installed name only (named tail block) ----

/// AETHERFONTSGENERICRESOLVENAMEDSERIF (SR1120): the face a `Family::Named` gives in [`stack`]. A name that is a css-fonts-4
/// §4.2 generic keyword (`'serif'`, `'monospace'`: quoted, so a NAME, §2.1) resolves by installed family name only (an
/// `@font-face` family, then text_host's exact family match, [`db::FontDb::select`]), never through `resolve_family`'s
/// fontconfig alias road, which maps the generic WORDS to faces; every other name keeps [`named_face`] (installed, then
/// Skia's metric-compatible aliases: Arial → Liberation Sans, and the freely substituted `sans`).
fn named_family_face(name: &str, want: Style) -> Option<&'static Face> {
    if generic_of(name).is_none() {
        return named_face(name, want);
    }
    if let Some(f) = webfont::select(name, want) {
        return Some(f);
    }
    db_face(db::db().select(name, want)?, want)
}

#[cfg(test)]
mod named_serif_tests {
    use super::*;

    fn first(list: Vec<Family>) -> Option<String> {
        face(&FontSel::new(intern_family_list(list), 400, false)).map(|f| f.family.clone())
    }

    /// AETHERFONTSGENERICRESOLVENAMEDSERIF (SR1120): `'serif', monospace` is a family NAMED serif (none installed) then the
    /// monospace generic: the stack starts at the monospace face (armed: it started at fontconfig's serif alias).
    #[test]
    fn named_serif_falls_through_to_next_family() {
        if db::db().faces.is_empty() {
            return;
        }
        let (mono, serif) = (first(vec![Family::Generic(Generic::Monospace)]), first(vec![Family::Generic(Generic::Serif)]));
        if mono == serif || db::db().select("serif", db::Style::default()).is_some() {
            return; // the host cannot tell the two apart, or installs a family literally named serif
        }
        assert_eq!(first(vec![Family::Named("serif".into()), Family::Generic(Generic::Monospace)]), mono, "armed: the named serif is skipped");
        assert_eq!(first(vec![Family::Named("Serif".into()), Family::Generic(Generic::Monospace)]), mono, "any case");
        assert_eq!(first(vec![Family::Named("monospace".into()), Family::Generic(Generic::Serif)]), serif, "a named monospace the same");
    }

    /// AETHERFONTSGENERICRESOLVENAMEDSERIF (SR1120): a list with no installed name ends at the standard font.
    #[test]
    fn named_serif_alone_is_the_standard_font() {
        if db::db().faces.is_empty() || db::db().select("serif", db::Style::default()).is_some() {
            return;
        }
        assert_eq!(first(vec![Family::Named("serif".into())]), face(&FontSel::new(STANDARD, 400, false)).map(|f| f.family.clone()));
    }

    /// AETHERFONTSGENERICRESOLVENAMEDSERIF (SR1120): names that are not generic keywords keep resolve_family's road (metric
    /// aliases, the freely substituted `sans`), and the generics keep theirs.
    #[test]
    fn named_serif_keeps_aliases_and_generics() {
        let d = db::db();
        if d.faces.is_empty() {
            return;
        }
        for n in ["Arial", "sans", "Times New Roman"] {
            if let Some(fam) = d.resolve_family(n) {
                assert_eq!(first(vec![Family::Named(n.into())]), Some(fam), "{n} kept");
            }
        }
        if let Some(fam) = d.resolve_family(Generic::Serif.family_name()) {
            assert_eq!(first(vec![Family::Generic(Generic::Serif)]), Some(fam), "the serif generic kept");
        }
    }
}

// ---- AETHERFONTHERMETIC (LEDGER SR1303): the lib-test build's one font set, the faces vendored in the tree (named tail block) ----

/// AETHERFONTHERMETIC (SR1303): the generic map of the lib-test font set, written as the UnaOS browser draws today (a
/// ROLE mapping, measured at 99a98dab6): layout_core's default `Host::intern_family_list`
/// (`unaos/libs/web/layout_core/src/lib.rs:193-204`) classes the first family into mono / serif / sans by substring and
/// user-aether's `Txt::fstyle` (`unaos/crates/user-aether/src/txt.rs:132-134`) draws MONO with the mono role and every
/// other id (serif, the standard font, system-ui, cursive, fantasy, an unknown family) with the sans role. The vendored
/// face of each role is font_core::ui's (Sans = Inter, Mono = JetBrains Mono, Fallback = Noto Sans, R124). The Chromium
/// oracle (`docs/dev/evidence/wave36-seat/audit-oracle/runtime.js`) reads this table to set Chromium the same way.
/// Owed AETHER-GENERIC-FAMILIES-ONE-TABLE: one no_std keyword -> role table both faces read.
#[cfg(test)]
pub(crate) const TEST_GENERICS: db::Generics = &[
    ("serif", &["Inter Variable"]),
    ("sans-serif", &["Inter Variable", "Noto Sans"]),
    ("monospace", &["JetBrains Mono"]),
    ("cursive", &["Inter Variable"]),
    ("fantasy", &["Inter Variable"]),
    ("system-ui", &["Inter Variable"]),
    ("sans", &["Inter Variable", "Noto Sans"]),
];

/// The tree's vendored faces (`fonts/`, pinned in `unaos/firmware/fonts.pins`).
#[cfg(test)]
pub(crate) fn test_fonts_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts")
}

/// Installs the lib-test font set in text_host before any test thread (called from [`libtest_db_cache`]).
#[cfg(test)]
#[allow(dead_code)]
fn register_test_font_set() {
    db::set_font_set(db::FontSet { dirs: vec![test_fonts_dir()], generics: TEST_GENERICS });
}

#[cfg(test)]
mod hermetic_tests {
    use super::*;

    /// The lib-test process database is the vendored set: every face under the tree's `fonts/`, exactly its three
    /// families, no fontconfig file read, and the generics resolve as the UnaOS browser draws them.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn lib_test_db_is_the_vendored_set() {
        let d = db::db();
        let dir = test_fonts_dir().canonicalize().expect("the tree's fonts/");
        assert!(!d.faces.is_empty());
        for f in &d.faces {
            assert!(f.path.canonicalize().unwrap().starts_with(&dir), "{:?} is a vendored face", f.path);
        }
        let mut fams: Vec<String> = d.faces.iter().map(|f| f.families[0].clone()).collect();
        fams.sort();
        fams.dedup();
        assert_eq!(fams, ["Inter Variable", "JetBrains Mono", "Noto Sans"]);
        assert!(d.config.files.is_empty(), "no fontconfig file was read");
        let fam = |k: &'static str| d.resolve_family(db::generic_family(k));
        for k in ["serif", "sans-serif", "system-ui", "cursive", "fantasy"] {
            assert_eq!(fam(k).as_deref(), Some("Inter Variable"), "{k}");
        }
        assert_eq!(fam("monospace").as_deref(), Some("JetBrains Mono"));
        assert_eq!(d.resolve_family("Arial"), None, "an uninstalled name misses");
        let first = d.fallback_order().first().map(|&i| d.faces[i].families[0].clone());
        assert_eq!(first.as_deref(), Some("Inter Variable"));
    }
}
