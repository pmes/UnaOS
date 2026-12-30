//! `@font-face` (css-fonts-4 §4, AETHERFONT M1): author faces, matched before installed families.
//!
//! - The rules come from css_core's parse (`CssRule::FontFace`: `font-family`, `src`, `font-weight`,
//!   `font-style`, `font-stretch`, `unicode-range` descriptors).
//! - `src` is tried in order (§4.3): `local(name)` against installed faces' full and PostScript names;
//!   `url(…)` from `data:` (decoded here), `file:` (read), or `http(s):` bytes the page loader fetched through
//!   http_core ([`store_bytes`]; `net::fetch_page` collects and fetches them beside the images). A
//!   `format()` hint naming a format font_core cannot read is skipped without fetching.
//! - Font data: sfnt (TrueType/OpenType/collections) as is; WOFF 1.0 (W3C WOFF File Format 1.0) unpacked
//!   here, zlib tables inflated by UnaOS's own `pixel_core::inflate`. WOFF 2.0 needs Brotli and the glyf
//!   transform — not implemented, so such a face is ledgered and the next source is tried.
//! - Selection inside an author family is css-fonts-4 §5.2 over the descriptor ranges, with synthesis by Blink's webfont
//!   road (`synthesis_threshold` at 600: css_segmented_font_face.cc, SR745); a face whose `unicode-range` excludes every character of the text is still the
//!   family's face for metrics (Blink keeps the first face of the segmented family as primary).

use super::db::{match_style, synthesis_threshold, Slant, Style, BOLD_THRESHOLD};
use super::Face;
use font_core::Font;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// One registered author face.
#[derive(Clone)]
pub struct WebFace {
    pub family: String,
    pub face: &'static Face,
    /// `font-weight` range (a single value is min = max).
    pub weight: (f32, f32),
    pub slant: Slant,
    pub stretch: (f32, f32),
    pub unicode_range: Vec<(u32, u32)>,
    /// The rule's identity (family + descriptors + chosen source), so re-applying a sheet is a no-op.
    key: String,
}

thread_local! {
    /// The document's author faces. Page state is per engine thread in Aether (like `images` and `media`),
    /// so two engines never see each other's `@font-face` families.
    static FACES: std::cell::RefCell<Vec<WebFace>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct Registry {
    /// Font bytes fetched by the page loader, by absolute URL.
    bytes: HashMap<String, std::sync::Arc<Vec<u8>>>,
    /// Decoded data: URLs and files, by URL (sfnt bytes leaked once).
    loaded: HashMap<String, Option<&'static [u8]>>,
}

fn reg() -> &'static Mutex<Registry> {
    static R: OnceLock<Mutex<Registry>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Registry { bytes: HashMap::new(), loaded: HashMap::new() }))
}

static GENERATION: AtomicU64 = AtomicU64::new(1);

/// Bumped whenever the author face set changes: font stacks and shaping caches key on it.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// Hands the bytes of a fetched font URL to the registry (the page loader calls this).
pub fn store_bytes(url: &str, bytes: Vec<u8>) {
    if let Ok(mut r) = reg().lock() {
        r.bytes.insert(url.to_string(), std::sync::Arc::new(bytes));
    }
}

/// SR1895: the bytes of `url` have arrived (a test's sight of a settle: a fetch may be asked for and drained in one tick, so
/// [`net_pending`] looked at between two ticks can miss it).
#[cfg(test)]
pub(crate) fn has_bytes(url: &str) -> bool {
    reg().lock().is_ok_and(|r| r.bytes.contains_key(url))
}

/// Drops every author face (a new document).
pub fn clear() {
    FACES.with(|f| {
        let mut f = f.borrow_mut();
        if !f.is_empty() {
            f.clear();
            GENERATION.fetch_add(1, Ordering::Relaxed);
        }
    });
}

/// The author faces of `family` for `want` (empty when no `@font-face` declares that family): §5.2 picks the
/// best descriptor set, and every rule with that same set is returned, the LAST declared first (css-fonts-4
/// §4.5: overlapping `unicode-range`s are checked in reverse order), so a family split into unicode-range
/// subsets falls back across its subsets per character.
pub fn select_all(family: &str, want: Style) -> Vec<&'static Face> {
    let all = FACES.with(|f| f.borrow().clone());
    let cands: Vec<&WebFace> = all.iter().filter(|f| f.family.eq_ignore_ascii_case(family)).collect();
    if cands.is_empty() {
        return Vec::new();
    }
    // §5.2 over ranges: a face whose range contains the wanted value matches it exactly; otherwise the
    // range's nearest end stands for it.
    let clamp = |v: f32, (lo, hi): (f32, f32)| v.clamp(lo, hi);
    let styles: Vec<Style> = cands
        .iter()
        .map(|f| Style {
            weight: clamp(want.weight, f.weight),
            slant: f.slant,
            stretch: clamp(want.stretch, f.stretch),
        })
        .collect();
    let Some(k) = match_style(&styles, want) else { return Vec::new() };
    let chosen = (cands[k].weight, cands[k].slant, cands[k].stretch);
    let mut out = Vec::new();
    for (i, c) in cands.iter().enumerate().rev() {
        if (c.weight, c.slant, c.stretch) != chosen {
            continue;
        }
        let face = c.face;
        let (b, o) = synthesis_threshold(Style { weight: styles[i].weight, ..face.style }, want, BOLD_THRESHOLD);
        let f = if b == face.synth_bold && o == face.synth_oblique { face } else { synth_variant(face, b, o) }; note_range(f, &c.unicode_range); out.push(f); // AETHERFONTFACEURANGESHAPING (SR1260): the face handed out carries its rule's unicode-range to the fallback decision
    }
    out
}

/// The first face [`select_all`] gives.
pub fn select(family: &str, want: Style) -> Option<&'static Face> {
    select_all(family, want).into_iter().next()
}

pub(super) fn synth_variant(face: &'static Face, bold: bool, oblique: bool) -> &'static Face {
    static V: OnceLock<Mutex<HashMap<(u32, bool, bool), &'static Face>>> = OnceLock::new();
    let m = V.get_or_init(|| Mutex::new(HashMap::new()));
    let mut m = m.lock().unwrap();
    *m.entry((face.id, bold, oblique)).or_insert_with(|| {
        Box::leak(Box::new(Face {
            id: super::next_face_id(),
            font: face.font,
            synth_bold: bold,
            synth_oblique: oblique,
            family: face.family.clone(),
            style: face.style,
        }))
    })
}

/// Formats font_core reads (css-fonts-4 §4.3 `<font-format>`); anything else is skipped unfetched.
fn format_supported(fmt: Option<&str>) -> bool {
    match fmt.map(|f| f.to_ascii_lowercase()) {
        None => true,
        Some(f) => matches!(
            f.as_str(),
            "truetype" | "opentype" | "woff" | "collection" | "truetype-variations" | "opentype-variations"
        ),
    }
}

struct SliceSrc<'a>(&'a [u8], usize);
impl pixel_core::inflate::ByteSource for SliceSrc<'_> {
    fn next(&mut self) -> Option<u8> {
        let b = self.0.get(self.1).copied();
        self.1 += 1;
        b
    }
}
struct VecSink(Vec<u8>, usize);
impl pixel_core::inflate::Sink for VecSink {
    fn push(&mut self, byte: u8) -> Result<(), ()> {
        if self.0.len() >= self.1 {
            return Err(());
        }
        self.0.push(byte);
        Ok(())
    }
}

fn be16(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes(d.get(o..o + 2)?.try_into().ok()?))
}
fn be32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

/// WOFF 1.0 → sfnt (W3C "WOFF File Format 1.0" §3–§5): the table directory is rebuilt with 4-byte aligned
/// tables; a table whose compLength < origLength is a zlib stream of origLength bytes.
pub fn woff1_to_sfnt(d: &[u8]) -> Option<Vec<u8>> {
    if be32(d, 0)? != 0x774F_4646 {
        return None;
    }
    let flavor = be32(d, 4)?;
    let num = be16(d, 12)? as usize;
    let total = be32(d, 16)? as usize;
    if num == 0 || num > 4096 || total > 64 << 20 {
        return None;
    }
    let mut tables: Vec<([u8; 4], Vec<u8>, u32)> = Vec::with_capacity(num);
    for i in 0..num {
        let e = 44 + 20 * i;
        let tag: [u8; 4] = d.get(e..e + 4)?.try_into().ok()?;
        let (off, comp, orig, cksum) =
            (be32(d, e + 4)? as usize, be32(d, e + 8)? as usize, be32(d, e + 12)? as usize, be32(d, e + 16)?);
        let raw = d.get(off..off.checked_add(comp)?)?;
        let data = if comp < orig {
            let mut sink = VecSink(Vec::with_capacity(orig), orig);
            pixel_core::inflate::zlib_inflate(&mut SliceSrc(raw, 0), &mut sink).ok()?;
            if sink.0.len() != orig {
                return None;
            }
            sink.0
        } else if comp == orig {
            raw.to_vec()
        } else {
            return None;
        };
        tables.push((tag, data, cksum));
    }
    tables.sort_by_key(|t| t.0);
    let mut sel = 0u16;
    while (2u32 << sel) <= num as u32 {
        sel += 1;
    }
    let search = (1u16 << sel) * 16;
    let mut out = Vec::with_capacity(total.max(12 + 16 * num));
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&(num as u16).to_be_bytes());
    out.extend_from_slice(&search.to_be_bytes());
    out.extend_from_slice(&sel.to_be_bytes());
    out.extend_from_slice(&((num as u16) * 16 - search).to_be_bytes());
    let mut off = 12 + 16 * num;
    let mut body = Vec::new();
    for (tag, data, ck) in &tables {
        out.extend_from_slice(tag);
        out.extend_from_slice(&ck.to_be_bytes());
        out.extend_from_slice(&(off as u32).to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        off = 12 + 16 * num + body.len();
    }
    out.extend_from_slice(&body);
    Some(out)
}

/// Decodes a font resource to sfnt bytes the process keeps (None when unreadable).
fn sfnt_of(bytes: &[u8]) -> Option<&'static [u8]> {
    let data = if bytes.starts_with(b"wOFF") {
        woff1_to_sfnt(bytes)?
    } else if bytes.starts_with(b"wOF2") {
        crate::ledger::record_css("font-face-woff2-unsupported");
        return None;
    } else {
        bytes.to_vec()
    };
    Font::parse(&data).ok()?;
    Some(Box::leak(data.into_boxed_slice()))
}

fn data_url_bytes(url: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let (meta, payload) = url.strip_prefix("data:")?.split_once(',')?;
    if meta.contains(";base64") {
        let clean: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
        base64::engine::general_purpose::STANDARD.decode(clean).ok()
    } else {
        Some(percent_decode_bytes(payload))
    }
}

/// The sfnt bytes of a `url()` source, if available now.
fn url_sfnt(url: &str) -> Option<&'static [u8]> {
    if !crate::security::reach::page_may_name(url, crate::security::reach::Road::Other) {
        return None; // SR2044: before the store, which every page of the program shares
    }
    {
        let r = reg().lock().ok()?;
        if let Some(x) = r.loaded.get(url) {
            return *x;
        }
    }
    let raw: Option<Vec<u8>> = if url.starts_with("data:") {
        data_url_bytes(url)
    } else if let Some(p) = url.strip_prefix("file://") {
        std::fs::read(percent_decode(p)).ok()
    } else {
        reg().lock().ok()?.bytes.get(url).map(|b| b.as_ref().clone())
    };
    let s = raw.as_deref().and_then(sfnt_of);
    if raw.is_some() {
        reg().lock().ok()?.loaded.insert(url.to_string(), s);
    }
    s
}

fn percent_decode_bytes(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

fn percent_decode(s: &str) -> String {
    String::from_utf8_lossy(&percent_decode_bytes(s)).into_owned()
}

/// `local(name)`: an installed face whose full or PostScript name is `name` (css-fonts-4 §4.3).
fn local_face(name: &str) -> Option<&'static Face> {
    let d = super::db::db();
    let info = d.faces.iter().find(|f| f.full_names.iter().any(|n| n.eq_ignore_ascii_case(name)))?;
    super::load_face(info)
}

/// Parses a `font-weight` descriptor: `normal`/`bold`/number, or a range of two.
fn weight_desc(v: &str) -> (f32, f32) {
    let one = |s: &str| match s {
        "normal" => Some(400.0),
        "bold" => Some(700.0),
        n => n.parse::<f32>().ok().filter(|w| (1.0..=1000.0).contains(w)),
    };
    let parts: Vec<&str> = v.split_whitespace().collect();
    match parts.as_slice() {
        [a] => one(a).map(|w| (w, w)),
        [a, b] => one(a).zip(one(b)).map(|(a, b)| (a.min(b), a.max(b))),
        _ => None,
    }
    .unwrap_or((400.0, 400.0))
}

fn stretch_desc(v: &str) -> (f32, f32) {
    let one = |s: &str| -> Option<f32> {
        Some(match s {
            "normal" => 100.0,
            "ultra-condensed" => 50.0,
            "extra-condensed" => 62.5,
            "condensed" => 75.0,
            "semi-condensed" => 87.5,
            "semi-expanded" => 112.5,
            "expanded" => 125.0,
            "extra-expanded" => 150.0,
            "ultra-expanded" => 200.0,
            p => p.strip_suffix('%')?.parse().ok()?,
        })
    };
    let parts: Vec<&str> = v.split_whitespace().collect();
    match parts.as_slice() {
        [a] => one(a).map(|w| (w, w)),
        [a, b] => one(a).zip(one(b)).map(|(a, b)| (a.min(b), a.max(b))),
        _ => None,
    }
    .unwrap_or((100.0, 100.0))
}

/// Registers the `@font-face` rules of parsed sheets (document order). URLs resolve against `base`.
/// Returns how many faces are registered after the call.
pub fn apply_rules(sheets: &[css_core::stylesheet::Stylesheet], base: &str) -> usize {
    use css_core::stylesheet::{CssRule, FontSource};
    let text = |v: Option<&[css_core::CV]>| -> String {
        v.map(|v| css_core::serialize::to_css(v).trim().to_ascii_lowercase()).unwrap_or_default()
    };
    let mut wanted: Vec<WebFace> = Vec::new();
    fn walk<'a>(rules: &'a [CssRule], out: &mut Vec<&'a css_core::stylesheet::FontFace>) {
        for r in rules {
            match r {
                CssRule::FontFace(f) => out.push(f),
                CssRule::Media(_, inner) | CssRule::Supports(_, inner) | CssRule::LayerBlock(_, inner) => {
                    walk(inner, out)
                }
                _ => {}
            }
        }
    }
    let mut rules = Vec::new();
    let script = SCRIPT_SHEETS.with(|s| s.borrow().clone()); for s in sheets.iter().chain(script.iter().map(|s| &**s)) { // AETHERFONTFACECONSTRUCTOR (SR1225): the faces `document.fonts.add` holds register after the document's, through this one fn
        walk(&s.rules, &mut rules);
    }
    for ff in rules {
        let Some(family) = ff.family() else { continue };
        let weight = weight_desc(&text(ff.descriptor("font-weight")));
        let style_s = text(ff.descriptor("font-style"));
        let slant = if style_s.starts_with("italic") {
            Slant::Italic
        } else if style_s.starts_with("oblique") {
            Slant::Oblique
        } else {
            Slant::Normal
        };
        let stretch = stretch_desc(&text(ff.descriptor("font-stretch")));
        let unicode_range: Vec<(u32, u32)> = ff
            .descriptor("unicode-range")
            .map(|v| {
                urange_of(v) // AETHERFONTFACELAZYLOAD (SR1253): rebuilt from the tokens (the serialized form loses the `<urange>` text)
            })
            .unwrap_or_default();
        let mut chosen: Option<(&'static Face, String)> = None; let mut net = false;
        for src in ff.sources() {
            match src {
                FontSource::Local(name) => {
                    if let Some(f) = local_face(&name) {
                        chosen = Some((f, format!("local({name})")));
                        break;
                    }
                }
                FontSource::Url { url, format } => {
                    if !format_supported(format.as_deref()) {
                        continue;
                    }
                    let abs = crate::images::resolve(base, &url);
                    if let Some(bytes) = url_sfnt(&abs) {
                        if let Ok(font) = Font::parse(bytes) {
                            let face: &'static Face = Box::leak(Box::new(Face {
                                id: super::next_face_id(),
                                font,
                                synth_bold: false,
                                synth_oblique: false,
                                family: family.clone(),
                                style: super::db::style_of(&font),
                            }));
                            chosen = Some((face, abs));
                            break;
                        }
                    } else {
                        if !net { net = lazy_defer(&family, weight, slant, stretch, &unicode_range, &abs); } crate::ledger::record_css(&format!("font-face-src-unavailable:{}", &abs[..abs.len().min(48)])); // AETHERFONTFACECSSINSERTEDNET (SR1249): a url the parser-time sheets never named is asked of SR1235's one road (one source per rule); AETHERFONTFACELAZYLOAD (SR1253): deferred to the needed check (`lazy_ask`), never asked unused
                    }
                }
            }
        }
        let Some((face, src_key)) = chosen else { continue };
        let key = format!("{family}|{weight:?}|{slant:?}|{stretch:?}|{unicode_range:?}|{src_key}");
        wanted.push(WebFace { family, face, weight, slant, stretch, unicode_range, key });
    }
    lazy_ask(&wanted, sheets.is_empty()); crate::js::window::fontfaceset_settle(); // AETHERFONTFACELAZYLOAD (SR1253): the deferred rules a used family / style / code point needs are asked before the settle; AETHERFONTFACESETREADY (SR1218): every face this cascade can get is registered when it returns (loads are synchronous): `document.fonts.ready` settles as the next task
    FACES.with(|cell| {
        let mut faces = cell.borrow_mut();
        let same = faces.len() == wanted.len() && faces.iter().zip(&wanted).all(|(a, b)| a.key == b.key);
        if !same {
            // keep the already-loaded Face of an unchanged rule (ids stay stable for the caches)
            let old: HashMap<String, &'static Face> = faces.iter().map(|f| (f.key.clone(), f.face)).collect();
            for w in wanted.iter_mut() {
                if let Some(f) = old.get(&w.key) {
                    w.face = f;
                }
            }
            *faces = wanted;
            GENERATION.fetch_add(1, Ordering::Relaxed);
        }
        faces.len()
    })
}

/// The `url()` sources of every `@font-face` in a CSS text, resolved against `base` (for the loader).
pub fn font_urls(css: &str, base: &str) -> Vec<String> {
    use css_core::stylesheet::{CssRule, FontSource};
    let sheet = css_core::stylesheet::parse_stylesheet(css);
    let mut out = Vec::new();
    for r in &sheet.rules {
        if let CssRule::FontFace(ff) = r {
            for s in ff.sources().into_iter().filter(|_| !prefetch_skips(ff)) { // AETHERFONTFACELAZYLOAD (SR1253): the loader's prefetch skips a rule whose unicode-range misses U+0000-00FF
                if let FontSource::Url { url, format } = s {
                    if format_supported(format.as_deref()) && !url.starts_with("data:") {
                        let abs = crate::images::resolve(base, &url);
                        if (abs.starts_with("http://") || abs.starts_with("https://")) && !out.contains(&abs) {
                            out.push(abs);
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WOFF 1.0 file built here from a real sfnt (each table zlib-compressed by… nothing: stored raw,
    /// compLength = origLength) round-trips to a parseable font; the decoder's zlib path is covered by
    /// `woff1_zlib_table` with a stored-block deflate stream.
    #[test]
    fn woff1_roundtrip() {
        let Ok(ttf) = std::fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf") else { return crate::loopback::test_fetch::skipped("DejaVuSans.ttf is not installed here") };
        let f = Font::parse(&ttf).unwrap();
        let tags: Vec<[u8; 4]> = f.table_tags().collect();
        let n = tags.len();
        let mut woff = vec![0u8; 44 + 20 * n];
        woff[0..4].copy_from_slice(b"wOFF");
        woff[4..8].copy_from_slice(&0x0001_0000u32.to_be_bytes());
        woff[12..14].copy_from_slice(&(n as u16).to_be_bytes());
        woff[16..20].copy_from_slice(&(ttf.len() as u32 + 4096).to_be_bytes());
        for (i, t) in tags.iter().enumerate() {
            let data = f.table(t).unwrap();
            let off = woff.len();
            let e = 44 + 20 * i;
            woff[e..e + 4].copy_from_slice(t);
            woff[e + 4..e + 8].copy_from_slice(&(off as u32).to_be_bytes());
            woff[e + 8..e + 12].copy_from_slice(&(data.len() as u32).to_be_bytes());
            woff[e + 12..e + 16].copy_from_slice(&(data.len() as u32).to_be_bytes());
            woff.extend_from_slice(data);
            while woff.len() % 4 != 0 {
                woff.push(0);
            }
        }
        let sfnt = woff1_to_sfnt(&woff).expect("unpacks");
        let g = Font::parse(&sfnt).expect("parses");
        assert_eq!(g.num_glyphs, f.num_glyphs);
        assert_eq!(g.glyph_index('A'), f.glyph_index('A'));
        assert_eq!(font_core::name::family(&g).as_deref(), Some("DejaVu Sans"));
    }

    #[test]
    fn woff1_zlib_table() {
        // zlib stream with one stored block holding "abcd": 78 01 | 01 04 00 fb ff 'abcd' | adler32
        let payload = b"abcd";
        let mut z = vec![0x78, 0x01, 0x01, 0x04, 0x00, 0xfb, 0xff];
        z.extend_from_slice(payload);
        let (mut a, mut b) = (1u32, 0u32);
        for &x in payload {
            a = (a + x as u32) % 65521;
            b = (b + a) % 65521;
        }
        z.extend_from_slice(&((b << 16) | a).to_be_bytes());
        let mut sink = VecSink(Vec::new(), 4);
        pixel_core::inflate::zlib_inflate(&mut SliceSrc(&z, 0), &mut sink).unwrap();
        assert_eq!(sink.0, payload);
    }

    /// @font-face through the cascade's own path: two rules of one family (data: URIs of an OpenType/CFF face
    /// and its bold), §5.2 selection between them, synthesis, local(), and the stack putting the author family
    /// before installed ones.
    #[test]
    fn font_face_rules_kat() {
        use base64::Engine as _;
        let (Ok(reg_b), Ok(bold_b)) = (
            std::fs::read("/usr/share/fonts/opentype/tlwg/Loma.otf"),
            std::fs::read("/usr/share/fonts/opentype/tlwg/Loma-Bold.otf"),
        ) else {
            crate::loopback::test_fetch::skipped("the Loma faces are not installed here");
            return;
        };
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let css = format!(
            "@font-face {{ font-family: KatFace; src: url(data:font/otf;base64,{}) format('opentype'); }}\n\
             @font-face {{ font-family: KatFace; font-weight: 700; src: url(data:font/otf;base64,{}); }}\n\
             @font-face {{ font-family: KatLocal; src: local(\"DejaVu Sans Bold\"), url(nowhere.woff2) format('woff2'); }}",
            b64(&reg_b),
            b64(&bold_b)
        );
        let sheet = css_core::stylesheet::parse_stylesheet(&css);
        let n = apply_rules(std::slice::from_ref(&sheet), "file:///");
        assert!(n >= 2, "registered {n}");
        let want = |w: f32, slant: Slant| Style { weight: w, slant, stretch: 100.0 };
        let r = select("KatFace", want(400.0, Slant::Normal)).unwrap();
        assert_eq!((r.style.weight, r.synth_bold, r.synth_oblique), (400.0, false, false));
        let b = select("katface", want(700.0, Slant::Normal)).unwrap();
        assert_eq!((b.style.weight, b.synth_bold), (700.0, false));
        let i = select("KatFace", want(400.0, Slant::Italic)).unwrap();
        assert!(i.synth_oblique && !i.synth_bold, "no italic rule: synthetic oblique");
        if crate::fonts::db::db().resolve_family("DejaVu Sans").is_some() {
            let l = select("KatLocal", want(400.0, Slant::Normal)).unwrap();
            assert_eq!(font_core::name::family(&l.font).as_deref(), Some("DejaVu Sans"));
        }
        // the author family heads the stack
        let id = crate::fonts::intern_family_list(vec![
            crate::fonts::Family::Named("KatFace".into()),
            crate::fonts::Family::Generic(crate::fonts::Generic::SansSerif),
        ]);
        let f = crate::fonts::face(&crate::fonts::FontSel::new(id, 700, false)).unwrap();
        assert_eq!(f.family, "KatFace");
        assert!(select("NotDeclared", want(400.0, Slant::Normal)).is_none());
    }

    #[test]
    fn descriptors_kat() {
        assert_eq!(weight_desc("bold"), (700.0, 700.0));
        assert_eq!(weight_desc("300 600"), (300.0, 600.0));
        assert_eq!(stretch_desc("condensed"), (75.0, 75.0));
        assert_eq!(stretch_desc("50% 200%"), (50.0, 200.0));
        assert!(
            format_supported(Some("woff"))
                && !format_supported(Some("woff2"))
                && !format_supported(Some("embedded-opentype"))
        );
    }
}

// ---- AETHERFONTFACESETREADY (LEDGER SR1218): the registered faces `document.fonts` iterates and `load` answers (named tail block) ----

/// AETHERFONTFACESETREADY (SR1218): the registered author faces as JSON `[[family, style, weight], …]` in document order
/// (a rule none of whose sources loaded is not registered, so not listed).
pub fn faces_json() -> String {
    let desc = |w: &WebFace| {
        let style = match w.slant { Slant::Italic => "italic", Slant::Oblique => "oblique", _ => "normal" };
        let weight = if w.weight.0 == w.weight.1 { format!("{}", w.weight.0) } else { format!("{} {}", w.weight.0, w.weight.1) };
        serde_json::json!([w.family, style, weight])
    };
    FACES.with(|f| serde_json::Value::Array(f.borrow().iter().map(desc).collect()).to_string())
}

/// AETHERFONTFACESETREADY (SR1218): the indices (into [`faces_json`]) of the registered faces whose family a face of
/// `stack` (layout's matcher, `fonts::stack`) carries.
pub fn matched_json(stack: &[&'static Face]) -> String {
    let hit = |w: &WebFace| stack.iter().any(|s| s.family.eq_ignore_ascii_case(&w.family));
    FACES.with(|f| serde_json::json!(f.borrow().iter().enumerate().filter(|(_, w)| hit(w)).map(|(i, _)| i).collect::<Vec<_>>()).to_string())
}

// ---- AETHERFONTFACECONSTRUCTOR (LEDGER SR1225): the faces a script's `FontFaceSet.add` holds, registered through `apply_rules` (named tail block) ----

thread_local! {
    /// AETHERFONTFACECONSTRUCTOR (SR1225): the loaded FontFaces `document.fonts` holds, each ONE composed `@font-face` rule, in
    /// set order; [`apply_rules`] registers them after the document's (css-font-loading-3: CSS-connected faces first).
    static SCRIPT_SHEETS: std::cell::RefCell<Vec<std::rc::Rc<css_core::stylesheet::Stylesheet>>> = const { std::cell::RefCell::new(Vec::new()) };
    /// AETHERFONTFACECONSTRUCTOR (SR1225): how many entries at the tail of `FACES` the script sheets registered.
    static SCRIPT_N: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// AETHERFONTFACECONSTRUCTOR (SR1225): the script faces, every op through the ONE registration fn ([`apply_rules`] over no
/// document sheet registers exactly the script sheets). "n": how many script faces are registered. "probe": would the one
/// rule `css[0]` register (1) or not (0) — `FACES`, the script sheets and `SCRIPT_N` are restored whatever the answer, and a
/// probe that registered nothing leaves `GENERATION` alone. "set": the script sheets become `css` (set order) and register
/// now, after the document's faces (usable before the next cascade). "reset": a new document's prelude drops them.
pub fn script_faces(op: &str, css: &[String]) -> usize {
    let parse = |c: &String| std::rc::Rc::new(css_core::stylesheet::parse_stylesheet(c));
    let base = crate::images::page_base();
    match op {
        "probe" => {
            let Some(rule) = css.first() else { return 0 };
            let saved_faces = FACES.with(|f| std::mem::take(&mut *f.borrow_mut()));
            let saved_sheets = SCRIPT_SHEETS.with(|s| std::mem::replace(&mut *s.borrow_mut(), vec![parse(rule)]));
            let n = apply_rules(&[], &base);
            SCRIPT_SHEETS.with(|s| *s.borrow_mut() = saved_sheets);
            FACES.with(|f| *f.borrow_mut() = saved_faces);
            n
        }
        "set" => {
            let doc: Vec<WebFace> = FACES.with(|f| {
                let f = f.borrow();
                f[..f.len().saturating_sub(SCRIPT_N.with(|n| n.get()))].to_vec()
            });
            SCRIPT_SHEETS.with(|s| *s.borrow_mut() = css.iter().map(parse).collect());
            let n = apply_rules(&[], &base);
            FACES.with(|f| {
                let mut f = f.borrow_mut();
                let script = std::mem::replace(&mut *f, doc);
                f.extend(script);
            });
            SCRIPT_N.with(|c| c.set(n));
            GENERATION.fetch_add(1, Ordering::Relaxed);
            n
        }
        "reset" => {
            net_forget(); SCRIPT_SHEETS.with(|s| s.borrow_mut().clear()); // AETHERFONTFACENETSOURCE (SR1235): a new document forgets the last one's font fetches (a late result is discarded)
            let n = SCRIPT_N.with(|c| c.replace(0));
            if n > 0 {
                FACES.with(|f| {
                    let mut f = f.borrow_mut();
                    let keep = f.len().saturating_sub(n);
                    f.truncate(keep);
                });
                GENERATION.fetch_add(1, Ordering::Relaxed);
            }
            0
        }
        _ => SCRIPT_N.with(|c| c.get()),
    }
}

// ---- AETHERFONTFACENETSOURCE (LEDGER SR1235): a script FontFace's http(s) source fetched off the engine thread on the sync roads' client, settled at the tick into the one byte store (named tail block) ----

/// AETHERFONTFACENETSOURCE (SR1235): font urls script faces asked of the network, keyed by the asking engine thread (the
/// image road's shape, `images::request_lazy`): true = in flight (one request per url), false = failed for this document.
static NET_ASKED: Mutex<Option<HashMap<(std::thread::ThreadId, String), bool>>> = Mutex::new(None);
/// AETHERFONTFACENETSOURCE (SR1235): settled fetches (thread, document epoch, url, body), drained by [`take_net_settled`].
#[allow(clippy::type_complexity)]
static NET_DONE: Mutex<Vec<(std::thread::ThreadId, u64, String, Result<Vec<u8>, String>)>> = Mutex::new(Vec::new());
thread_local! {
    /// AETHERFONTFACENETSOURCE (SR1235): this engine thread's document epoch ([`net_forget`] bumps it): a fetch the last
    /// document started that settles later is discarded, never stored or woken into the new one.
    static NET_EPOCH: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
/// AETHERFONTFACENETSOURCE (SR1235): the idle limit on each socket read / write, the whole-exchange deadline, the body cap
/// (the loader's 10 MB): a slow, silent or oversized answer is a failure (NetworkError), never a truncated store.
const NET_IDLE_S: u64 = 15;
const NET_DEADLINE_S: u64 = 60;
const NET_BODY_MAX: usize = 10 * 1024 * 1024;

/// AETHERFONTFACENETSOURCE (SR1235): asks the network for the first http(s) source of the one composed rule `css` (the
/// loader's own [`font_urls`]) that has not failed: 0 when it is stored (or there is none left), 1 while it is in flight.
pub fn net_fetch(css: &str) -> usize {
    let (me, epoch) = (std::thread::current().id(), NET_EPOCH.with(|e| e.get()));
    for u in font_urls(css, &crate::images::page_base()) {
        if reg().lock().is_ok_and(|r| r.bytes.contains_key(&u) || r.loaded.contains_key(&u)) { return 0; }
        let mut asked = NET_ASKED.lock().unwrap();
        let asked = asked.get_or_insert_with(Default::default);
        match asked.get(&(me, u.clone())) { Some(true) => return 1, Some(false) => continue, None => {} }
        let Some(url) = crate::security::subresource_url(&u, "font") else { asked.insert((me, u), false); continue };
        asked.insert((me, u.clone()), true);
        let (key, ctx) = (u.clone(), crate::security::RequestContext::for_subresource("font", false)); // SR1892
        let spawned = std::thread::Builder::new().name("aether-font-net".into()).spawn(move || {
            use std::io::Read;
            let body = (|| -> Result<Vec<u8>, String> {
                let t0 = std::time::Instant::now();
                let client = crate::net::blocking_client_builder(ctx).timeout(std::time::Duration::from_secs(NET_IDLE_S)).build().map_err(|e| e.to_string())?;
                let mut resp = client.get(&url).header("Priority", crate::net::Priority::Font.header()).send().map_err(|e| e.to_string())?;
                let status = resp.status().as_u16();
                if !(200..300).contains(&status) { return Err(format!("HTTP {status}")); }
                let (mut body, mut buf) = (Vec::new(), vec![0u8; 64 * 1024]);
                loop {
                    let n = resp.read(&mut buf).map_err(|e| e.to_string())?;
                    if n == 0 { return Ok(body); }
                    body.extend_from_slice(&buf[..n]);
                    if body.len() > NET_BODY_MAX { return Err("body exceeds 10 MB".into()); }
                    if t0.elapsed().as_secs() >= NET_DEADLINE_S { return Err(format!("no whole body in {NET_DEADLINE_S} s")); }
                }
            })();
            NET_DONE.lock().unwrap().push((me, epoch, key, body));
        });
        if spawned.is_err() { NET_DONE.lock().unwrap().push((me, epoch, u, Err("no fetch thread".into()))); }
        return 1;
    }
    0
}

/// AETHERFONTFACENETSOURCE (SR1235): this engine thread has a script font fetch in flight (`document.fonts.ready` waits).
pub fn net_pending() -> bool {
    let me = std::thread::current().id();
    NET_ASKED.lock().unwrap().as_ref().is_some_and(|a| a.iter().any(|((t, _), f)| *t == me && *f))
}

/// AETHERFONTFACENETSOURCE (SR1235): the engine tick's drain: this thread's settled fetches of THIS document go into the one
/// byte store ([`store_bytes`], read by `url_sfnt`) or are marked failed; the prelude's wake fn then re-probes each face.
pub fn take_net_settled() -> bool {
    lazy_recheck(); let (me, epoch) = (std::thread::current().id(), NET_EPOCH.with(|e| e.get()));
    let mine: Vec<_> = {
        let mut d = NET_DONE.lock().unwrap();
        let (m, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *d).into_iter().partition(|x| x.0 == me);
        *d = rest;
        m
    };
    let mut any = false;
    for (_, _, url, body) in mine.into_iter().filter(|x| x.1 == epoch) {
        any = true;
        let ok = match body {
            Ok(b) => { store_bytes(&url, b); true }
            Err(e) => { crate::ledger::record_css(&format!("font-net-fetch-failed:{}: {e}", &url[..url.len().min(48)])); false }
        };
        if let Some(a) = NET_ASKED.lock().unwrap().as_mut() { if ok { a.remove(&(me, url)); } else { a.insert((me, url), false); } }
    }
    if any { crate::js::window::fontface_net_settled(net_pending()); } any // AETHERFONTFACECSSINSERTEDNET (SR1249): the tick touches the page on a settle, so the next relayout (and any script layout read) registers a CSS face through apply_rules
}

/// AETHERFONTFACENETSOURCE (SR1235): a new document (the prelude's "reset"): this thread's asks, failures and unsettled
/// results are dropped and the epoch moves, so a fetch still in flight is discarded when it lands.
pub fn net_forget() {
    let me = std::thread::current().id();
    NET_EPOCH.with(|e| e.set(e.get() + 1));
    if let Some(a) = NET_ASKED.lock().unwrap().as_mut() { a.retain(|(t, _), _| *t != me); }
    NET_DONE.lock().unwrap().retain(|x| x.0 != me);
}

// ---- AETHERFONTFACECSSINSERTEDNET (LEDGER SR1249): an @font-face http(s) source the parser-time sheets never named, asked of SR1235's one road from apply_rules (named tail block) ----

thread_local! {
    /// AETHERFONTFACECSSINSERTEDNET (SR1249): the http(s) font urls of this engine thread's document's parser-time sheets (the
    /// loader's own discovery, [`font_urls`] over `net::inline_style_blocks` and the fetched sheets, at the page base the cascade
    /// resolves with): the loader asked these (stored or failed). None before any document loads (an engine-less cascade).
    static CSS_NET_KNOWN: std::cell::RefCell<Option<std::collections::HashSet<String>>> = const { std::cell::RefCell::new(None) };
    /// AETHERFONTFACECSSINSERTEDNET (SR1249): true while a nested frame's snapshot cascade runs (it never fetches).
    static CSS_NET_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// AETHERFONTFACECSSINSERTEDNET (SR1249): font requests in flight on this road per document (the seat's burst bound): a rule
/// that finds it full is asked by a later cascade (every settle relayouts).
const CSS_NET_MAX: usize = 6;

/// AETHERFONTFACECSSINSERTEDNET (SR1249): `load_impl`, before any script runs: the document's parser-time sheets name the urls
/// the loader asked; [`apply_rules`] never fetches those.
pub fn css_net_known(html: &str, external: &[String]) {
    let base = crate::images::page_base();
    let known = crate::net::inline_style_blocks(html).iter().chain(external).flat_map(|css| prefetch_font_urls(css, &base)).collect(); // AETHERFONTFACELAZYLOAD (SR1253): what the loader prefetched (a lazy subset is left to the lazy road)
    CSS_NET_KNOWN.with(|k| *k.borrow_mut() = Some(known));
}

/// AETHERFONTFACECSSINSERTEDNET (SR1249): runs `f` (a nested frame's cascade) with this road held.
pub fn css_net_off<R>(f: impl FnOnce() -> R) -> R {
    let was = CSS_NET_OFF.with(|o| o.replace(true));
    let r = f();
    CSS_NET_OFF.with(|o| o.set(was));
    r
}

/// AETHERFONTFACECSSINSERTEDNET (SR1249): [`apply_rules`]' no-bytes branch: an http(s) `abs` the page's own cascade meets and the
/// loader never asked goes to [`net_fetch`] as one composed rule (its in-flight set, failure memory, epoch, CSP gate and caps).
/// True while it is in flight or waits for the cap (the rule asks no other source this cascade).
fn css_net_ask(abs: &str) -> bool {
    if !(abs.starts_with("http://") || abs.starts_with("https://")) || CSS_NET_OFF.with(|o| o.get()) || !CSS_NET_KNOWN.with(|k| k.borrow().as_ref().is_some_and(|k| !k.contains(abs))) {
        return false;
    }
    let me = std::thread::current().id();
    let (flying, this) = NET_ASKED.lock().unwrap().as_ref().map_or((0, false), |a| (a.iter().filter(|((t, _), f)| *t == me && **f).count(), a.get(&(me, abs.to_string())) == Some(&true)));
    if this || flying >= CSS_NET_MAX {
        return true;
    }
    net_fetch(&format!("@font-face{{font-family:a;src:url(\"{}\")}}", abs.replace('\\', "\\\\").replace('"', "\\\""))) > 0
}

// ---- AETHERFONTFACELAZYLOAD (LEDGER SR1253): a CSS @font-face face is fetched only when text needs it: the families / styles / code points the shaper's cache misses record, decided by the one style matcher, the loader prefetching only range-less or Latin-covering faces (named tail block) ----

/// AETHERFONTFACELAZYLOAD (SR1253): one deferred `@font-face` rule: family (lower case), descriptors, `unicode-range` and the
/// http(s) source SR1249's road would ask.
#[derive(Clone)]
struct LazyRule {
    family: String,
    weight: (f32, f32),
    slant: Slant,
    stretch: (f32, f32),
    urange: Vec<(u32, u32)>,
    abs: String,
}

type LazyCand = (String, (f32, f32), Slant, (f32, f32));

/// AETHERFONTFACELAZYLOAD (SR1253): this engine thread's record and the last cascade's declared-not-needed rules. The record
/// is per engine thread and only grows (the shaper has no document in hand: AETHER-FONTFACE-LAZY-PER-DOCUMENT owed).
#[derive(Default)]
struct Lazy {
    /// family -> the (weight, italic, stretch) runs ask of it and the code points shaped in runs listing it.
    used: HashMap<String, (Vec<(u16, bool, u16)>, std::collections::HashSet<u32>)>,
    /// the families any @font-face of the last cascade declares (registered or deferred).
    declared: std::collections::HashSet<String>,
    /// family-list id -> does it list a declared family (reset when `declared` changes).
    lists: HashMap<u16, bool>,
    grew: bool,
    hold: bool,
    waiting: bool,
    pending: Vec<LazyRule>,
    idle: Vec<LazyRule>,
    cands: Vec<LazyCand>,
    records: u64,
    rechecks: u64,
}

thread_local! {
    static LAZY: std::cell::RefCell<Lazy> = std::cell::RefCell::new(Lazy::default());
    /// AETHERFONTFACELAZYLOAD (SR1253): armed by [`prefetch_font_urls`] around [`font_urls`].
    static PREFETCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// AETHERFONTFACELAZYLOAD (SR1253): `shape`'s cache miss. Cost: with no declared family, one RefCell borrow and one empty
/// check; else one map probe by family-list id (the list is read once per id), and only a run listing a declared family
/// pays the per-character set insert.
pub(super) fn lazy_used(sel: &super::FontSel, text: &str) {
    LAZY.with(|cell| {
        let mut g = cell.borrow_mut();
        let l = &mut *g;
        if l.declared.is_empty() {
            return;
        }
        let hit = match l.lists.get(&sel.family).copied() {
            Some(h) => h,
            None => {
                let h = super::family_list(sel.family).iter().any(|f| matches!(f, super::Family::Named(n) if l.declared.contains(&n.to_ascii_lowercase())));
                l.lists.insert(sel.family, h);
                h
            }
        };
        if !hit {
            return;
        }
        l.records += 1;
        let style = (sel.weight, sel.italic, sel.stretch);
        for f in super::family_list(sel.family) {
            let super::Family::Named(n) = f else { continue };
            let n = n.to_ascii_lowercase();
            if !l.declared.contains(&n) {
                continue;
            }
            let e = l.used.entry(n).or_default();
            let mut grew = !e.0.contains(&style);
            if grew {
                e.0.push(style);
            }
            for c in text.chars() {
                grew |= e.1.insert(c as u32);
            }
            l.grew |= grew;
        }
    });
}

/// AETHERFONTFACELAZYLOAD (SR1253): [`apply_rules`]' no-bytes branch: a source [`css_net_ask`] would take (http(s), not a
/// nested frame, not the loader's, not failed) is deferred to [`lazy_ask`] (true: the rule tries no other source).
fn lazy_defer(family: &str, weight: (f32, f32), slant: Slant, stretch: (f32, f32), urange: &[(u32, u32)], abs: &str) -> bool {
    if !(abs.starts_with("http://") || abs.starts_with("https://")) || CSS_NET_OFF.with(|o| o.get()) || !CSS_NET_KNOWN.with(|k| k.borrow().as_ref().is_some_and(|k| !k.contains(abs))) {
        return false;
    }
    let me = std::thread::current().id();
    if NET_ASKED.lock().unwrap().as_ref().is_some_and(|a| a.get(&(me, abs.to_string())) == Some(&false)) {
        return false;
    }
    let rule = LazyRule { family: family.to_ascii_lowercase(), weight, slant, stretch, urange: urange.to_vec(), abs: abs.to_string() };
    LAZY.with(|l| l.borrow_mut().pending.push(rule));
    true
}

/// AETHERFONTFACELAZYLOAD (SR1253): needed = some used style of its family picks THIS rule's descriptors by css-fonts-4 §5.2
/// (`match_style` over the family's declared sets, clamped as [`select_all`] does) and its range (empty = all) holds a
/// code point shaped in that family.
fn lazy_needed(r: &LazyRule, cands: &[LazyCand], used: &HashMap<String, (Vec<(u16, bool, u16)>, std::collections::HashSet<u32>)>) -> bool {
    let Some((styles, cps)) = used.get(&r.family) else { return false };
    let fam: Vec<&LazyCand> = cands.iter().filter(|c| c.0 == r.family).collect();
    let picks = styles.iter().any(|&(w, it, st)| {
        let want = Style { weight: w as f32, slant: if it { Slant::Italic } else { Slant::Normal }, stretch: st as f32 };
        let styles: Vec<Style> = fam.iter().map(|c| Style { weight: want.weight.clamp(c.1 .0, c.1 .1), slant: c.2, stretch: want.stretch.clamp(c.3 .0, c.3 .1) }).collect();
        match_style(&styles, want).is_some_and(|k| (fam[k].1, fam[k].2, fam[k].3) == (r.weight, r.slant, r.stretch))
    });
    picks && (r.urange.is_empty() || cps.iter().any(|&c| r.urange.iter().any(|&(lo, hi)| (lo..=hi).contains(&c))))
}

/// AETHERFONTFACELAZYLOAD (SR1253): a needed url not yet asked (behind [`CSS_NET_MAX`]): `ready` waits for it.
fn lazy_unasked(abs: &str) -> bool {
    let me = std::thread::current().id();
    !NET_ASKED.lock().unwrap().as_ref().is_some_and(|a| a.contains_key(&(me, abs.to_string()))) && !reg().lock().is_ok_and(|r| r.bytes.contains_key(abs))
}

/// AETHERFONTFACELAZYLOAD (SR1253): the end of [`apply_rules`]: this cascade's deferred rules that are needed go to
/// [`css_net_ask`]; the rest are kept as declared-not-needed for the tick's re-check. A family newly declared moves the
/// generation once, so text shaped before the rule existed re-misses and is recorded. Skipped (dropped) for the script
/// faces' `apply_rules(&[])` and a nested frame's cascade.
fn lazy_ask(loaded: &[WebFace], skip: bool) {
    let pending = LAZY.with(|l| std::mem::take(&mut l.borrow_mut().pending));
    if skip || CSS_NET_OFF.with(|o| o.get()) {
        return;
    }
    let cands: Vec<LazyCand> = loaded.iter().map(|w| (w.family.to_ascii_lowercase(), w.weight, w.slant, w.stretch)).chain(pending.iter().map(|p| (p.family.clone(), p.weight, p.slant, p.stretch))).collect();
    let declared: std::collections::HashSet<String> = cands.iter().map(|c| c.0.clone()).collect();
    let (need, idle): (Vec<LazyRule>, Vec<LazyRule>) = LAZY.with(|l| {
        let l = l.borrow();
        pending.into_iter().partition(|p| lazy_needed(p, &cands, &l.used))
    });
    for p in &need {
        css_net_ask(&p.abs);
    }
    let waiting = need.iter().any(|p| lazy_unasked(&p.abs));
    LAZY.with(|cell| {
        let mut g = cell.borrow_mut();
        let l = &mut *g;
        if declared.iter().any(|f| !l.declared.contains(f)) {
            GENERATION.fetch_add(1, Ordering::Relaxed);
        }
        if declared != l.declared {
            l.lists.clear();
            l.declared = declared;
        }
        l.hold |= !idle.is_empty() && (idle.len() != l.idle.len() || idle.iter().zip(&l.idle).any(|(a, b)| a.abs != b.abs));
        l.idle = idle;
        l.cands = cands;
        l.waiting = waiting;
    });
}

/// AETHERFONTFACELAZYLOAD (SR1253): the tick (first line of [`take_net_settled`]): only when the record grew or a cascade
/// changed the declared-not-needed set (two flag reads otherwise) does it re-check those rules, ask the ones now needed,
/// and let a held `ready` settle.
fn lazy_recheck() {
    let Some(need) = LAZY.with(|cell| {
        let mut g = cell.borrow_mut();
        let l = &mut *g;
        let due = (l.grew || l.hold) && !l.idle.is_empty();
        l.grew = false;
        l.hold = false;
        if !due {
            return None;
        }
        l.rechecks += 1;
        let (need, idle): (Vec<LazyRule>, Vec<LazyRule>) = std::mem::take(&mut l.idle).into_iter().partition(|p| lazy_needed(p, &l.cands, &l.used));
        l.idle = idle;
        Some(need)
    }) else {
        return;
    };
    for p in &need {
        css_net_ask(&p.abs);
    }
    let waiting = need.iter().any(|p| lazy_unasked(&p.abs));
    LAZY.with(|l| l.borrow_mut().waiting |= waiting);
    crate::js::window::fontfaceset_settle();
}

/// AETHERFONTFACELAZYLOAD (SR1253): `document.fonts.ready` holds while a needed face waits behind the cap, a cascade's new
/// declared-not-needed set awaits its post-layout re-check, or the record grew past one.
pub fn lazy_holds() -> bool {
    LAZY.with(|l| {
        let l = l.borrow();
        l.waiting || l.hold || (l.grew && !l.idle.is_empty())
    })
}

/// AETHERFONTFACELAZYLOAD (SR1253): (runs recorded, re-checks run) on this engine thread (the tests' counters).
pub fn lazy_counts() -> (u64, u64) {
    LAZY.with(|l| {
        let l = l.borrow();
        (l.records, l.rechecks)
    })
}

/// AETHERFONTFACELAZYLOAD (SR1253): with [`PREFETCH`] armed, a rule whose `unicode-range` parses and misses U+0000-00FF.
fn prefetch_skips(ff: &css_core::stylesheet::FontFace) -> bool {
    PREFETCH.with(|p| p.get())
        && ff.descriptor("unicode-range").is_some_and(|v| {
            let r = urange_of(v);
            !r.is_empty() && r.iter().all(|&(lo, _)| lo > 0xFF)
        })
}

/// AETHERFONTFACELAZYLOAD (SR1253): the page loader's font urls: [`font_urls`] without the rules [`prefetch_skips`] (no
/// layout exists yet: a range-less or Latin-covering face is prefetched, the other subsets wait for the lazy road).
pub fn prefetch_font_urls(css: &str, base: &str) -> Vec<String> {
    let was = PREFETCH.with(|p| p.replace(true));
    let out = font_urls(css, base);
    PREFETCH.with(|p| p.set(was));
    out
}

/// AETHERFONTFACELAZYLOAD (SR1253): a `unicode-range` descriptor's ranges (empty = all). css_core keeps a number as its value,
/// not its text (`tokenizer.rs` `consume_number` drops `repr`; `serialize::number` prints the value), so the serialized
/// descriptor never parsed: each item's source is rebuilt here from its tokens for `css_core::urange::parse_urange_list`.
/// A non-integer number (an exponent-shaped hex such as `+0E00`, its digits already gone) makes the whole range unknown, read
/// as all: never a missed face (AETHER-FONTFACE-URANGE-SOURCE BUILT by SR1260: such a number keeps its source, so the guard is unreachable for them).
pub fn urange_of(v: &[css_core::CV]) -> Vec<(u32, u32)> {
    use css_core::Token;
    let mut src = String::new();
    for cv in v {
        let css_core::CV::Token(t) = cv else { return Vec::new() };
        match t {
            Token::Ident(s) => src.push_str(s),
            Token::Delim(c) => src.push(*c),
            Token::Comma => src.push(','),
            Token::Whitespace => src.push(' '),
            Token::Number(n) | Token::Dimension(n, _) => {
                if let Some(t0) = &n.src { src.push_str(t0); if let Token::Dimension(_, u) = t { src.push_str(u); } continue; } // AETHERFONTFACEURANGESHAPING (SR1260): an exponent-shaped hex keeps its source text (css_core `Num::src`)
                if !n.is_integer {
                    return Vec::new();
                }
                if n.has_sign {
                    src.push(if n.value.is_sign_negative() { '-' } else { '+' });
                }
                src.push_str(&format!("{}", n.value.abs() as u64));
                if let Token::Dimension(_, u) = t {
                    src.push_str(u);
                }
            }
            _ => return Vec::new(),
        }
    }
    css_core::urange::parse_urange_list(&src).into_iter().flatten().collect()
}

#[cfg(test)]
mod lazy_load_tests {
    /// AETHERFONTFACELAZYLOAD (SR1253): `urange_of` over the shapes real font CSS uses, through css_core's own parse of an
    /// `@font-face`; the exponent-shaped `U+0E00-0E7F` / `U+1E00-1EFF` read as all (empty: their digits are lost at tokenizing).
    #[test]
    fn fontface_lazy_load_urange_of_kat() {
        let r = |v: &str| {
            let sheet = css_core::stylesheet::parse_stylesheet(&format!("@font-face {{ font-family: K; src: url(k.otf); unicode-range: {v}; }}"));
            let css_core::stylesheet::CssRule::FontFace(ff) = &sheet.rules[0] else { panic!("no @font-face") };
            super::urange_of(ff.descriptor("unicode-range").unwrap())
        };
        assert_eq!(r("U+0000-00FF"), vec![(0, 0xFF)]);
        assert_eq!(r("U+0131"), vec![(0x131, 0x131)]);
        assert_eq!(r("U+0152-0153"), vec![(0x152, 0x153)]);
        assert_eq!(r("U+2000-206F"), vec![(0x2000, 0x206F)]);
        assert_eq!(r("U+20AC"), vec![(0x20AC, 0x20AC)]);
        assert_eq!(r("U+0400-045F"), vec![(0x400, 0x45F)]);
        assert_eq!(r("U+1F00-1FFF"), vec![(0x1F00, 0x1FFF)]);
        assert_eq!(r("U+4??"), vec![(0x400, 0x4FF)]);
        assert_eq!(r("U+0000-00FF, U+0131, U+0152-0153, U+A720-A7FF"), vec![(0, 0xFF), (0x131, 0x131), (0x152, 0x153), (0xA720, 0xA7FF)]);
        assert_eq!(r("U+0E00-0E7F"), vec![(0xE00, 0xE7F)], "exponent-shaped: its source text is kept (SR1260)");
        assert_eq!(r("U+1E00-1EFF"), vec![(0x1E00, 0x1EFF)], "exponent-shaped: its source text is kept (SR1260)");
    }
}

// ---- AETHERFONTFACEURANGESHAPING (LEDGER SR1260): a web face is used only for the characters of its unicode-range (css-fonts-4 §4.5) at the one per-cluster fallback decision (named tail block) ----

thread_local! {
    /// AETHERFONTFACEURANGESHAPING (SR1260): face id -> its rule's unicode-range, for the faces [`select_all`] handed out in
    /// this generation; only non-empty ranges (a system or range-less face is never limited).
    static RANGED: std::cell::RefCell<(u64, HashMap<u32, Vec<(u32, u32)>>)> = std::cell::RefCell::new((0, HashMap::new()));
}

fn note_range(face: &Face, range: &[(u32, u32)]) {
    RANGED.with(|m| {
        let mut m = m.borrow_mut();
        if m.0 != generation() {
            *m = (generation(), HashMap::new());
        }
        if !range.is_empty() {
            m.1.insert(face.id, range.to_vec());
        }
    });
}

/// AETHERFONTFACEURANGESHAPING (SR1260): whether `face` may draw `c` (true unless its unicode-range excludes it).
pub fn face_allows(face: &Face, c: char) -> bool {
    RANGED.with(|m| {
        let m = m.borrow();
        m.0 != generation() || m.1.get(&face.id).is_none_or(|r| r.iter().any(|&(lo, hi)| (lo..=hi).contains(&(c as u32))))
    })
}

/// AETHERFONTFACEURANGESHAPING (SR1260): whether any face of a run is range-limited.
pub fn any_ranged(faces: &[&Face]) -> bool {
    RANGED.with(|m| {
        let m = m.borrow();
        m.0 == generation() && !m.1.is_empty() && faces.iter().any(|f| m.1.contains_key(&f.id))
    })
}

/// AETHERFONTFACEURANGESHAPING (SR1260): font_core's per-cluster fallback with each face limited to its unicode-range.
pub fn shape_ranged(faces: &[&Face], fonts: &[&Font], text: &str, opts: &font_core::shape::ShapeOptions, dir: font_core::bidi::Direction) -> Vec<(usize, font_core::GlyphPos)> {
    font_core::shape::shape_fallback_masked(fonts, text, opts, dir, &[], &|i, c| face_allows(faces[i], c))
}
