use crate::AetherEngine;
use std::path::Path;

/// Loads a document into a fresh engine, renders one frame, and writes the
/// surface PNG plus the API-coverage ledger. Shared by the CLI and tests.
/// Returns (width, height, distinct missing-API count).
pub async fn render_headless(
    url: Option<&str>,
    html_file: Option<&Path>,
    out: &Path,
    ledger_path: &Path,
) -> anyhow::Result<(u32, u32, usize)> {
    render_headless_scrolled(url, html_file, out, ledger_path, 0.0).await
}

/// render_headless with a pre-render scroll offset (below-the-fold audits).
pub async fn render_headless_scrolled(
    url: Option<&str>,
    html_file: Option<&Path>,
    out: &Path,
    ledger_path: &Path,
    scroll: f64,
) -> anyhow::Result<(u32, u32, usize)> {
    render_headless_opts(url, html_file, out, ledger_path, scroll, 800, 600).await
}

/// Fully-parameterized headless render: scroll offset and viewport size.
pub async fn render_headless_opts(
    url: Option<&str>,
    html_file: Option<&Path>,
    out: &Path,
    ledger_path: &Path,
    scroll: f64,
    width: u32,
    height: u32,
) -> anyhow::Result<(u32, u32, usize)> {
    render_headless_with(url, html_file, out, ledger_path, scroll, width, height, None, None).await
}

/// render_headless_opts with the pointer held at a viewport position (AETHERHOVER, SR67): after the
/// load (and scroll) the engine takes one `MouseMove` there — the hover path, `:hover` re-style, the
/// page's mouseover/mouseenter/mousemove listeners and the cursor — before the frame is painted, so
/// the PNG shows the page as a user resting the mouse at that point sees it. The hovered element and
/// cursor go to stderr as `[pointer] X,Y -> <tag#id.class> cursor=<keyword>`.
#[allow(clippy::too_many_arguments)]
pub async fn render_headless_with(
    url: Option<&str>,
    html_file: Option<&Path>,
    out: &Path,
    ledger_path: &Path,
    scroll: f64,
    width: u32,
    height: u32,
    pointer: Option<(f64, f64)>,
    select: Option<(f64, f64, f64, f64)>,
) -> anyhow::Result<(u32, u32, usize)> {
    crate::ledger::reset();
    let mut engine = AetherEngine::new();
    engine.handle_event(crate::api::events::Event::Resize(width, height));

    match (html_file, url) {
        (Some(path), _) => {
            let html = std::fs::read_to_string(path)?;
            let url = format!("file://{}", path.display());
            engine.load_html(&url, &html, true);
        }
        (None, Some(url)) => match crate::net::fetch_page(url).await {
            Ok(page) => {
                engine.load_page(page, true)
            }
            Err(e) => engine.load_error_page(url, &e.to_string()),
        },
        (None, None) => anyhow::bail!("render needs a URL or --html <file>"),
    }

    if scroll > 0.0 {
        engine.scroll_y = scroll;
        engine.damage_rects.push((0, 0, engine.width, engine.height));
    }
    if let Some((x, y)) = pointer {
        engine.handle_event(crate::api::events::Event::MouseMove(x, y));
        let what = engine.hover_path.first().and_then(|n| n.as_element().map(|e| {
            let attrs = e.attributes.borrow();
            let mut s = e.name.local.to_string();
            if let Some(id) = attrs.get("id") {
                s.push('#');
                s.push_str(id);
            }
            if let Some(c) = attrs.get("class") {
                for c in c.split_whitespace() {
                    s.push('.');
                    s.push_str(c);
                }
            }
            s
        }));
        eprintln!("[pointer] {},{} -> {} cursor={}", x, y, what.as_deref().unwrap_or("-"), engine.cursor());
    }
    engine.render_frame();
    // CODECSIZE (SR10645): a `data:` picture is asked for by the layout or the paint that first needs it, and comes at a tick
    let t = std::time::Instant::now();
    while crate::images::data_pending() && t.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        engine.tick();
        engine.render_frame();
    }
    // AETHERSELECT (SR69): a press at (x1, y1), a drag to (x2, y2), a release — the selection painted.
    if let Some((x1, y1, x2, y2)) = select {
        engine.press_at(x1, y1, 1, false);
        engine.pointer_moved(x2, y2);
        engine.pointer_released();
        engine.tick();
        engine.render_frame();
    }

    let (w, h) = (engine.width, engine.height);
    // The engine surface is BGRA (see render::draw_node); PNG wants RGBA.
    let mut rgba = engine.surface().to_vec();
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let img = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| anyhow::anyhow!("surface size mismatch: {}x{}", w, h))?;
    img.save(out)?;

    let snapshot = crate::ledger::snapshot();
    snapshot.dump_to_file(ledger_path)?;
    Ok((w, h, snapshot.len()))
}

/// `render_headless_with` holding the pointer only (AETHERHOVER, SR67).
#[allow(clippy::too_many_arguments)]
pub async fn render_headless_pointer(url: Option<&str>, html_file: Option<&Path>, out: &Path, ledger_path: &Path, scroll: f64, width: u32, height: u32, pointer: Option<(f64, f64)>) -> anyhow::Result<(u32, u32, usize)> {
    render_headless_with(url, html_file, out, ledger_path, scroll, width, height, pointer, None).await
}

/// `render_headless_with` holding a selection only (AETHERSELECT, SR69): `select = (x1, y1, x2, y2)`.
#[allow(clippy::too_many_arguments)]
pub async fn render_headless_select(url: Option<&str>, html_file: Option<&Path>, out: &Path, ledger_path: &Path, scroll: f64, width: u32, height: u32, select: Option<(f64, f64, f64, f64)>) -> anyhow::Result<(u32, u32, usize)> {
    render_headless_with(url, html_file, out, ledger_path, scroll, width, height, None, select).await
}
