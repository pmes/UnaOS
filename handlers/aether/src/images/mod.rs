pub mod whose;
pub use whose::{bare, kept_as, leave, theirs};
use html_core::url;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub mod raster;
pub use raster::Raster;

// Decoded images for the current page, keyed by ABSOLUTE url.
// Thread-local like js::DOM_STATE — the engine, layout, and renderer all
// run on one thread; callers populate it via `set_page` before load.
thread_local! {
    static STORE: RefCell<PageImages> = RefCell::new(PageImages {
        base_url: String::new(),
        images: HashMap::new(),
    });
}

struct PageImages {
    base_url: String,
    images: HashMap<String, Rc<Raster>>,
}

/// Installs the current page's decoded images (see net::fetch_page).
pub fn set_page(base_url: &str, images: Vec<(String, Raster)>) {
    forget_failed(); forget_env_upgrades(); STORE.with(|s| {
        let mut s = s.borrow_mut();
        s.base_url = base_url.to_string();
        s.images = images.into_iter().filter(|(k, _)| leave(k).is_none()).map(|(k, v)| (k, Rc::new(v))).collect(); // SR2022: what came ahead was not asked for with CORS
    });
}

/// Resolves an `src` attribute against the page base and returns the
/// decoded image. Misses are ledgered (img-missing) — honest gaps.
pub fn get(src: &str) -> Option<Rc<Raster>> {
    // data: URIs decode synchronously (and cache) on first use.
    if let Some(rest) = src.strip_prefix("data:") {
        return STORE.with(|s| {
            if let Some(img) = s.borrow().images.get(src) {
                return Some(img.clone());
            }
            let decoded = decode_data_uri(rest)?;
            let rc = Rc::new(decoded);
            s.borrow_mut().images.insert(src.to_string(), rc.clone());
            Some(rc)
        });
    }
    STORE.with(|s| {
        let s = s.borrow();
        let abs = resolve(&s.base_url, src);
        match s.images.get(&abs) {
            Some(img) => Some(img.clone()),
            None => {
                crate::ledger::record_dom(&format!("img-missing:{}", &abs[..abs.len().min(48)]));
                None
            }
        }
    })
}

/// Decodes the payload of a data: URI (base64 raster, or SVG in base64 or
/// percent-encoded/plain form).
fn decode_data_uri(rest: &str) -> Option<Raster> {
    use base64::Engine as _;
    let (meta, payload) = rest.split_once(',')?;
    let bytes = if meta.contains("base64") {
        base64::engine::general_purpose::STANDARD.decode(payload.trim()).ok()?
    } else {
        // Plain/percent-encoded payload (common for inline SVG).
        percent_decode(payload).into_bytes()
    };
    let decoded = if meta.contains("svg") {
        decode_svg(&bytes)
    } else {
        decode_raster(&bytes)
    };
    if decoded.is_none() {
        crate::ledger::record_dom("img-data-uri-decode-failed");
    }
    decoded
}

/// Decodes raster image bytes to straight RGBA, by UnaOS's own decoders alone (AETHER-IMAGE-OUT SR1701).
///
/// PNG (an APNG: its first composited frame), JPEG, GIF (first frame), BMP, QOI and WebP — lossless, lossy (VP8 + ALPH)
/// through VP8CORE (SR40), and animated (its first composited frame, ANIMWEBP SR44) — by `pixel_core`, the code the
/// kernel's Facet runs too, with the EXIF orientation applied, as a browser applies it (`image-orientation: from-image`),
/// and the embedded profile (PDFICC SR358); icons and cursors by `still_core` (SR1700); AVIF by gneiss_pal's `decode_heif`.
/// A camera RAW shows as pixel_core shows one. What they refuse is a miss; a TIFF without a picture inside is one, and
/// Chromium shows none at all.
pub fn decode_raster(bytes: &[u8]) -> Option<Raster> {
    use gneiss_pal::dsp::image::{Error, Format, decode, sniff};
    match decode(bytes) {
        Ok(mut img) => {
            img.apply_orientation();
            icc_to_srgb(&mut img);
            return Raster::from_raw(img.width, img.height, img.rgba);
        }
        Err(e) => match sniff(bytes) {
            // AETHER-ICO (SR1700): a JPEG that ends early shows what came of it, as browsers do: once more, with the end
            // marker it lacks.
            Some(Format::Jpeg) if e == Error::Truncated && !bytes.ends_with(&[0xFF, 0xD9]) => return cut_jpeg(bytes),
            Some(Format::WebP) => {
                crate::ledger::record_dom(&format!("img-webp-refused:{e}"));
                return None;
            }
            Some(_) => return None,
            None => {}
        },
    }
    if still_core::ico::is_ico(bytes) {
        return match still_core::ico::decode(bytes) {
            Ok(img) => Raster::from_raw(img.width, img.height, img.rgba),
            Err(e) => {
                crate::ledger::record_dom(&format!("img-ico-refused:{e}"));
                None
            }
        };
    }
    // AETHERMEDIA (SR107): AVIF through UnaOS's own decoders — never the image crate. HEIFONE-RETIRE (SR318): gneiss_pal's
    // `decode_heif` (demux_core's HEIF reader + av1_core), so grids and `clap` / `irot` now decode in the browser too.
    if is_avif(bytes) {
        return match gneiss_pal::dsp::image::decode_heif(bytes) {
            Ok(mut img) => {
                icc_to_srgb(&mut img); // HEIF-ICC (SR1699)
                Raster::from_raw(img.width, img.height, img.rgba)
            }
            Err(e) => {
                crate::ledger::record_dom(&format!("img-avif-refused:{e:?}"));
                None
            }
        };
    }
    None
}

/// An ISOBMFF file whose `ftyp` major or compatible brands name AVIF (`avif`, `avis`).
pub fn is_avif(bytes: &[u8]) -> bool {
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let end = size.clamp(16, bytes.len());
    let brand = |b: &[u8]| b == b"avif" || b == b"avis";
    brand(&bytes[8..12]) || bytes[16..end].chunks_exact(4).any(brand)
}

/// Minimal %XX decoder for data: URI payloads ('+' left as-is per RFC 2397).
fn percent_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(byte) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Rasterizes SVG bytes at the document's intrinsic size (capped) into a
/// straight-alpha RGBA image.
///
/// Behind the `svg` feature (resvg); without it every SVG is a miss, ledgered by the caller.
#[cfg(not(feature = "svg"))]
pub fn decode_svg(_bytes: &[u8]) -> Option<Raster> {
    None
}

/// Rasterizes SVG bytes (see the `svg`-less twin above).
#[cfg(feature = "svg")]
pub fn decode_svg(bytes: &[u8]) -> Option<Raster> {
    let tree = resvg::usvg::Tree::from_data(bytes, &svg_options(bytes)).ok()?; // AETHERSVGINLINEPAINT (SR1287): with the host fonts when the svg has <text>
    let size = tree.size();
    // Cap the raster so a viewBox-huge svg cannot allocate wildly; the
    // renderer scales at paint time anyway.
    let scale = (1024.0 / size.width().max(size.height())).min(1.0);
    let w = (size.width() * scale).ceil().max(1.0) as u32;
    let h = (size.height() * scale).ceil().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia pixels are premultiplied; the blitters expect straight alpha.
    let mut data = pixmap.take();
    for px in data.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = (px[0] as u32 * 255 / a).min(255) as u8;
            px[1] = (px[1] as u32 * 255 / a).min(255) as u8;
            px[2] = (px[2] as u32 * 255 / a).min(255) as u8;
        }
    }
    Raster::from_raw(w, h, data)
}

/// The token callers pass for "the engine's selection viewport": `img_source_density` reads it as the cascade's
/// viewport ([`selection_environment`], AETHERIMGDENSITYDPR SR1242); the fetch side (`net::fetch_page`, the engine's thread)
/// and the paint side read the same environment, and a never-fetched pick keeps a stored sibling (`select_kept`).
pub const SELECTION_VIEWPORT: (f32, f32) = (800.0, 600.0);

/// One image candidate of a `srcset` (HTML §4.8.4.3.10): a url and its descriptor.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub url: String,
    /// `<n>w`
    pub width: Option<f32>,
    /// `<n>x` (1 when neither descriptor is given)
    pub density: Option<f32>,
}

/// HTML §4.8.4.3.10 "parse a srcset attribute": urls may contain commas (only a TRAILING comma
/// ends a url), descriptors are split on whitespace outside parentheses, and a candidate with an
/// invalid or duplicated descriptor is dropped.
pub fn parse_srcset(input: &str) -> Vec<Candidate> {
    let b: Vec<char> = input.chars().collect();
    let ws = |c: char| matches!(c, ' ' | '\t' | '\n' | '\x0c' | '\r');
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        // splitting loop: skip whitespace and commas
        while i < b.len() && (ws(b[i]) || b[i] == ',') {
            i += 1;
        }
        if i >= b.len() {
            return out;
        }
        let start = i;
        while i < b.len() && !ws(b[i]) {
            i += 1;
        }
        let mut url: String = b[start..i].iter().collect();
        let mut descriptors: Vec<String> = Vec::new();
        if url.ends_with(',') {
            // trailing commas end the url; no descriptors
            while url.ends_with(',') {
                url.pop();
            }
        } else {
            // the descriptor tokenizer
            while i < b.len() && ws(b[i]) {
                i += 1;
            }
            let mut cur = String::new();
            let mut in_parens = false;
            while i < b.len() {
                let c = b[i];
                i += 1;
                if in_parens {
                    cur.push(c);
                    if c == ')' {
                        in_parens = false;
                    }
                    continue;
                }
                if ws(c) {
                    if !cur.is_empty() {
                        descriptors.push(std::mem::take(&mut cur));
                    }
                } else if c == ',' {
                    break;
                } else {
                    if c == '(' {
                        in_parens = true;
                    }
                    cur.push(c);
                }
            }
            if !cur.is_empty() {
                descriptors.push(cur);
            }
        }
        if url.is_empty() {
            continue;
        }
        // descriptor parser
        let (mut width, mut density, mut height, mut error) = (None::<f32>, None::<f32>, None::<f32>, false);
        for d in &descriptors {
            let (num, unit) = d.split_at(d.len() - d.chars().last().map(char::len_utf8).unwrap_or(0));
            match unit {
                "w" if width.is_none() && density.is_none() => match num.parse::<u32>() {
                    Ok(n) if n > 0 && !num.starts_with('+') => width = Some(n as f32),
                    _ => error = true,
                },
                "x" if width.is_none() && density.is_none() && height.is_none() => match num.parse::<f32>() {
                    Ok(n) if n >= 0.0 && n.is_finite() && !num.starts_with('+') => density = Some(n),
                    _ => error = true,
                },
                "h" if height.is_none() && density.is_none() => match num.parse::<u32>() {
                    Ok(n) if n > 0 => height = Some(n as f32),
                    _ => error = true,
                },
                _ => error = true,
            }
        }
        if height.is_some() && width.is_none() {
            error = true;
        }
        if !error {
            if width.is_none() && density.is_none() {
                density = Some(1.0);
            }
            out.push(Candidate { url, width, density });
        }
    }
}

/// HTML §4.8.4.3.11 "parse a sizes attribute" → the source size in CSS px against the viewport
/// `vp` (width, height): the first entry whose media condition matches (or that has none), its
/// length in px / vw / vh / em / rem (16 px) / vmin / vmax; `100vw` when nothing applies.
pub fn source_size(sizes: Option<&str>, vp: (f32, f32)) -> f32 {
    let default = vp.0;
    let Some(sizes) = sizes else { return default };
    let length = |t: &str| -> Option<f32> {
        let t = t.trim().to_ascii_lowercase();
        let unit_at = t.find(|c: char| c.is_ascii_alphabetic())?;
        let (n, u) = t.split_at(unit_at);
        let n: f32 = n.trim().parse().ok()?;
        if n < 0.0 {
            return None;
        }
        Some(match u {
            "px" => n,
            "vw" => n * vp.0 / 100.0,
            "vh" => n * vp.1 / 100.0,
            "vmin" => n * vp.0.min(vp.1) / 100.0,
            "vmax" => n * vp.0.max(vp.1) / 100.0,
            "em" | "rem" => n * 16.0,
            _ => return None,
        })
    };
    for entry in sizes.split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        // the size is the last component value; what comes before it is the media condition
        let (cond, size) = match entry.rfind(|c: char| c.is_whitespace() || c == ')') {
            Some(at) => {
                let (c, sz) = entry.split_at(at + 1);
                (c.trim(), sz.trim())
            }
            None => ("", entry),
        };
        let Some(px) = length(size).or_else(|| (size == "0").then_some(0.0)) else { continue };
        if cond.is_empty() || media_condition_matches(cond, vp) {
            return px;
        }
    }
    default
}

/// A `media` attribute / `sizes` condition against the viewport (the cascade's environment).
fn media_condition_matches(q: &str, vp: (f32, f32)) -> bool {
    let env = crate::css::media_environment(vp.0, vp.1);
    let cvs = css_core::parser::parse_component_values(q);
    css_core::media::parse_media_query_list(&cvs).matches(&env)
}

/// HTML §4.8.4.3.6 "select an image source" over `candidates` for device pixel ratio `dpr`: width
/// descriptors become densities against `source_size`; the smallest density at or above the
/// ratio wins, else the densest below it. Ties keep the earlier candidate.
pub fn select_candidate(candidates: &[Candidate], source_size: f32, dpr: f32) -> Option<String> {
    select_candidate_density(candidates, source_size, dpr).map(|(u, _)| u) // AETHERIMGDENSITYCORRECTED (SR1229): the loop is select_candidate_density (file tail)
}

/// Picks the srcset candidate for the engine's viewport and ratio, `sizes` absent (`100vw`):
/// a width descriptor counts as `w / <viewport width>` x. The smallest candidate that covers the viewport
/// wins, else the largest available. Deterministic — the fetch side and the paint side both call
/// this, so the store key always matches.
pub fn pick_srcset(srcset: &str) -> Option<String> {
    let (vp, dpr) = selection_environment(); select_candidate(&parse_srcset(srcset), source_size(None, vp), dpr) // AETHERIMGDENSITYDPR (SR1242): the engine's viewport and device pixel ratio
}

/// The source set of one `<img>` or `<source>`: its `srcset` candidates, plus (for an `<img>`) its
/// `src` as a 1x candidate when the set has neither a 1x nor a width candidate (HTML §4.8.4.3.6).
fn source_set(srcset: Option<&str>, src: Option<&str>) -> Vec<Candidate> {
    let mut set = srcset.map(parse_srcset).unwrap_or_default();
    if let Some(src) = src.filter(|s| !s.trim().is_empty()) {
        let has_1x = set.iter().any(|c| c.density == Some(1.0));
        let has_w = set.iter().any(|c| c.width.is_some());
        if !has_1x && !has_w {
            set.push(Candidate { url: src.trim().to_string(), width: None, density: Some(1.0) });
        }
    }
    set
}

/// The effective source of an <img> from its own attributes: `srcset` (with `sizes`) and `src`,
/// selected for the engine's viewport and device pixel ratio ([`selection_environment`]).
pub fn effective_img_src(attrs: &crate::dom::Attributes) -> Option<String> {
    let set = source_set(attrs.get("srcset"), attrs.get("src"));
    if set.is_empty() {
        return None;
    }
    let size = source_size(attrs.get("sizes"), selection_environment().0); // AETHERIMGDENSITYDPR (SR1242): the engine's viewport
    select_candidate(&set, size, selection_environment().1) // AETHERIMGDENSITYDPR (SR1242): the engine's device pixel ratio
}

/// Image MIME types `decode_raster` / `decode_svg` take, for a `<picture>`'s `<source type>`:
/// pixel_core's formats (PNG, JPEG, GIF, BMP, QOI, WebP), still_core's ICO, SVG when the `svg` feature rasterises it, and AVIF through gneiss_pal's `decode_heif`.
pub fn can_decode_type(mime: &str) -> bool {
    let base = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match base.as_str() {
        "image/png" | "image/apng" | "image/jpeg" | "image/jpg" | "image/pjpeg" | "image/gif" | "image/bmp" | "image/x-bmp"
        | "image/webp" | "image/qoi" => true,
        "image/x-icon" | "image/vnd.microsoft.icon" => true, // still_core (SR1700); a TIFF is not shown, as in Chromium
        "image/svg+xml" => cfg!(feature = "svg"),
        "image/avif" => true,
        _ => false,
    }
}

/// The source of an `<img>` element node with its `<picture>` parent honoured (HTML §4.8.4.3.6
/// "update the source set"): the first `<source>` child of the picture BEFORE the img whose
/// `srcset` is non-empty, whose `media` matches the viewport and whose `type` (when given) is
/// decodable supplies the set (with its own `sizes`); else the img's own attributes do.
pub fn img_source(img: &crate::dom::NodeRef, vp: (f32, f32)) -> Option<String> {
    img_source_density(img, vp).map(|(u, _)| u) // AETHERIMGDENSITYCORRECTED (SR1229): the walk is img_source_density (file tail)
}

/// `loading=lazy` on an `<img>` (HTML §2.5.7 lazy loading attribute). The fetch side defers such an
/// image until its box nears the viewport; [`lazy_should_load`] is the "near" test.
pub fn is_lazy(attrs: &crate::dom::Attributes) -> bool {
    attrs.get("loading").is_some_and(|v| v.trim().eq_ignore_ascii_case("lazy"))
}

/// The lazy-load intersection test: a box (document y, height) loads once it is within the
/// viewport extended by Chromium's 1250 px margin (its threshold on a fast connection).
pub fn lazy_should_load(box_y: f32, box_h: f32, scroll_y: f32, viewport_h: f32) -> bool {
    const MARGIN: f32 = 1250.0;
    box_y + box_h >= scroll_y - MARGIN && box_y <= scroll_y + viewport_h + MARGIN
}

// ------------------------------------------------------------------ loading=lazy (AETHERMEDIA SR107)

/// Lazy images asked for (absolute urls) and the ones decoded off-thread, waiting for the engine.
static LAZY_ASKED: std::sync::Mutex<Option<std::collections::HashSet<(std::thread::ThreadId, String)>>> = std::sync::Mutex::new(None); // AETHERIMGCOMPLETEPENDING (SR1220): keyed by the asking engine thread
static LAZY_DONE: std::sync::Mutex<Vec<(std::thread::ThreadId, String, Option<Raster>)>> = std::sync::Mutex::new(Vec::new()); // AETHERIMGCOMPLETEPENDING (SR1220): tagged with the asking thread; AETHERIMGLOADEVENT (SR1217): None = refused, failed or undecodable

/// True when `abs` is decoded in the current page's store.
pub fn has(abs: &str) -> bool {
    STORE.with(|s| s.borrow().images.contains_key(abs))
}

/// Fetch and decode one lazy image off the engine thread (once per url while in flight); the result
/// lands in the page store at the engine's next [`take_lazy_loaded`]. A refused, failed or
/// undecodable image is ledgered.
pub fn request_lazy(abs: &str) {
    let Some(url) = crate::security::subresource_url(abs, "image") else { LAZY_DONE.lock().unwrap().push((std::thread::current().id(), abs.to_string(), None)); return }; // AETHERIMGLOADEVENT (SR1217): a refused image settles as an error, no network
    {
        let mut asked = LAZY_ASKED.lock().unwrap();
        if !asked.get_or_insert_with(Default::default).insert((std::thread::current().id(), abs.to_string())) {
            return;
        }
    }
    let key = abs.to_string(); let asked = key.clone(); let ctx = crate::security::RequestContext::for_subresource("image", true); let me = std::thread::current().id(); let blob = url.starts_with("blob:").then(|| blob_bytes(&url)); // AETHERCONTENTEDITABLEBLOB (SR1271): a blob: url's bytes come from the store (this realm's origin), decoded on the same off-thread road
    let asking = leave(abs).map(|credentials| crate::api::asking::Asking::new(&url, "image", credentials)); // SR2022
    std::thread::Builder::new()
        .name("aether-lazy-img".into())
        .spawn(move || {
            use std::io::Read;
            let fetched = if let Some(b) = blob { b } else if let Some(a) = asking { a.get(&url, None).and_then(|r| if (200..300).contains(&r.status) { Ok(r.body) } else { Err(format!("HTTP {}", r.status)) }) } else { (|| -> Result<Vec<u8>, String> {
                let client = crate::net::blocking_client_builder(ctx).build().map_err(|e| e.to_string())?;
                let mut resp = client.get(&url).send().map_err(|e| e.to_string())?;
                whose::came_from(&asked, &resp.url().to_string());
                let status = resp.status().as_u16();
                if !(200..300).contains(&status) {
                    return Err(format!("HTTP {status}"));
                }
                let mut body = Vec::new();
                resp.read_to_end(&mut body).map_err(|e| e.to_string())?;
                Ok(body)
            })() };
            match fetched {
                Ok(bytes) => match decode_raster(&bytes).or_else(|| decode_svg(&bytes)) {
                    Some(img) => LAZY_DONE.lock().unwrap().push((me, key, Some(img))),
                    None => { crate::ledger::record_dom(&format!("img-lazy-decode-failed:{}", &key[..key.len().min(48)])); LAZY_DONE.lock().unwrap().push((me, key, None)) }
                },
                Err(e) => { crate::ledger::record_dom(&format!("img-lazy-fetch-failed:{}: {e}", &key[..key.len().min(48)])); LAZY_DONE.lock().unwrap().push((me, key, None)) }
            }
        })
        .ok();
}

/// Install the lazy images decoded since the last call into this page's store; returns how many
/// (the engine relayouts when any arrived).
pub fn take_lazy_loaded() -> usize {
    let done: Vec<(String, Option<Raster>)> = take_own_lazy_done(); // AETHERIMGCOMPLETEPENDING (SR1220): this engine thread's settles only
    let n = done.len();
    if n > 0 { let mut settled = Vec::new(); if let Some(a) = LAZY_ASKED.lock().unwrap().as_mut() { for (k, _) in &done { a.remove(&(std::thread::current().id(), k.clone())); } } // AETHERIMGCOMPLETEPENDING (SR1220): ASKED is the in-flight set, a settled url may be asked again; AETHERIMGLOADEVENT (SR1217): each settled url, for its imgs' load / error
        STORE.with(|s| {
            let mut s = s.borrow_mut();
            for (k, img) in done {
                let ok = img.is_some(); if let Some(img) = img { s.images.insert(k.clone(), Rc::new(img)); } settled.push((k, ok));
            }
        });
        for (k, ok) in settled { lazy_settled(&k, ok); crate::js::html::img_fetch_settled(&k, ok); env_upgrade_settled(&k, ok); } // AETHERIMGENVIRONMENTCHANGE (SR1246): a stored upgrade leaves the record
    }
    n
}

/// The current page's base url (set by set_page).
pub fn page_base() -> String {
    STORE.with(|s| s.borrow().base_url.clone())
}

/// Resolves a possibly-relative URL against a base. SR2017: what the parser cannot read, alone or against `base`, is no address: the
/// empty one, and never the page's text back (a page at a `data:` address is a base for nothing).
pub fn resolve(base: &str, src: &str) -> String {
    let whole = url::Url::parse(src);
    if src.starts_with("data:") || whole.is_ok() && (src.starts_with("http://") || src.starts_with("https://")) {
        return src.to_string();
    }
    url::Url::parse(base).and_then(|b| b.join(src)).or(whole).map(|u| u.to_string()).unwrap_or_default()
}

/// AETHER-ICO (SR1700): a JPEG that ended early, asked once more with the end marker it lacks. JPEG-CUT-TABLE (SR1747): cut inside a
/// table between two scans it is refused still; then once, and only once, without that table, if a scan came before it.
fn cut_jpeg(bytes: &[u8]) -> Option<Raster> {
    let ended = |b: &[u8]| decode_raster(&[b, &[0xFF, 0xD9]].concat());
    ended(bytes).or_else(|| {
        let marker = |m: std::ops::RangeInclusive<u8>| move |w: &[u8]| w[0] == 0xFF && m.contains(&w[1]);
        let last = bytes.windows(2).rposition(marker(0xC0..=0xFE)).filter(|&i| !(0xD0..=0xD9).contains(&bytes[i + 1]))?;
        bytes[..last].windows(2).any(marker(0xDA..=0xDA)).then(|| ended(&bytes[..last]))?
    })
}

/// AETHER-ICO (SR1700): a JPEG whose end has not come shows the part that has. Five files (tests/data/cutjpeg), cut to six
/// tenths, to nine and by the end marker alone: how many pixels in a hundred are the whole picture's within 6.
#[cfg(test)]
mod cut_jpeg_tests {
    #[test]
    fn a_jpeg_cut_short_shows_what_came() {
        let mut got = Vec::new();
        for name in ["baseline", "progressive", "cmyk", "photo-o5", "photo-o6"] {
            let b = std::fs::read(format!("{}/tests/data/cutjpeg/{name}.jpg", env!("CARGO_MANIFEST_DIR"))).unwrap();
            let whole = super::decode_raster(&b).unwrap();
            let part = |n: usize| {
                let p = super::decode_raster(&b[..n])?;
                assert_eq!(p.dimensions(), whole.dimensions());
                let same = p.as_raw().chunks(4).zip(whole.as_raw().chunks(4)).filter(|(a, b)| a.iter().zip(*b).all(|(x, y)| x.abs_diff(*y) < 6)).count();
                Some(same * 100 / (whole.as_raw().len() / 4))
            };
            got.push((name, [6, 9].map(|t| part(b.len() * t / 10)), part(b.len() - 2)));
            // Before its first line of picture there is nothing to show, and once more is all that is tried.
            assert_eq!(part(40), None);
        }
        let want = [("baseline", [55, 92]), ("progressive", [50, 93]), ("cmyk", [52, 92]), ("photo-o5", [25, 79]), ("photo-o6", [25, 79])];
        assert_eq!(got, want.map(|(n, p)| (n, p.map(Some), Some(100))));
    }

    /// JPEG-CUT-TABLE (SR1747): once its first scan has begun, a file cut anywhere between two scans shows the ones before; in the
    /// file's head there is nothing to show and a cut table stays refused.
    #[test]
    fn a_jpeg_cut_inside_a_table_shows_the_scans_before() {
        let b = std::fs::read(format!("{}/tests/data/cutjpeg/progressive.jpg", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let ended = |n: usize| super::decode_raster(&[&b[..n], &[0xFF, 0xD9]].concat()).is_some();
        let (mut at, mut end, mut between, mut rescued) = (2, 0, 0, 0);
        while b[at + 1] != 0xD9 {
            let next = at + 2 + u16::from_be_bytes([b[at + 2], b[at + 3]]) as usize;
            if b[at + 1] != 0xDA {
                at = next;
                continue;
            }
            for n in (end..next).filter(|_| end > 0) {
                assert!(super::decode_raster(&b[..n]).is_some(), "cut at {n}");
                between += 1;
                rescued += !ended(n) as u32;
            }
            at = (next..).find(|&k| b[k] == 0xFF && b[k + 1] != 0).unwrap();
            end = at;
        }
        assert_eq!((between, rescued), (429, 379));
        for n in [150, 190, 220] {
            assert!(super::decode_raster(&b[..n]).is_none());
        }
    }
}

/// HEIFONE-RETIRE (SR318): `<img>` AVIF decodes through gneiss_pal's `decode_heif`, byte-identical to the retired
/// `av1_core::image::decode_avif` on gneiss_pal's AVIF KAT files (FNV-1a 64 of that path's RGBA, pinned before HEIFONE),
/// and a grid primary — refused by the old path — now composites.
#[cfg(test)]
mod avif_kat_tests {
    use gneiss_pal::dsp::image::avif_kat::{grid_2x2_avif, pixi_avif, white_avif};

    fn fnv(b: &[u8]) -> u64 {
        b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3))
    }

    #[test]
    fn avif_img_decodes_as_before_and_grids_now_decode() {
        for (f, w, h, pin) in [(white_avif(), 1, 1, 0x2fa3_2458_7145_aacbu64), (pixi_avif(), 4, 4, 0x0aca_7e31_0b81_f28e)] {
            assert!(super::is_avif(&f));
            let img = super::decode_raster(&f).expect("AVIF decodes");
            assert_eq!((img.width(), img.height(), fnv(img.as_raw())), (w, h, pin));
        }
        let g = super::decode_raster(&grid_2x2_avif()).expect("an AVIF grid decodes");
        assert_eq!((g.width(), g.height()), (7, 6));
    }

    /// HEIF-ICC (SR1699): an AVIF with a profile is shown in sRGB, as a tagged PNG is.
    #[test]
    fn avif_with_a_profile_is_converted() {
        let icc = icc_core::kat::adobe_rgb_v2();
        let mut want = super::decode_raster(&pixi_avif()).unwrap().into_raw();
        let got = super::decode_raster(&gneiss_pal::dsp::image::avif_kat::tagged_avif(&icc)).unwrap().into_raw();
        assert!(got != want);
        icc_core::apply_icc_to_srgb(&icc, &mut want).unwrap();
        assert_eq!(got, want);
    }
}

/// PDFICC (SR358): a tagged raster converts to sRGB as browsers convert it (no CSS `color-profile`: owed) — the decoded
/// first frame through icc_core's ONE entry; an sRGB profile changes nothing, and a refused one is ledgered and the
/// pixels kept as decoded.
fn icc_to_srgb(img: &mut gneiss_pal::dsp::image::Image) {
    if let Some(p) = img.icc.take() {
        if let Err(e) = icc_core::apply_icc_to_srgb(&p, &mut img.rgba) {
            crate::ledger::record_dom(&format!("img-icc-refused:{e}"));
        }
    }
}

// ---- AETHERIMGCOMPLETEPENDING (LEDGER SR1220): the off-thread road's in-flight test, an img's `complete` (named tail block) ----

/// AETHERIMGCOMPLETEPENDING (SR1220): `abs` is asked of the off-thread road and not yet settled ([`take_lazy_loaded`] removes
/// each settled url from `LAZY_ASKED`, so a failed url is asked afresh; a stored one is served from the store, never refetched).
pub fn pending(abs: &str) -> bool {
    LAZY_ASKED.lock().unwrap().as_ref().is_some_and(|a| a.contains(&(std::thread::current().id(), abs.to_string())))
}

/// AETHERIMGCOMPLETEPENDING (SR1220): AETHER-IMG-ROAD-THREAD: the settled entries this engine thread asked for (the store
/// and the page are per thread), the rest left queued for their own thread's next [`take_lazy_loaded`].
fn take_own_lazy_done() -> Vec<(String, Option<Raster>)> {
    let me = std::thread::current().id();
    let mut q = LAZY_DONE.lock().unwrap();
    let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *q).into_iter().partition(|e| e.0 == me);
    *q = rest;
    mine.into_iter().map(|(_, k, img)| (k, img)).collect()
}

// ---- AETHERIMGLAZYBROKEN (LEDGER SR1228): one settled-failed record per (thread, url) beside LAZY_ASKED (named tail block) ----

/// AETHERIMGLAZYBROKEN (SR1228): the urls whose off-thread fetch SETTLED failed (refused, fetch error, undecodable), keyed
/// as `LAZY_ASKED` is (the asking engine thread, the absolute url). Written at the one settle ([`take_lazy_loaded`]),
/// cleared by a new request decided on the SR1220 road ([`unfail`], `js::html::img_update_data`) and by this thread's next
/// page ([`set_page`]). Locked alone: never held with `LAZY_ASKED`, `LAZY_DONE` or the store.
static LAZY_FAILED: std::sync::Mutex<Option<std::collections::HashSet<(std::thread::ThreadId, String)>>> = std::sync::Mutex::new(None);

/// AETHERIMGLAZYBROKEN (SR1228): `abs` settled failed for this engine thread and no new request was decided since: the lazy
/// pass does not ask it again, a `loading=lazy` img on it is complete (broken) and layout reads it Failed (alt text).
pub fn failed(abs: &str) -> bool {
    LAZY_FAILED.lock().unwrap().as_ref().is_some_and(|f| f.contains(&(std::thread::current().id(), abs.to_string())))
}

/// AETHERIMGLAZYBROKEN (SR1228): a src / srcset / picture mutation decided a new request for `abs`: drop this thread's
/// settled-failed record, so the lazy pass asks it again.
pub fn unfail(abs: &str) {
    if let Some(f) = LAZY_FAILED.lock().unwrap().as_mut() {
        f.remove(&(std::thread::current().id(), abs.to_string()));
    }
}

/// AETHERIMGLAZYBROKEN (SR1228): the road settled `abs` on this thread: a failure is recorded, a success clears the record.
fn lazy_settled(abs: &str, ok: bool) {
    let key = (std::thread::current().id(), abs.to_string());
    let mut f = LAZY_FAILED.lock().unwrap();
    if ok {
        if let Some(f) = f.as_mut() {
            f.remove(&key);
        }
    } else {
        f.get_or_insert_with(Default::default).insert(key);
    }
}

/// AETHERIMGLAZYBROKEN (SR1228): a new page on this engine thread: drop ONLY this thread's records (another engine thread's
/// page keeps its own).
fn forget_failed() {
    let me = std::thread::current().id();
    if let Some(f) = LAZY_FAILED.lock().unwrap().as_mut() {
        f.retain(|(t, _)| *t != me);
    }
}

// ---- AETHERIMGDENSITYCORRECTED (LEDGER SR1229): the selected candidate's density reaches layout and naturalWidth (named tail block) ----

/// AETHERIMGDENSITYCORRECTED (SR1229): [`select_candidate`]'s ONE selection, answering the chosen url WITH its pixel density
/// (a width descriptor's `w / source_size`, an x descriptor's `x`, else 1): HTML §4.8.4.3.6 keeps it as the "current pixel
/// density" the natural size is corrected by.
pub fn select_candidate_density(candidates: &[Candidate], source_size: f32, dpr: f32) -> Option<(String, f32)> {
    let mut best: Option<(f32, &str)> = None;
    for c in candidates {
        let d = match (c.width, c.density) {
            (Some(w), _) => w / source_size.max(1.0),
            (None, Some(x)) => x,
            (None, None) => 1.0,
        };
        let better = match best {
            None => true,
            Some((bd, _)) => match (bd >= dpr, d >= dpr) {
                (true, true) => d < bd,
                (false, true) => true,
                (true, false) => false,
                (false, false) => d > bd,
            },
        };
        if better {
            best = Some((d, &c.url));
        }
    }
    best.map(|(d, u)| (u.to_string(), d))
}

/// AETHERIMGDENSITYCORRECTED (SR1229): [`img_source`]'s ONE selection (the `<picture>` walk, then the img's own set), answering
/// the selected url with its pixel density.
pub fn img_source_density(img: &crate::dom::NodeRef, vp: (f32, f32)) -> Option<(String, f32)> {
    let co = img.as_element()?.attributes.borrow().get("crossorigin").map(str::to_string);
    img_selection(img, vp).map(|(u, d)| (kept_as(&u, co.as_deref()), d)) // SR2022
}

/// The selection itself, by address alone.
fn img_selection(img: &crate::dom::NodeRef, vp: (f32, f32)) -> Option<(String, f32)> {
    let el = img.as_element()?; let (vp, dpr) = selection_vp(vp); // AETHERIMGDENSITYDPR (SR1242): the SELECTION_VIEWPORT token reads the engine's viewport; the engine's ratio
    if let Some(parent) = img.parent() {
        if parent.as_element().is_some_and(|p| p.name.local.as_ref() == "picture") {
            for child in parent.children() {
                if &child == img {
                    break;
                }
                let Some(c) = child.as_element() else { continue };
                if c.name.local.as_ref() != "source" {
                    continue;
                }
                let a = c.attributes.borrow();
                let Some(srcset) = a.get("srcset").filter(|s| !s.trim().is_empty()) else { continue };
                if let Some(m) = a.get("media").filter(|m| !m.trim().is_empty()) {
                    if !media_condition_matches(m, vp) {
                        continue;
                    }
                }
                if let Some(t) = a.get("type").filter(|t| !t.trim().is_empty()) {
                    if !can_decode_type(t) {
                        continue;
                    }
                }
                let set = source_set(Some(srcset), None);
                if set.is_empty() {
                    continue;
                }
                return select_kept(&set, source_size(a.get("sizes"), vp), dpr); // AETHERIMGDENSITYDPR (SR1242): the engine's ratio; a never-fetched pick keeps a stored sibling
            }
        }
    }
    let a = el.attributes.borrow();
    let set = source_set(a.get("srcset"), a.get("src"));
    if set.is_empty() {
        return None;
    }
    select_kept(&set, source_size(a.get("sizes"), vp), dpr) // AETHERIMGDENSITYDPR (SR1242): the engine's ratio; a never-fetched pick keeps a stored sibling
}

/// AETHERIMGDENSITYCORRECTED (SR1229): the density-corrected intrinsic size of an `<img>` (HTML §4.8.4.3.6): the selected
/// source's decoded size divided by its pixel density (a `2x` 6x4 bitmap is 3x2 CSS px); a density that is not a positive
/// finite number reads as 1. Keyed by the raw selected url, as layout's store read always was.
pub fn img_density_size(img: &crate::dom::NodeRef, vp: (f32, f32)) -> Option<(f32, f32)> {
    let (src, d) = img_source_density(img, vp)?;
    let d = if d.is_finite() && d > 0.0 { d } else { 1.0 };
    get(&src).map(|i| (i.width() as f32 / d, i.height() as f32 / d))
}

// ---- AETHERIMGDENSITYDPR (LEDGER SR1242): source selection reads the engine's viewport and device pixel ratio (named tail block) ----

/// AETHERIMGDENSITYDPR (SR1242): THE one accessor of the selection environment: the viewport the cascade resolves `vw` / `vh`
/// and `@media` against (`css::parse_cx`, recorded at every layout) and the ratio `devicePixelRatio` reports (the tab's zoom,
/// `js::window::device_pixel_ratio`); a ratio that is not a positive finite number reads 1. No js::scope: both are the
/// engine thread's cells.
pub fn selection_environment() -> ((f32, f32), f32) {
    let dpr = crate::js::window::device_pixel_ratio() as f32;
    (crate::css::parse_cx().viewport, if dpr.is_finite() && dpr > 0.0 { dpr } else { 1.0 })
}

/// AETHERIMGDENSITYDPR (SR1242): the [`SELECTION_VIEWPORT`] token reads as the engine's viewport (an explicit other viewport is
/// kept), with the engine's ratio.
fn selection_vp(vp: (f32, f32)) -> ((f32, f32), f32) {
    let (env, dpr) = selection_environment();
    (if vp == SELECTION_VIEWPORT { env } else { vp }, dpr)
}

/// AETHERIMGDENSITYDPR (SR1242): [`select_candidate_density`]'s pick, unless it is an http(s) url never fetched (not stored, not
/// in flight, not settled failed) while a candidate of the SAME set is available (stored, or data:): then the pick among the
/// available ones. HTML §4.8.4.3.7 keeps an img's current request until a new one is available; with re-selection on an
/// environment change owed (AETHER-IMG-ENVIRONMENT-CHANGE), a zoom or resize after load keeps showing the stored bitmap.
fn select_kept(set: &[Candidate], source_size: f32, dpr: f32) -> Option<(String, f32)> {
    let pick = select_candidate_density(set, source_size, dpr)?;
    let base = page_base();
    let abs = resolve(&base, &pick.0);
    if raw_select() || !(abs.starts_with("http://") || abs.starts_with("https://")) || has(&abs) || pending(&abs) || failed(&abs) { if !raw_select() && !has(&abs) { if let Some(k) = env_kept(&abs) { return Some(k); } } // AETHERIMGENVIRONMENTCHANGE (SR1246): the raw pick under img_source_wanted; an upgrade in flight or settled failed answers what the img was showing
        return Some(pick);
    }
    let avail: Vec<Candidate> = set.iter().filter(|c| { let a = resolve(&base, &c.url); a.starts_with("data:") || has(&a) }).cloned().collect();
    select_candidate_density(&avail, source_size, dpr).or(Some(pick))
}

// ---- AETHERIMGENVIRONMENTCHANGE (LEDGER SR1246): an environment change re-selects; the shown candidate stays while the upgrade is in flight (named tail block) ----

thread_local! {
    /// AETHERIMGENVIRONMENTCHANGE (SR1246): the upgrades `js::html::img_environment_change` asked for: the wanted absolute url ->
    /// the candidate (raw url, density) the img showed when it was asked; [`select_kept`] answers it while the url is in flight
    /// or settled failed. Bound: keyed by url, so at most the document's distinct candidate urls whatever the number of zoom
    /// changes; an entry leaves when its fetch settles stored ([`env_upgrade_settled`]), and all at this thread's next page.
    static ENV_UPGRADE: RefCell<HashMap<String, (String, f32)>> = RefCell::new(HashMap::new());
    /// AETHERIMGENVIRONMENTCHANGE (SR1246): set only inside [`img_source_wanted`]'s guard: [`select_kept`] answers the raw pick.
    static RAW_SELECT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn raw_select() -> bool {
    RAW_SELECT.with(|r| r.get())
}

fn env_kept(abs: &str) -> Option<(String, f32)> {
    ENV_UPGRADE.with(|m| m.borrow().get(abs).cloned())
}

/// AETHERIMGENVIRONMENTCHANGE (SR1246): the environment pass asks `abs` for an img showing `shown`.
pub fn record_env_upgrade(abs: &str, shown: (String, f32)) {
    ENV_UPGRADE.with(|m| m.borrow_mut().insert(abs.to_string(), shown));
}

/// AETHERIMGENVIRONMENTCHANGE (SR1246): how many upgrades are recorded (the bound the tests read).
pub fn env_upgrades() -> usize {
    ENV_UPGRADE.with(|m| m.borrow().len())
}

fn forget_env_upgrades() {
    ENV_UPGRADE.with(|m| m.borrow_mut().clear());
}

fn env_upgrade_settled(abs: &str, ok: bool) {
    if ok {
        ENV_UPGRADE.with(|m| m.borrow_mut().remove(abs));
    }
}

/// AETHERIMGENVIRONMENTCHANGE (SR1246): restores `RAW_SELECT` on every exit, unwinding included.
struct RawSelectGuard(bool);

impl Drop for RawSelectGuard {
    fn drop(&mut self) {
        RAW_SELECT.with(|r| r.set(self.0));
    }
}

/// AETHERIMGENVIRONMENTCHANGE (SR1246): the selection the current environment WANTS for `img` (rule K and recorded upgrades
/// ignored): [`img_source_density`]'s one walk under the raw switch.
pub fn img_source_wanted(img: &crate::dom::NodeRef) -> Option<(String, f32)> {
    let _raw = RawSelectGuard(RAW_SELECT.with(|r| r.replace(true)));
    img_source_density(img, SELECTION_VIEWPORT)
}

/// AETHERIMGENVIRONMENTCHANGE (SR1246): the best stored (or data:) candidate of ANY of `img`'s sets — its picture's `<source>`s
/// in order, then its own — at the current environment: what an art-direction flip keeps showing while the new set's pick loads.
pub fn img_stored_fallback(img: &crate::dom::NodeRef) -> Option<(String, f32)> {
    let el = img.as_element()?;
    if el.attributes.borrow().get("crossorigin").is_some() {
        return None; // SR2022: what is here by another candidate's address was not asked for with CORS
    }
    let ((vp, dpr), base) = (selection_environment(), page_base());
    let mut sets: Vec<(Vec<Candidate>, Option<String>)> = Vec::new();
    if let Some(parent) = img.parent().filter(|p| p.as_element().is_some_and(|p| p.name.local.as_ref() == "picture")) {
        for child in parent.children() {
            let Some(c) = child.as_element() else { continue };
            if c.name.local.as_ref() == "source" {
                let a = c.attributes.borrow();
                sets.push((source_set(a.get("srcset"), None), a.get("sizes").map(str::to_string)));
            }
        }
    }
    let a = el.attributes.borrow();
    sets.push((source_set(a.get("srcset"), a.get("src")), a.get("sizes").map(str::to_string)));
    sets.into_iter().find_map(|(set, sizes)| {
        let avail: Vec<Candidate> = set.into_iter().filter(|c| { let u = resolve(&base, &c.url); u.starts_with("data:") || has(&u) }).collect();
        select_candidate_density(&avail, source_size(sizes.as_deref(), vp), dpr)
    })
}

// ---- AETHERSVGINLINEPAINT (LEDGER SR1287): an inline <svg>'s raster through decode_svg, cached in the page store; resvg's fonts (named tail block) ----

/// AETHERSVGINLINEPAINT (SR1287): the store key prefix of an inline svg raster (never a url: `get` / `has` never meet it).
const SVG_INLINE_KEY: &str = "aether-svg-inline:";
/// SR1287: inline rasters kept per document; at the bound the inline entries are dropped (page images kept).
const SVG_INLINE_MAX: usize = 256;

/// AETHERSVGINLINEPAINT (SR1287): `markup` (a serialized inline svg whose root width / height are the box in px) rasterized by
/// [`decode_svg`] at that size, cached in the page store under `aether-svg-inline:<hash>:<w>x<h>` (cleared per document by
/// [`set_page`], bounded by [`SVG_INLINE_MAX`]). A markup resvg refuses (or the `svg` feature off) stores a 1x1 transparent
/// image, so it is not retried per frame.
pub fn svg_inline_raster(markup: &str, w: u32, h: u32) -> Rc<Raster> {
    use std::hash::{Hash, Hasher};
    let mut hs = std::collections::hash_map::DefaultHasher::new();
    markup.hash(&mut hs);
    let key = format!("{SVG_INLINE_KEY}{:016x}:{w}x{h}", hs.finish());
    if let Some(img) = STORE.with(|s| s.borrow().images.get(&key).cloned()) {
        return img;
    }
    count_svg_inline_raster();
    let img = Rc::new(decode_svg(markup.as_bytes()).unwrap_or_else(|| Raster::new(1, 1)));
    STORE.with(|s| {
        let mut s = s.borrow_mut();
        if s.images.keys().filter(|k| k.starts_with(SVG_INLINE_KEY)).count() >= SVG_INLINE_MAX {
            s.images.retain(|k, _| !k.starts_with(SVG_INLINE_KEY));
        }
        s.images.insert(key, img.clone());
    });
    img
}

#[cfg(test)]
thread_local! { static SVG_INLINE_RASTERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
/// SR1287 test hook: the inline svg rasterizations since the last reset.
#[cfg(test)]
pub(crate) fn svg_inline_rasters(reset: bool) -> usize {
    SVG_INLINE_RASTERS.with(|c| { let n = c.get(); if reset { c.set(0) } n })
}
#[cfg(test)]
fn count_svg_inline_raster() { SVG_INLINE_RASTERS.with(|c| c.set(c.get() + 1)); }
#[cfg(not(test))]
fn count_svg_inline_raster() {}

/// AETHERSVGINLINEPAINT (SR1287): usvg's options for `bytes`: the defaults, and for an svg holding `<text` the host's fonts
/// ([`svg_fontdb`]) with the standard font (the `serif` generic's installed family) as the default family.
#[cfg(feature = "svg")]
fn svg_options(bytes: &[u8]) -> resvg::usvg::Options<'static> {
    let mut o = resvg::usvg::Options::default();
    o.image_href_resolver.resolve_string = Box::new(|_, _| None); // SR2044: an `<image href>` in a picture reads no file
    if bytes.windows(5).any(|w| w == b"<text") {
        let (db, serif) = svg_fontdb();
        o.fontdb = db;
        o.font_family = serif;
    }
    o
}

/// AETHERSVGINLINEPAINT (SR1287): resvg's font database, loaded ONCE per process from the files text_host's database
/// discovered (`fonts::db::db().faces`, fontconfig's directories: the faces the engine's own text uses), with the
/// serif / sans-serif / monospace generics set to the families text_host resolves them to.
#[cfg(feature = "svg")]
fn svg_fontdb() -> (std::sync::Arc<resvg::usvg::fontdb::Database>, String) {
    static DB: std::sync::OnceLock<(std::sync::Arc<resvg::usvg::fontdb::Database>, String)> = std::sync::OnceLock::new();
    DB.get_or_init(|| {
        let host = crate::fonts::db::db();
        let mut db = resvg::usvg::fontdb::Database::new();
        let mut seen = std::collections::HashSet::new();
        for f in host.faces.iter().filter(|f| seen.insert(f.path.clone())) {
            let _ = db.load_font_file(&f.path);
        }
        let fam = |k: &'static str| host.resolve_family(crate::fonts::db::generic_family(k)).unwrap_or_else(|| k.to_string());
        let serif = fam("serif");
        db.set_serif_family(serif.clone());
        db.set_sans_serif_family(fam("sans-serif"));
        db.set_monospace_family(fam("monospace"));
        (std::sync::Arc::new(db), serif)
    })
    .clone()
}

// ---- AETHERSVGDOMGEOMETRY (LEDGER SR1297): usvg's tree of an inline svg's markup, the geometry script and the pointer read (named tail block) ----

/// AETHERSVGDOMGEOMETRY (SR1297): `markup` (the painter's serialization, `render::svg_inline_markup`) parsed by usvg with
/// [`svg_options`] (the host fonts for `<text>`): the tree [`decode_svg`] rasterizes, kept for getBBox, the CTMs and hit tests.
#[cfg(feature = "svg")]
pub fn svg_tree(markup: &str) -> Option<resvg::usvg::Tree> {
    resvg::usvg::Tree::from_data(markup.as_bytes(), &svg_options(markup.as_bytes())).ok()
}

// ---- AETHERCONTENTEDITABLEBLOB (LEDGER SR1271): a blob: image src resolves through the blob URL store, never the network (named tail block) ----

/// AETHERCONTENTEDITABLEBLOB (SR1271): File API §8.3.4 "resolve a blob URL" for an image request, partitioned by this page's
/// origin (`api::blobstore`, the store fetch and script loading resolve through): the Blob's bytes for [`request_lazy`]'s
/// thread to decode as it decodes network bytes (sniffed), or the error a revoked / unknown url settles with.
fn blob_bytes(url: &str) -> Result<Vec<u8>, String> {
    crate::api::blobstore::resolve(url, Some(&crate::api::blobstore::origin_here())).map(|e| e.bytes.to_vec()).ok_or_else(|| "revoked or unknown blob URL".to_string())
}
