use std::collections::{HashMap, VecDeque};
use aether::security::initiator::Initiator;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::task::LocalSet;
use bandy::{FacetCommand, FacetView, Origin, SMessage, Synapse};

/// Receipts the shell stamps on the requests it delegates to Facet: `'A'` in the top byte, the tab's id
/// in bits 32..48 (so the answer is routed back to the tab that asked), a per-tab counter below.
const FACET_RECEIPT_TAG: u64 = (b'A' as u64) << 56;

fn is_ours(c: &FacetCommand) -> bool {
    c.receipt_id().is_some_and(|r| r >> 56 == FACET_RECEIPT_TAG >> 56)
}

/// The tab a Facet receipt was stamped by.
fn receipt_tab(receipt: u64) -> u64 {
    (receipt >> 32) & 0xFFFF
}
// use quartzite::browser::bootstrap_browser;
use aether::AetherEngine;
mod new_tab;
use aether::chrome;

/// Collapse a burst of shell messages that arrived while the engine was busy.
///
/// A single live-resize drag or a flick of the wheel can deposit dozens of
/// messages in the broadcast channel while one relayout is running; replaying
/// all of them means the viewport chases a backlog instead of the cursor.
/// Two shapes, and only two:
///
///   * **Resize: last wins.** Every `BrowserResize` in the batch except the
///     final one is dropped — intermediate geometries are pure work with no
///     observable result. The survivor keeps its original position so
///     ordering against navigation/clicks is preserved.
///   * **Scroll: sum.** Adjacent `BrowserScroll` messages merge by adding
///     their deltas — a scroll is a *displacement*, so dropping one would
///     lose distance. Non-adjacent scrolls (something happened in between)
///     are left alone.
///   * **Pointer motion: last wins among neighbours.** Adjacent
///     `BrowserMouseMove` messages collapse to the latest — a pointer is a
///     *position*, and the page's hover follows where it is, not the path
///     it took while the engine was busy (SR67). A move separated by a click
///     or anything else is kept, so the click lands on what it hovered.
///
/// Everything else passes through untouched, in order.
fn coalesce(batch: Vec<SMessage>) -> Vec<SMessage> {
    let last_resize = batch
        .iter()
        .rposition(|m| matches!(m, SMessage::BrowserResize(..)));
    let mut out: Vec<SMessage> = Vec::with_capacity(batch.len());
    for (i, msg) in batch.into_iter().enumerate() {
        match msg {
            SMessage::BrowserResize(..) if Some(i) != last_resize => continue,
            SMessage::BrowserScroll(dx, dy, s) => {
                if let Some(SMessage::BrowserScroll(px, py, _)) = out.last_mut() {
                    *px += dx;
                    *py += dy;
                } else {
                    out.push(SMessage::BrowserScroll(dx, dy, s));
                }
            }
            SMessage::BrowserMouseMove(x, y, s) => {
                if let Some(SMessage::BrowserMouseMove(px, py, ps)) = out.last_mut() {
                    (*px, *py, *ps) = (x, y, s);
                } else {
                    out.push(SMessage::BrowserMouseMove(x, y, s));
                }
            }
            other => out.push(other),
        }
    }
    out
}

// =================================================================================================
// AETHERCHROME (SR84): one engine per tab, a coordinator that owns the chrome model
// =================================================================================================
//
// Every tab is its own engine on its own thread (64 MB stack, a current-thread runtime and LocalSet —
// exactly what the single engine thread was), because the engine's page state is thread-local (the JS
// realm, the selection, the media registry): a thread per tab is "one engine per tab" by construction,
// with no state to swap on a switch. The COORDINATOR (one thread) is the only bus subscriber of the
// browser: it owns the tab strip, the bookmarks and the download list (`aether::chrome`), routes the
// chrome's input to the active tab's channel, Facet's answers to the tab whose receipt they carry, and
// Stria's to every tab. A tab fires its frames and chrome mirrors (url, title, favicon, toolbar state,
// status line) to the bus only while it is the active one, and re-presents all of them when it becomes
// active again; what the strip needs of every tab (url, title, loading) it reports to the coordinator.

/// The coordinator → one tab's engine thread.
enum TabCmd {
    /// A bus message for this tab (input, navigation, Facet / Stria answers).
    Msg(SMessage),
    /// This tab just became the active one: paint and re-mirror everything.
    Activate,
    /// The tab was closed.
    Shutdown,
    /// The page of another tab opened this one, for this (SR1949).
    Go(aether::forms::OpenDocument, Initiator),
    /// AETHERDEVTOOLS2 (SR112): the window's developer-tools chrome changed (opened, closed, docked, resized).
    Devtools(chrome::DevtoolsChrome),
    /// A11YFACE (SR124): one AT-SPI cache request from the socket (`aether::dom::a11y::atspi::answer`).
    Atspi(AtspiQuery),
}

/// A11YFACE (SR124): a request line read off the accessibility socket and where its answer goes.
struct AtspiQuery {
    request: String,
    reply: tokio::sync::oneshot::Sender<String>,
}

/// The application name the socket's objects carry (`:unaos.aether-<pid>`; there is no bus name to give).
fn atspi_app() -> String {
    format!(":unaos.aether-{}", std::process::id())
}

/// A11YFACE (SR124): the AT-SPI cache socket. AT-SPI over D-Bus is refused (the workspace carries no D-Bus
/// crate, R83 — `aether::dom::a11y::atspi`'s doc); the same objects are served on
/// `$XDG_RUNTIME_DIR/unaos-aether-a11y-<pid>.sock` (mode 0600, the runtime dir is the user's own): one request
/// line per connection, answered by the active tab's engine. No runtime dir: no socket, and the refusal says
/// so (never a fallback under /tmp).
fn spawn_atspi_socket(tx: UnboundedSender<AtspiQuery>) -> Option<std::path::PathBuf> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).filter(|d| d.is_dir()) else {
        eprintln!(":: a11y: atspi-cache socket REFUSED reason=no XDG_RUNTIME_DIR ::");
        return None;
    };
    let path = dir.join(format!("unaos-aether-a11y-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!(":: a11y: atspi-cache socket REFUSED reason={e} ::");
            return None;
        }
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    eprintln!(":: a11y: atspi-cache socket {} (AT-SPI D-Bus refused: no D-Bus crate, R83) ::", path.display());
    thread::Builder::new()
        .name("aether-a11y-socket".into())
        .spawn(move || {
            for conn in listener.incoming() {
                let Ok(conn) = conn else { continue };
                let tx = tx.clone();
                // One request per connection, each on its own thread: a slow client never holds the next.
                let _ = thread::Builder::new().name("aether-a11y-conn".into()).spawn(move || {
                    let _ = conn.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                    let mut line = String::new();
                    if BufReader::new((&conn).take(4096)).read_line(&mut line).is_err() {
                        return;
                    }
                    let (reply, rx) = tokio::sync::oneshot::channel();
                    if tx.send(AtspiQuery { request: line.trim().to_string(), reply }).is_err() {
                        return;
                    }
                    let answer = rx.blocking_recv().unwrap_or_else(|_| "ERR no page\n".to_string());
                    let _ = (&conn).write_all(answer.as_bytes());
                });
            }
        })
        .ok()?;
    Some(path)
}

/// A tab → the coordinator.
enum TabReport {
    Url(u64, String),
    Title(u64, String),
    Loading(u64, bool),
    /// A navigation's response is a download: the coordinator runs it (so it outlives its tab).
    StartDownload { tab: u64, url: String, name: String, total: Option<u64>, from: Initiator },
    /// A download's progress row.
    Download(chrome::downloads::Download),
    /// The tab's page asks for a new one (SR1949).
    Open(u64, aether::NewTab),
}

/// The page a failed traversal or reload shows (a NEW navigation's failure is `load_error_page`, which
/// records a history entry; a traversal's must not).
fn error_html(url: &str, error: &str) -> String {
    format!(
        "<html><head><title>Error</title></head><body style=\"background-color: #f8d7da; color: #721c24; padding: 20px; font-family: sans-serif;\"><h1>Navigation Error</h1><p>Failed to load {}: {}</p></body></html>",
        url, error
    )
}

fn spawn_tab(id: u64, bus: Synapse, active: Arc<AtomicU64>, reports: UnboundedSender<TabReport>) -> UnboundedSender<TabCmd> {
    let (tx, rx) = unbounded_channel();
    // Big stack: the ECMAScript engine's parser/interpreter is recursive-descent and real-world page
    // bundles nest deeply — the 2 MB default overflows (debug frames especially).
    thread::Builder::new()
        .name(format!("aether-tab-{id}"))
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            let local = LocalSet::new();
            local.block_on(&rt, Tab::new(id, bus, active, reports, rx).run());
        })
        .expect("spawn tab engine thread");
    tx
}

struct Tab {
    id: u64,
    engine: AetherEngine,
    bus: Synapse,
    active: Arc<AtomicU64>,
    reports: UnboundedSender<TabReport>,
    rx: UnboundedReceiver<TabCmd>,
    /// Commands that arrived while a load was in flight, run after it.
    deferred: VecDeque<TabCmd>,
    last_url: Option<String>,
    last_title: Option<String>,
    /// The favicon url of the page whose icon is showing, the one a load just staged (fetched after
    /// the page, off the critical path), and the decoded icon (re-shown when the tab is re-activated).
    last_favicon: Option<String>,
    pending_favicon: Option<String>,
    favicon: std::rc::Rc<std::cell::RefCell<Option<(u32, u32, Vec<u8>)>>>,
    facet_receipts: u64,
    facet_url: Option<String>,
    loading: bool,
    last_nav: Option<(bool, bool, bool, u32)>,
    last_status: String,
    /// AETHERDEVTOOLS2 (SR112): the window's developer-tools chrome (the coordinator's copy), the pane's
    /// own state beside this tab's engine, the content area the pane and the page split (the last
    /// `BrowserResize`, else the engine's first device size), and the pane text last sent.
    devtools_chrome: chrome::DevtoolsChrome,
    devtools: chrome::devtools::DevTools,
    window: (u32, u32),
    last_lines: Option<Vec<String>>,
    /// AETHERMACGPU-DAMAGE (SR320): the frame last blitted, so the next blit carries only its changed rows.
    sent: quartzite::tetra::SurfaceDamage,
    /// AETHERMACGPU-ENGINEDAMAGE (SR341): what that frame was painted at (`aether::render::present_damage`).
    painted: aether::render::PresentMark,
}

impl Tab {
    fn new(id: u64, bus: Synapse, active: Arc<AtomicU64>, reports: UnboundedSender<TabReport>, rx: UnboundedReceiver<TabCmd>) -> Self {
        let engine = AetherEngine::new();
        let window = engine.device_size();
        Self {
            id,
            engine,
            bus,
            active,
            reports,
            rx,
            deferred: VecDeque::new(),
            last_url: None,
            last_title: None,
            last_favicon: None,
            pending_favicon: None,
            favicon: Default::default(),
            facet_receipts: 0,
            facet_url: None,
            loading: false,
            last_nav: None,
            last_status: String::new(),
            devtools_chrome: chrome::DevtoolsChrome::default(),
            devtools: chrome::devtools::DevTools::new(),
            window,
            last_lines: None,
            sent: quartzite::tetra::SurfaceDamage::default(),
            painted: aether::render::PresentMark::default(),
        }
    }

    /// AETHERDEVTOOLS2 (SR112): the engine's device size follows the PAGE rect of the split of the content
    /// area (the whole area while the pane is closed).
    fn fit_page(&mut self) {
        let ((_, _, pw, ph), _) = self.devtools_chrome.split(self.window.0, self.window.1);
        let size = (pw.max(1), ph.max(1));
        if self.engine.device_size() != size {
            self.engine.set_device_size(size.0, size.1);
        }
    }

    /// One frame. While the pane is open it is `chrome::host::devtools_frame` (the tick and the paint
    /// through the Performance recorder, then the pane's text, sent to the face when it changed);
    /// otherwise the engine's own `tick` + `render_frame`.
    fn frame(&mut self) {
        self.engine.set_shown(self.is_active()); if let Some(set) = self.engine.take_copied().or_else(|| self.engine.clipboard_written()) { self.show(set); } if !self.devtools_chrome.open { // SR1888: what a frame answered the person's copy with
            if self.engine.tick() {
                let damages = self.engine.render_frame();
                if !damages.is_empty() {
                    self.blit(&damages);
                }
            }
            return;
        }
        let (damage, lines) = chrome::host::devtools_frame(&mut self.engine, &self.devtools_chrome, &mut self.devtools, self.window);
        if let Some(d) = damage.filter(|d| !d.is_empty()) {
            self.blit(&d);
        }
        if let Some(lines) = lines {
            if self.is_active() && self.last_lines.as_ref() != Some(&lines) {
                self.bus.fire(SMessage::BrowserDevtoolsLines(lines.clone()));
                self.last_lines = Some(lines);
            }
        }
    }

    fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed) == self.id
    }

    /// Fire a chrome-facing message — only while this is the active tab.
    fn show(&self, m: SMessage) {
        if self.is_active() {
            self.bus.fire(m);
        }
    }

    fn report(&self, r: TabReport) {
        let _ = self.reports.send(r);
    }

    /// AETHERMACGPU-ENGINEDAMAGE (SR341): `damages` is the paint's own list (`render_frame`'s, CSS px): mapped to the
    /// presented frame's device px (`present_damage`: whole after a scroll), the blit carries only those rects' rows (the
    /// row diff when they cover most of the frame; whole on the tetra rules).
    fn blit(&mut self, damages: &[(u32, u32, u32, u32)]) {
        if self.is_active() {
            // AETHERMACGPU-PRESENTRECTS / -SCROLL (SR351): the rects (and a viewport scroll's copy pair) are converted
            // into the frame `sent` keeps, never the whole device frame; the whole frame only on the tetra rules.
            let (rects, scroll) = aether::render::present_scroll(&self.engine, damages, &mut self.painted);
            let (width, height) = self.engine.device_size();
            let engine = &self.engine;
            if let Some(m) = self.sent.present("viewport", width, height, &rects, scroll, |f, l| engine.present_rects(f, l), || engine.present_rgba()) {
                self.bus.fire(m);
            }
        }
    }

    /// The tab became active: a full frame, then every mirror the chrome shows for a tab.
    fn present_all(&mut self) {
        if !self.is_active() {
            return;
        }
        let (w, h) = (self.engine.width, self.engine.height);
        self.engine.damage_rects.push((0, 0, w, h));
        let _ = self.engine.render_frame();
        self.sent.forget(); // AETHERMACGPU-DAMAGE (SR320): the face holds another tab's frame: this one goes whole
        self.blit(&[(0, 0, w, h)]);
        self.bus.fire(SMessage::BrowserUrlChanged(self.engine.current_url()));
        self.bus.fire(SMessage::BrowserTitleChanged(self.engine.title.clone()));
        if let Some((width, height, rgba)) = self.favicon.borrow().clone() {
            self.bus.fire(SMessage::BrowserFaviconChanged { width, height, rgba });
        }
        self.bus.fire(SMessage::BrowserCursorChanged(self.engine.cursor().to_string()));
        self.last_nav = None;
        self.last_status = String::new();
        self.bus.fire(SMessage::BrowserStatus(String::new()));
        // The pane's text is re-sent on the next frame (this tab's, not the last active one's).
        self.last_lines = None;
        self.mirror_chrome();
    }

    fn set_loading(&mut self, loading: bool) {
        if self.loading != loading {
            self.loading = loading;
            self.report(TabReport::Loading(self.id, loading));
            self.mirror_chrome();
        }
    }

    async fn run(mut self) {
        let _ = self.engine.render_frame();
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(16));
        loop {
            let mut ticked = false;
            if self.deferred.is_empty() {
                tokio::select! {
                    _ = tick.tick() => ticked = true,
                    c = self.rx.recv() => match c {
                        Some(c) => self.deferred.push_back(c),
                        None => return,
                    },
                }
            }
            // One relayout can take seconds on a heavy page, and a live-resize drag keeps firing the
            // whole time: take everything already waiting and collapse the stale work out of it.
            while let Ok(c) = self.rx.try_recv() {
                self.deferred.push_back(c);
            }
            if ticked {
                self.frame();
            }
            let mut batch = Vec::new();
            while let Some(c) = self.deferred.pop_front() {
                match c {
                    TabCmd::Shutdown => {
                        // The page's media stops with it (a blank document resets the registry and
                        // queues the stops).
                        self.engine.load_html("about:blank", "<html></html>", true);
                        for req in self.engine.take_media_requests() {
                            self.bus.fire(req);
                        }
                        return;
                    }
                    TabCmd::Activate => self.present_all(),
                    TabCmd::Go(nav, from) => {
                        self.engine.set_shown(self.is_active()); // hidden from its first document when it is behind (SR1947)
                        self.go(nav, from).await;
                    }
                    TabCmd::Atspi(q) => {
                        let _ = q.reply.send(aether::dom::a11y::atspi::answer(&self.engine, &q.request, &atspi_app()));
                    }
                    TabCmd::Devtools(c) => {
                        self.devtools_chrome = c;
                        self.last_lines = None;
                        self.fit_page();
                    }
                    TabCmd::Msg(m) => batch.push(m),
                }
            }
            for m in coalesce(batch) {
                self.handle(m).await;
            }
            self.after_turn();
        }
    }

    /// Await `fut` unless the person stops the load first (Esc / the stop button) or the tab closes;
    /// anything else that arrives meanwhile runs after it.
    async fn cancellable<T>(&mut self, fut: impl std::future::Future<Output = T>) -> Option<T> {
        tokio::pin!(fut);
        loop {
            tokio::select! {
                out = &mut fut => return Some(out),
                c = self.rx.recv() => match c {
                    Some(TabCmd::Msg(SMessage::BrowserNavStop)) => return None,
                    Some(TabCmd::Activate) => self.present_all(),
                    Some(c @ TabCmd::Shutdown) => {
                        self.deferred.push_back(c);
                        return None;
                    }
                    Some(c) => self.deferred.push_back(c),
                    None => {
                        self.deferred.push_back(TabCmd::Shutdown);
                        return None;
                    }
                },
            }
        }
    }

    /// A new navigation (typed URL, link, bookmark): the download probe, then the load.
    async fn navigate(&mut self, url: String, from: Initiator) {
        self.set_loading(true);
        let probe = self.cancellable(chrome::host::probe_from(&url, &from)).await;
        match probe {
            None => {}
            Some(chrome::host::Probe::Download { url, name, total }) => {
                self.report(TabReport::StartDownload { tab: self.id, url, name, total, from });
            }
            Some(chrome::host::Probe::Document) => self.load(url, true, from).await,
        }
        self.set_loading(false);
    }

    /// Fetch and show `url`; `add_history` false for a traversal or reload.
    async fn load(&mut self, url: String, add_history: bool, from: Initiator) {
        self.set_loading(true);
        let fetched = self.cancellable(aether::net::fetch_page_from(&url, &from)).await;
        self.engine.arriving(from);
        match fetched {
            None => {}
            Some(Ok(page)) => {
                self.pending_favicon = page.favicon.clone();
                self.engine.load_page(page, add_history);
            }
            Some(Err(e)) if add_history => self.engine.load_error_page(&url, &e.to_string()),
            Some(Err(e)) => self.engine.load_html(&url, &error_html(&url, &e.to_string()), false),
        }
        self.set_loading(false);
    }

    async fn handle(&mut self, msg: SMessage) {
        self.open_asked();
        match msg {
            // SR1949: the keys held at a press, and a click of the middle button.
            SMessage::BrowserButton { down: true, mods, .. } => self.engine.handle_event(aether::api::events::Event::Held(mods)),
            SMessage::BrowserAuxButton { button: bandy::BUTTON_MIDDLE, down: false, x, y, mods, .. } => {
                let (x, y) = self.engine.to_css(x, y);
                self.engine.handle_event(aether::api::events::Event::Middle(x, y, mods));
            }
            SMessage::OpenDocument { url } if FacetCommand::local_image_path(&url).is_some() => {
                self.facet_receipts += 1;
                let path = FacetCommand::local_image_path(&url).unwrap_or_default();
                self.facet_url = Some(url);
                self.bus.fire(SMessage::Facet(FacetCommand::ImageOpen {
                    receipt_id: FACET_RECEIPT_TAG | ((self.id & 0xFFFF) << 32) | (self.facet_receipts & 0xFFFF_FFFF),
                    principal: Origin::LocalUser("aether".into()),
                    path,
                }));
            }
            SMessage::Facet(FacetCommand::ImageOpened { receipt_id, handle, .. }) if receipt_id >> 56 == FACET_RECEIPT_TAG >> 56 => {
                let (w, h) = self.engine.device_size();
                self.bus.fire(SMessage::Facet(FacetCommand::ImageRender {
                    receipt_id,
                    handle,
                    width: w.min(facet::MAX_VIEWPORT),
                    height: h.min(facet::MAX_VIEWPORT),
                    view: FacetView::default(),
                }));
            }
            SMessage::Facet(FacetCommand::ImageRendered { receipt_id, width, height, rgba, .. }) if receipt_id >> 56 == FACET_RECEIPT_TAG >> 56 => {
                self.sent.forget(); // AETHERMACGPU-DAMAGE (SR320): the image replaces the face's frame; the next page blit goes whole
                self.show(SMessage::SurfaceBlit { url: "viewport".into(), width, height, pixels: rgba, damage: None, scroll: None });
                if let Some(u) = self.facet_url.take() {
                    self.show(SMessage::BrowserUrlChanged(u.clone()));
                    self.report(TabReport::Url(self.id, u));
                }
            }
            SMessage::Facet(ref c @ FacetCommand::ImageError { ref message, .. }) if is_ours(c) => {
                let url = self.facet_url.take().unwrap_or_default();
                self.engine.load_error_page(&url, message);
            }
            SMessage::OpenDocument { url } => self.navigate(url, Initiator::person()).await,
            // Back / Forward walk the tab's session history: a same-document entry (pushState, a
            // fragment) is applied in place with `popstate`; another document's is fetched.
            SMessage::BrowserNavBack => {
                if let Some(url) = self.engine.traverse(-1) {
                    self.load(url, false, self.engine.entry_initiator()).await;
                }
            }
            SMessage::BrowserNavForward => {
                if let Some(url) = self.engine.traverse(1) {
                    self.load(url, false, self.engine.entry_initiator()).await;
                }
            }
            SMessage::BrowserNavReload => {
                let url = self.engine.current_url();
                if !url.is_empty() {
                    self.load(url, false, self.engine.entry_initiator()).await;
                }
            }
            // A stop with no load in flight has nothing to stop.
            SMessage::BrowserNavStop => {}
            // The chrome speaks device pixels; the page lays out in CSS pixels (zoom).
            SMessage::BrowserScroll(dx, dy, _) => {
                let (dx, dy) = self.engine.to_css(dx, dy);
                if !self.engine.pdf_wheel(dx, dy) { self.engine.handle_event(aether::api::events::Event::Scroll(dx, dy)); } // PDF4-THUMBSCROLL (SR374): a wheel over the PDF strip scrolls the strip
            }
            SMessage::BrowserClick(x, y, _) => {
                let (x, y) = self.engine.to_css(x, y);
                self.engine.handle_event(aether::api::events::Event::MouseDown(x, y));
                self.engine.handle_event(aether::api::events::Event::MouseUp(x, y));
            }
            // Stria's replies for the page's <video>/<audio>: a frame marks its box damaged; the next
            // tick paints and blits it.
            ref m @ (SMessage::MediaOpened { .. } | SMessage::MediaFrame { .. } | SMessage::MediaEnded { .. } | SMessage::MediaError { .. }) => {
                self.engine.on_media_message(m);
            }
            SMessage::BrowserResize(w, h, _) => {
                self.window = (w, h);
                self.fit_page();
            }
            // AETHERDEVTOOLS2 (SR112): the pane's panel tabs and its Console input.
            SMessage::BrowserDevtoolsPanel(label) => {
                if let Some(p) = chrome::devtools::Panel::ALL.iter().find(|p| p.label().eq_ignore_ascii_case(&label)) {
                    self.devtools.panel = *p;
                }
            }
            SMessage::BrowserDevtoolsEval(line) => {
                self.devtools.panel = chrome::devtools::Panel::Console;
                let _ = self.devtools.evaluate(&mut self.engine, &line);
            }
            SMessage::BrowserDevtoolsGoto { url, line } => {
                let _ = self.devtools.goto(&self.engine, &url, line); // AETHERDEVTOOLS3 (SR128): a frame click
            }
            SMessage::BrowserKey(key) => self.engine.handle_event(aether::api::events::Event::KeyDown(key)),
            SMessage::BrowserText(text) => self.engine.handle_event(aether::api::events::Event::Text(text)),
            // SR67: hover, `:hover` re-style, the page's mouse events.
            SMessage::BrowserMouseMove(x, y, _) => {
                let (x, y) = self.engine.to_css(x, y);
                self.engine.handle_event(aether::api::events::Event::MouseMove(x, y));
            }
            // AETHERSELECT (SR69): Ctrl/Cmd+C copies the page selection (innerText serialization) to the
            // platform clipboard through the chrome; Ctrl/Cmd+A selects the document.
            SMessage::BrowserCopy => {
                if let Some(set) = self.engine.copy_selection() {
                    self.show(set);
                }
            }
            SMessage::BrowserSelectAll => self.engine.select_all(),
            // The platform clipboard's text (Ctrl/Cmd+V): inserted at the focused field's caret.
            SMessage::BrowserPaste(text) => self.engine.paste(&text),
            SMessage::BrowserZoom(dir) => {
                self.engine.zoom_step(dir);
            }
            SMessage::BrowserFind { query, forward } => {
                let (matches, current) = self.engine.find(&query, forward);
                self.show(SMessage::BrowserFindResult { query, matches, current });
            }
            SMessage::BrowserFindClose => self.engine.find_close(),
            SMessage::BrowserPageInfoAsk => {
                let url = self.engine.current_url();
                let (secure, mut summary) = chrome::host::page_info(&url); if let Some(s) = self.engine.refused_here() { summary = format!("{summary} {s}"); } // SR1948
                self.show(SMessage::BrowserPageInfo { url, secure, summary });
            }
            // A11YFACE (SR124): an accessibility verb (`a11y tree`, `a11y skip`, heading / landmark moves) on this
            // tab's page; the answer goes back to the face.
            SMessage::BrowserA11y(verb) => {
                let lines = aether::dom::a11y::nav::run(&mut self.engine, &verb);
                self.show(SMessage::BrowserA11yLines(lines));
            }
            // A11YFACE (SR124): Principia's accessibility rows (the face read them): the media features and the
            // focus ring follow, and the page restyles (`A11yPrefs::apply`).
            SMessage::BrowserA11yPrefs { reduce_motion, contrast, forced_colors } => {
                let p = aether::dom::a11y::prefs::A11yPrefs::from_rows(reduce_motion, &contrast, forced_colors);
                p.apply(Some(&mut self.engine));
                let (w, h) = (self.engine.width, self.engine.height);
                self.engine.damage_rects.push((0, 0, w, h));
                self.engine.needs_repaint = true;
                if self.is_active() {
                    eprintln!("{}", p.witness());
                }
            }
            // AETHERMACGPU-ENGINEDAMAGE (SR341): the face lagged on the bus and no longer knows its frame: send it whole.
            SMessage::SurfaceResend { url } if url == "viewport" => {
                self.sent.forget();
                let (w, h) = (self.engine.width, self.engine.height);
                self.blit(&[(0, 0, w, h)]);
            }
            _ => {}
        }
        // A link click or form submit staged a navigation; a page's `history.back()` may have staged a
        // cross-document traversal. Run them here where awaiting is legal (the engine thread must
        // never block on the runtime itself).
        if let Some(nav) = self.engine.take_pending_nav() {
            let from = self.engine.nav_initiator();
            self.open_asked();
            self.go(nav, from).await;
        }
        if let Some(url) = self.engine.take_pending_traversal() {
            self.load(url, false, self.engine.entry_initiator()).await;
        }
    }

    /// A navigation a page staged, this one or the one that opened this tab.
    async fn go(&mut self, nav: aether::forms::OpenDocument, from: Initiator) {
        match nav.method {
            aether::forms::HttpMethod::Get => self.navigate(nav.url, from).await,
            aether::forms::HttpMethod::Post => {
                let body = nav.body.unwrap_or_default();
                let ct = nav.content_type.as_deref().unwrap_or("application/x-www-form-urlencoded").to_string();
                // The response document's URL is the FINAL one (a POST is usually answered
                // 303 → a GET page).
                self.set_loading(true);
                let posted = self.cancellable(aether::net::post_document_from(&nav.url, &ct, &body, &from)).await;
                self.engine.arriving(from);
                match posted {
                    None => {}
                    Some(Ok((html, final_url))) => self.engine.load_html(&final_url, &html, true),
                    Some(Err(e)) => self.engine.load_error_page(&nav.url, &e.to_string()),
                }
                self.set_loading(false);
            }
        }
    }

    /// The toolbar's state and the status line, each deduped.
    fn mirror_chrome(&mut self) {
        let nav = (self.engine.can_go(-1), self.engine.can_go(1), self.loading, self.engine.zoom_pct());
        if self.last_nav != Some(nav) && self.is_active() {
            self.last_nav = Some(nav);
            self.bus.fire(SMessage::BrowserNavState { can_back: nav.0, can_forward: nav.1, loading: nav.2, zoom_pct: nav.3 });
        }
        let link = self.engine.hovered_link().or_else(|| self.engine.pdf_status()).or_else(|| self.engine.notice()).unwrap_or_default(); // PDF4 (SR324): "Page p / n"
        if link != self.last_status && self.is_active() {
            self.last_status = link.clone();
            self.bus.fire(SMessage::BrowserStatus(link));
        }
    }

    /// After every turn: Stria's requests, the cursor, and the chrome mirrors.
    fn after_turn(&mut self) {
        self.open_asked();
        // Media requests the turn queued (posters on load, play/pause on a click, stops on navigation)
        // go to Stria — the page's own streams, no site code — active tab or not.
        for req in self.engine.take_media_requests() {
            self.bus.fire(req);
        }
        // The hovered element's cursor changed (SR67).
        if let Some(cursor) = self.engine.take_cursor_change() {
            self.show(SMessage::BrowserCursorChanged(cursor));
        }
        // PDF4FORMSAVE (SR354): Ctrl/Cmd+S staged the PDF's bytes: the coordinator writes them (`Coordinator::on_save`).
        if let Some(save) = self.engine.take_pending_save() {
            self.bus.fire(save);
        }
        // One choke point for the address bar: whatever the turn did — link click, form submit,
        // Back, Forward, Reload, typed url, pushState, or a script-driven navigation run off the tick —
        // the session history's current entry is the truth, mirrored to the chrome exactly once.
        let url = self.engine.current_url();
        if !url.is_empty() && self.last_url.as_deref() != Some(url.as_str()) {
            self.last_url = Some(url.clone());
            self.show(SMessage::BrowserUrlChanged(url.clone()));
            self.report(TabReport::Url(self.id, url));
        }
        // The window title (and the tab's label) mirror the document's `<title>`, deduped.
        if self.last_title.as_deref() != Some(self.engine.title.as_str()) {
            self.last_title = Some(self.engine.title.clone());
            self.show(SMessage::BrowserTitleChanged(self.engine.title.clone()));
            self.report(TabReport::Title(self.id, self.engine.title.clone()));
        }
        // The favicon is chrome decoration: the fetch is detached onto the LocalSet, never awaited;
        // a failure is simply no icon.
        // AETHERSIDETABS2 (SR143): the strip's per-tab tile rides the same one fetch (staged once per page load,
        // and only when the icon's URL changed): a new URL clears the tab's tile at once, so a failed fetch shows
        // the letter tile rather than the last site's icon; the decoded icon is scaled to the 16 px tile by the
        // model (`sidetabs::favicon_tile`) and fired for every tab, active or not.
        if let Some(fav) = self.pending_favicon.take() {
            if self.last_favicon.as_deref() != Some(fav.as_str()) {
                self.last_favicon = Some(fav.clone());
                *self.favicon.borrow_mut() = None;
                self.bus.fire(SMessage::BrowserTabFavicon { id: self.id, size: 0, rgba: Vec::new() });
                let (bus, active, id, slot) = (self.bus.clone(), self.active.clone(), self.id, self.favicon.clone());
                tokio::task::spawn_local(async move {
                    if let Some((width, height, rgba)) = aether::net::fetch_favicon(&fav).await {
                        if let Some(tile) = chrome::sidetabs::favicon_tile(width, height, &rgba) {
                            bus.fire(SMessage::BrowserTabFavicon { id, size: chrome::sidetabs::FAVICON_PX, rgba: tile });
                        }
                        *slot.borrow_mut() = Some((width, height, rgba.clone()));
                        if active.load(Ordering::Relaxed) == id {
                            bus.fire(SMessage::BrowserFaviconChanged { width, height, rgba });
                        }
                    }
                });
            }
        }
        self.mirror_chrome();
    }
}

/// The browser's one bus subscriber: the tab strip, bookmarks and downloads (the `aether::chrome`
/// model), and the router between the chrome and the tabs' engines.
struct Coordinator {
    bus: Synapse,
    strip: chrome::tabs::TabStrip,
    tabs: HashMap<u64, UnboundedSender<TabCmd>>,
    active: Arc<AtomicU64>,
    reports: UnboundedSender<TabReport>,
    bookmarks: chrome::bookmarks::Bookmarks,
    downloads: chrome::downloads::DownloadList,
    next_download: u64,
    last_resize: Option<(u32, u32)>,
    /// AETHERDEVTOOLS2 (SR112): the window's developer-tools chrome (open, dock, share).
    devtools: chrome::DevtoolsChrome,
    /// A11YFACE (SR124): the last accessibility rows the face sent (every new tab gets them).
    a11y_prefs: Option<SMessage>,
    /// SAVEDIALOG (SR364): a `BrowserSaveAs`'s name and bytes, held until the face's save panel answers `SavePanelChose`.
    save_as: Option<(String, Vec<u8>)>,
}

/// AETHERDEVTOOLS2 (SR112): the face's layout for the pane — `DevtoolsChrome::split` of the content area
/// (`(0, 0)` until the face reported one).
fn devtools_layout(c: &chrome::DevtoolsChrome, area: Option<(u32, u32)>) -> SMessage {
    let (w, h) = area.unwrap_or((0, 0));
    let (page, pane) = c.split(w, h);
    SMessage::BrowserDevtoolsLayout { bottom: c.dock == chrome::DevtoolsDock::Bottom, page, pane }
}

impl Coordinator {
    /// The devtools chrome changed: every tab's engine follows the new split, the face lays out the pane.
    fn publish_devtools(&self) {
        for tx in self.tabs.values() {
            let _ = tx.send(TabCmd::Devtools(self.devtools));
        }
        self.bus.fire(devtools_layout(&self.devtools, self.last_resize));
    }

    /// A devtools verb from the face; answers whether the chrome changed.
    fn on_devtools(&mut self, m: &SMessage) -> bool {
        let before = self.devtools;
        match m {
            SMessage::BrowserDevtoolsKey { key, ctrl, shift, alt } => {
                self.devtools.on_key(key, *ctrl, *shift, *alt);
            }
            SMessage::BrowserDevtoolsDock { bottom } => {
                let want = if *bottom { chrome::DevtoolsDock::Bottom } else { chrome::DevtoolsDock::Right };
                if self.devtools.dock != want {
                    self.devtools.flip_dock();
                }
            }
            SMessage::BrowserDevtoolsShare(pct) => self.devtools.set_share(*pct),
            _ => {}
        }
        self.devtools != before
    }

    fn send(&self, id: u64, cmd: TabCmd) {
        if let Some(tx) = self.tabs.get(&id) {
            let _ = tx.send(cmd);
        }
    }

    fn to_active(&self, m: SMessage) {
        self.send(self.strip.active(), TabCmd::Msg(m));
    }

    fn open_tab(&mut self) {
        let id = self.strip.open();
        self.start_tab(id);
        self.activate(id);
    }

    /// The engine of tab `id`.
    fn start_tab(&mut self, id: u64) {
        let tx = spawn_tab(id, self.bus.clone(), self.active.clone(), self.reports.clone());
        if let Some(p) = &self.a11y_prefs {
            let _ = tx.send(TabCmd::Msg(p.clone()));
        }
        self.tabs.insert(id, tx);
    }

    fn activate(&mut self, id: u64) {
        self.active.store(id, Ordering::Relaxed);
        self.send(id, TabCmd::Devtools(self.devtools));
        if let Some((w, h)) = self.last_resize {
            self.send(id, TabCmd::Msg(SMessage::BrowserResize(w, h, 0)));
        }
        self.send(id, TabCmd::Activate);
        self.publish_tabs();
        self.publish_bookmarks();
    }

    fn close_tab(&mut self, id: u64) {
        let was_active = self.strip.active() == id;
        chrome::host::cancel_tab_downloads(id); // AETHERDEBT (SR93)
        self.send(id, TabCmd::Shutdown);
        self.tabs.remove(&id);
        match self.strip.close(id) {
            Some(next) if was_active => self.activate(next),
            Some(_) => self.publish_tabs(),
            // Never a window with nothing in it: the last tab's close opens a fresh one.
            None => self.open_tab(),
        }
    }

    fn publish_tabs(&self) {
        self.bus.fire(chrome::tabs_message(&self.strip)); // AETHERSIDETABS2 (SR143): rows with URL, group, letter tile
    }

    fn publish_bookmarks(&self) {
        let current = self.strip.active_tab().is_some_and(|t| self.bookmarks.contains(&t.url));
        self.bus.fire(SMessage::BrowserBookmarks { items: self.bookmarks.pairs(), current });
    }

    fn on_bus(&mut self, m: SMessage) {
        match m {
            SMessage::BrowserTabNew => self.open_tab(),
            SMessage::BrowserTabClose(id) => {
                let id = id.unwrap_or(self.strip.active());
                if self.strip.get(id).is_some() {
                    self.close_tab(id);
                }
            }
            SMessage::BrowserTabSelect(id) => {
                if id != self.strip.active() && self.strip.select(id) {
                    self.activate(id);
                }
            }
            SMessage::BrowserTabStep(n) => {
                let before = self.strip.active();
                if let Some(id) = self.strip.step(n) {
                    if id != before {
                        self.activate(id);
                    }
                }
            }
            // AETHERSIDETABS2 (SR143): the drag and the group verbs, applied by the model; a collapse that moved
            // the active tab out of its group activates the new one.
            SMessage::BrowserTabMove { .. }
            | SMessage::BrowserTabGroupNew { .. }
            | SMessage::BrowserTabGroupAdd { .. }
            | SMessage::BrowserTabUngroup(_)
            | SMessage::BrowserTabGroupToggle(_)
            | SMessage::BrowserTabGroupRename { .. }
            | SMessage::BrowserTabGroupRecolor { .. }
            | SMessage::BrowserTabGroupDissolve(_) => {
                let before = self.strip.active();
                if chrome::apply_tab_verb(&mut self.strip, &m) == Some(true) {
                    let now = self.strip.active();
                    if now != before {
                        self.activate(now);
                    } else {
                        self.publish_tabs();
                    }
                }
            }
            // The address bar: URL or search, decided once, by the model.
            SMessage::BrowserGo { input, search } => {
                if let Some(r) = chrome::omnibox::resolve(&input, &search) {
                    self.to_active(SMessage::OpenDocument { url: r.url().to_string() });
                }
            }
            SMessage::BrowserBookmarkToggle => {
                if let Some(t) = self.strip.active_tab() {
                    let (url, title) = (t.url.clone(), t.title.clone());
                    self.bookmarks.toggle(&url, &title);
                    if let Err(e) = chrome::host::save_bookmarks(&self.bookmarks) {
                        eprintln!("[aether] bookmarks not saved: {e}");
                    }
                    self.publish_bookmarks();
                }
            }
            SMessage::BrowserResize(w, h, _) => {
                self.last_resize = Some((w, h));
                self.to_active(SMessage::BrowserResize(w, h, 0));
                if self.devtools.open {
                    self.bus.fire(devtools_layout(&self.devtools, self.last_resize));
                }
            }
            SMessage::BrowserDevtoolsKey { .. } | SMessage::BrowserDevtoolsDock { .. } | SMessage::BrowserDevtoolsShare(_) => {
                if self.on_devtools(&m) {
                    self.publish_devtools();
                }
            }
            // Facet's answers go back to the tab whose receipt they carry.
            SMessage::Facet(c)
                if matches!(c, FacetCommand::ImageOpened { .. } | FacetCommand::ImageRendered { .. } | FacetCommand::ImageError { .. })
                    && is_ours(&c) =>
            {
                let tab = c.receipt_id().map(receipt_tab).unwrap_or(0);
                self.send(tab, TabCmd::Msg(SMessage::Facet(c)));
            }
            // A11YFACE (SR124): the accessibility rows are every tab's (each engine thread keeps its own focus-ring
            // theme and restyles its own page); kept for the tabs opened later.
            SMessage::BrowserA11yPrefs { .. } => {
                for tx in self.tabs.values() {
                    let _ = tx.send(TabCmd::Msg(m.clone()));
                }
                self.a11y_prefs = Some(m);
            }
            // Stria's answers are keyed by media url; every tab's engine takes the ones it asked for.
            SMessage::MediaOpened { .. } | SMessage::MediaFrame { .. } | SMessage::MediaEnded { .. } | SMessage::MediaError { .. } => {
                for tx in self.tabs.values() {
                    let _ = tx.send(TabCmd::Msg(m.clone()));
                }
            }
            // SAVERECENTOPEN (SR403): Ctrl/Cmd+O is the chrome's open verb, not the page's key: the page surface's face shows
            // the open panel in the recent folder; the chosen file is recorded (SAVERECENT's one writer) and the active tab
            // opens it (an image through Facet, a page under the archive's sandbox). A cancel answers nothing.
            SMessage::BrowserKey(k) if chrome::host::open_key(&k) => self.bus.fire(chrome::host::open_panel(quartzite::widgets::chrome_rows::stored_str)),
            SMessage::OpenPanelChose { url, path: Some(p) } if url == chrome::host::OPEN_SURFACE => {
                use quartzite::widgets::chrome_rows::{store_str, stored_str};
                let url = chrome::host::open_chosen(std::path::Path::new(&p), stored_str, store_str);
                self.to_active(SMessage::OpenDocument { url });
            }
            SMessage::OpenDocument { .. }
            | SMessage::BrowserNavBack
            | SMessage::BrowserNavForward
            | SMessage::BrowserNavReload
            | SMessage::BrowserNavStop
            | SMessage::BrowserScroll(..)
            | SMessage::BrowserClick(..)
            | SMessage::BrowserButton { .. }
            | SMessage::BrowserAuxButton { .. }
            | SMessage::BrowserKey(_)
            | SMessage::BrowserText(_)
            | SMessage::BrowserPaste(_)
            | SMessage::BrowserMouseMove(..)
            | SMessage::BrowserCopy
            | SMessage::BrowserSelectAll
            | SMessage::BrowserZoom(_)
            | SMessage::BrowserFind { .. }
            | SMessage::BrowserFindClose
            | SMessage::BrowserPageInfoAsk
            | SMessage::BrowserDevtoolsPanel(_)
            | SMessage::BrowserDevtoolsEval(_)
            | SMessage::BrowserDevtoolsGoto { .. }
            | SMessage::BrowserA11y(_) | SMessage::SurfaceResend { .. } => self.to_active(m), // SurfaceResend: AETHERMACGPU-ENGINEDAMAGE (SR341)
            // PDF4FORMSAVE (SR354): a tab's engine handed bytes to save.
            SMessage::BrowserSave { name, bytes, .. } => self.on_save(&name, &bytes),
            // SAVEDIALOG (SR364): Save As: hold the bytes, ask the page surface's face for a path; its answer writes them.
            SMessage::BrowserSaveAs { name, bytes, .. } => self.on_save_as(name, bytes),
            SMessage::SavePanelChose { url, path } if url == "viewport" => self.on_save_chosen(path),
            _ => {}
        }
    }

    /// PDF4FORMSAVE (SR354): land a `BrowserSave` through the ONE downloads writer (`chrome::host::save_bytes`: the
    /// download's own unique name, `.part` and rename), list it as a finished download row (the one row path,
    /// `on_report`), and answer `BrowserSaved` / `BrowserSaveFailed`. Written here, synchronously, as the bookmarks are.
    fn on_save(&mut self, name: &str, bytes: &[u8]) {
        self.answer_save(name, bytes.len() as u64, chrome::host::save_bytes(name, bytes));
    }

    /// SAVEDIALOG (SR364): a `BrowserSaveAs`: the bytes wait here (a newer Save As replaces them: the panel is modal) and
    /// the page surface's face shows the platform save panel seeded with the name.
    fn on_save_as(&mut self, name: String, bytes: Vec<u8>) {
        // SAVERECENT (SR391): the panel opens in the folder the last Save As chose (Principia's `aether.save.folder`).
        let folder = chrome::host::save_folder(quartzite::widgets::chrome_rows::stored_str);
        self.bus.fire(SMessage::SavePanel { url: "viewport".into(), name: name.clone(), folder });
        self.save_as = Some((name, bytes));
    }

    /// SAVEDIALOG (SR364): the panel's answer: a chosen path lands the held bytes through the ONE writer
    /// (`chrome::host::save_bytes_at`) and answers as a Save does (`answer_save`); a cancel answers
    /// `BrowserSaveFailed { why: "cancelled" }` and lists no row. No held bytes: nothing to do.
    fn on_save_chosen(&mut self, path: Option<String>) {
        let Some((name, bytes)) = self.save_as.take() else { return };
        match path {
            Some(p) => {
                let written = chrome::host::save_bytes_at(std::path::Path::new(&p), &bytes);
                // SAVERECENT (SR391): a written Save As becomes Principia's `aether.save.folder` and heads `aether.recent`.
                if let Ok(at) = &written {
                    use quartzite::widgets::chrome_rows::{store_str, stored_str};
                    chrome::host::remember_saved(at, stored_str, store_str);
                }
                self.answer_save(&name, bytes.len() as u64, written)
            }
            None => self.bus.fire(SMessage::BrowserSaveFailed { why: "cancelled".into() }),
        }
    }

    /// PDF4FORMSAVE (SR354) / SAVEDIALOG (SR364): a written save's finished download row and its answer, for the
    /// Downloads save and the Save As alike.
    fn answer_save(&mut self, name: &str, len: u64, result: Result<std::path::PathBuf, String>) {
        self.next_download += 1;
        let shown = match &result {
            Ok(path) => path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| name.to_string()),
            Err(_) => name.to_string(),
        };
        let mut d = chrome::downloads::Download::new(self.next_download, &shown, "", Some(len));
        d.done = true;
        match result {
            Ok(path) => {
                d.received = len;
                self.on_report(TabReport::Download(d));
                self.bus.fire(SMessage::BrowserSaved { path: path.to_string_lossy().into_owned() });
            }
            Err(why) => {
                eprintln!("[aether] save failed: {why}");
                d.error = Some(why.clone());
                self.on_report(TabReport::Download(d));
                self.bus.fire(SMessage::BrowserSaveFailed { why });
            }
        }
    }

    fn on_report(&mut self, r: TabReport) {
        match r {
            TabReport::Url(id, url) => {
                if self.strip.update(id, None, Some(&url), None) {
                    self.publish_tabs();
                    if id == self.strip.active() {
                        self.publish_bookmarks();
                    }
                }
            }
            TabReport::Title(id, title) => {
                if self.strip.update(id, Some(&title), None, None) {
                    self.publish_tabs();
                }
            }
            TabReport::Loading(id, loading) => {
                if self.strip.update(id, None, None, Some(loading)) {
                    self.publish_tabs();
                }
            }
            TabReport::StartDownload { tab, url, name, total, from } => {
                self.next_download += 1;
                let (id, reports) = (self.next_download, self.reports.clone());
                tokio::task::spawn_local(async move {
                    // AETHERDEBT (SR93): the download belongs to its tab — closing the tab cancels it.
                    chrome::host::download_from(tab, id, url, name, total, &from, |d| {
                        let _ = reports.send(TabReport::Download(d.clone()));
                    })
                    .await;
                });
            }
            TabReport::Open(by, t) => self.open_for_page(by, t),
            TabReport::Download(d) => {
                self.bus.fire(SMessage::BrowserDownload {
                    id: d.id,
                    name: d.name.clone(),
                    received: d.received,
                    total: d.total,
                    done: d.done,
                    error: d.error.clone(),
                });
                self.downloads.upsert(d);
            }
        }
    }

    async fn run(
        mut self,
        mut bus_rx: tokio::sync::broadcast::Receiver<SMessage>,
        mut reports_rx: UnboundedReceiver<TabReport>,
        mut atspi_rx: UnboundedReceiver<AtspiQuery>,
    ) {
        self.open_tab();
        loop {
            tokio::select! {
                m = bus_rx.recv() => match m {
                    Ok(m) => self.on_bus(m),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => return,
                },
                Some(r) = reports_rx.recv() => self.on_report(r),
                // A11YFACE (SR124): an AT-SPI cache request goes to the active tab's engine.
                Some(q) = atspi_rx.recv() => self.send(self.strip.active(), TabCmd::Atspi(q)),
            }
        }
    }
}

fn main() {
    aether::fonts::register_db_cache(); let synapse = Synapse::new(); // AETHERFONTDBCACHE (SR684): before the chrome's first glyph
    // Stria's media service on the shell's bus: it answers the engine's `MediaPoster` /
    // `PlayMedia` / ... with `MediaOpened` / `MediaFrame` / `MediaEnded` / `MediaError`
    // (AETHERVIDEO, LEDGER SR39). Kept alive for the life of the process.
    let _stria_media = stria::media_bus::MediaService::spawn(synapse.clone(), 60, true);

    // SR29: images are Facet's. The shell serves the Images handler on its own Synapse, and a
    // navigation to a local image is DELEGATED to it (open, render at the viewport size, blit)
    // instead of being fetched and laid out as a page.
    {
        let facet_rx = synapse.subscribe();
        let facet_tx = synapse.clone();
        thread::Builder::new()
            .name("facet".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                rt.block_on(facet::serve(facet_tx, facet_rx, facet::Facet::new()));
            })
            .expect("spawn facet thread");
    }

    // AETHERCHROME (SR84): the coordinator (tab strip, bookmarks, downloads; the router) and, through
    // it, one engine thread per tab. Subscribed before the window exists, so nothing the chrome
    // fires is missed.
    let (atspi_tx, atspi_rx) = unbounded_channel();
    let atspi_socket = spawn_atspi_socket(atspi_tx);
    {
        let bus = synapse.clone();
        let bus_rx = synapse.subscribe();
        thread::Builder::new()
            .name("aether-chrome".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                let local = LocalSet::new();
                let (reports, reports_rx) = unbounded_channel();
                let coordinator = Coordinator {
                    bus,
                    strip: chrome::tabs::TabStrip::new(),
                    tabs: HashMap::new(),
                    active: Arc::new(AtomicU64::new(0)),
                    reports,
                    bookmarks: chrome::host::load_bookmarks(),
                    downloads: chrome::downloads::DownloadList::default(),
                    next_download: 0,
                    last_resize: None,
                    devtools: chrome::DevtoolsChrome::default(),
                    a11y_prefs: None,
                    save_as: None,
                };
                local.block_on(&rt, coordinator.run(bus_rx, reports_rx, atspi_rx));
            })
            .expect("spawn chrome coordinator thread");
    }

    // R104: the GTK face grows the browser chrome (quartzite's tab strip, url bar, find bar, status
    // line, downloads); the macOS face grows its own below (SR205); the headless fallback keeps the tetra toolbar.
    #[cfg(all(target_os = "linux", feature = "gtk"))]
    {
        start_url(&synapse); // AETHERMACCHROME (SR205): the GTK face opens the first argument too (run_with_args)
        let syn = synapse.clone();
        quartzite::Backend::new_vessel("org.unaos.aether", "Aether Browser", (800.0, 600.0), move |window| {
            quartzite::platforms::gtk::bootstrap_browser_chrome(window, syn.clone())
        })
        .run();
    }

    #[cfg(not(all(target_os = "linux", feature = "gtk")))]
    {
        start_url(&synapse); let toolbar = quartzite::tetra::TetraNode::HStack(vec![
                quartzite::tetra::TetraNode::Button {
                    id: "back".into(),
                    label: "<".into(),
                    action: bandy::SMessage::BrowserNavBack,
                },
                quartzite::tetra::TetraNode::Button {
                    id: "fwd".into(),
                    label: ">".into(),
                    action: bandy::SMessage::BrowserNavForward,
                },
                quartzite::tetra::TetraNode::Button {
                    id: "reload".into(),
                    label: "C".into(),
                    action: bandy::SMessage::BrowserNavReload,
                },
                quartzite::tetra::TetraNode::TextField {
                    id: "url".into(),
                    placeholder: "Enter URL...".into(),
                    action: quartzite::tetra::TextAction::OpenDocument,
                    secret: false, // LANDINGSECRETFIELD (SR432)
                },
            ]);

        // AETHERMACCHROME (SR205): the macOS face grows the browser chrome around the tetra toolbar (the side tab
        // column, the find bar, the status line, the downloads; `platforms::macos::bootstrap_browser_chrome`).
        #[cfg(target_os = "macos")]
        {
            let syn = synapse.clone();
            quartzite::Backend::new_vessel("org.unaos.aether", "Aether Browser", (1000.0, 700.0), move |window| {
                quartzite::platforms::macos::bootstrap_browser_chrome(window, toolbar, syn)
            })
            .run();
        }

        // The headless fallback keeps the tetra vessel (toolbar over the page).
        #[cfg(not(target_os = "macos"))]
        {
            let aether_ui = quartzite::tetra::TetraNode::VStack(vec![
                toolbar,
                quartzite::tetra::TetraNode::Surface { id: "viewport".into() },
            ]);
            quartzite::Backend::new_tetra_vessel("org.unaos.aether", "Aether Browser", (800.0, 600.0), aether_ui, synapse.clone()).run();
        }
    }

    // A11YFACE (SR124): the window closed — the socket goes with the process.
    if let Some(p) = atspi_socket {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SR67: adjacent pointer motion collapses to the last position; a click between two moves keeps
    /// both (the click lands on what the first move hovered).
    #[test]
    fn coalesce_keeps_the_last_of_adjacent_pointer_moves() {
        let out = coalesce(vec![
            SMessage::BrowserMouseMove(1.0, 1.0, 0),
            SMessage::BrowserMouseMove(2.0, 3.0, 0),
            SMessage::BrowserMouseMove(5.0, 8.0, 0),
            SMessage::BrowserClick(5.0, 8.0, 0),
            SMessage::BrowserMouseMove(9.0, 9.0, 0),
        ]);
        let shape: Vec<String> = out.iter().map(|m| format!("{m:?}")).collect();
        assert_eq!(shape, ["BrowserMouseMove(5.0, 8.0, 0)", "BrowserClick(5.0, 8.0, 0)", "BrowserMouseMove(9.0, 9.0, 0)"]);
    }

    /// Scroll still sums and resize still keeps only the last geometry alongside pointer motion.
    #[test]
    fn coalesce_pointer_motion_leaves_scroll_and_resize_rules_alone() {
        let out = coalesce(vec![
            SMessage::BrowserResize(10, 10, 0),
            SMessage::BrowserScroll(0.0, 1.0, 0),
            SMessage::BrowserScroll(0.0, 2.0, 0),
            SMessage::BrowserMouseMove(4.0, 4.0, 0),
            SMessage::BrowserResize(20, 20, 0),
        ]);
        let shape: Vec<String> = out.iter().map(|m| format!("{m:?}")).collect();
        assert_eq!(shape, ["BrowserScroll(0.0, 3.0, 0)", "BrowserMouseMove(4.0, 4.0, 0)", "BrowserResize(20, 20, 0)"]);
    }

    /// AETHERDEVTOOLS2 (SR112): the face's split/key path through the shell — F12 from the face's hook
    /// opens the pane (`DevtoolsChrome::on_key`), the layout the face receives is `split` of the content
    /// area (right dock, 40 %), the dock verb moves it under the page, the splitter's share is clamped, a
    /// key that is not the toggle changes nothing, and Ctrl+Shift+I closes it (the page keeps the area).
    #[test]
    fn devtools_key_and_split_reach_the_face_layout() {
        let mut c = chrome::DevtoolsChrome::default();
        let shape = |c: &chrome::DevtoolsChrome| format!("{:?}", devtools_layout(c, Some((1000, 800))));
        assert_eq!(shape(&c), "BrowserDevtoolsLayout { bottom: false, page: (0, 0, 1000, 800), pane: None }");
        assert!(c.on_key("F12", false, false, false));
        assert_eq!(shape(&c), "BrowserDevtoolsLayout { bottom: false, page: (0, 0, 600, 800), pane: Some((600, 0, 400, 800)) }");
        c.flip_dock();
        c.set_share(5);
        assert_eq!(shape(&c), "BrowserDevtoolsLayout { bottom: true, page: (0, 0, 1000, 680), pane: Some((0, 680, 1000, 120)) }");
        assert!(!c.on_key("F11", false, false, false));
        assert!(c.open);
        assert!(c.on_key("I", true, true, false));
        assert_eq!(shape(&c), "BrowserDevtoolsLayout { bottom: true, page: (0, 0, 1000, 800), pane: None }");
        assert_eq!(format!("{:?}", devtools_layout(&c, None)), "BrowserDevtoolsLayout { bottom: true, page: (0, 0, 0, 0), pane: None }");
    }

    /// AETHERMACCHROME (SR205): the AppKit side column's rows are the model's rows. The face derives them from the
    /// wire (`quartzite::widgets::chrome_rows::side_rows` over `chrome::tabs_message`), and they are
    /// `TabStrip::rows` kind for kind and id for id — an open group, a collapsed group (its tabs hidden), ungrouped
    /// tabs, `+` last — with the active tab marked; the face's mirrored widths are the model's.
    #[test]
    fn aethermacchrome_rows_follow_the_model_kat() {
        use chrome::tabs::{GroupColor, Row, TabStrip};
        use quartzite::widgets::chrome_rows::{self, SideRow};
        let mut strip = TabStrip::new();
        let ids: Vec<u64> = (0..5).map(|_| strip.open()).collect();
        let work = strip.group_new("work", GroupColor::Blue, &ids[1..3]).expect("group");
        let side = strip.group_new("", GroupColor::Red, &ids[3..4]).expect("group");
        assert_eq!(strip.group_toggle(side), Some(true));
        assert!(strip.select(ids[2]));
        let SMessage::BrowserTabs { active, tabs, groups } = chrome::tabs_message(&strip) else { panic!("not BrowserTabs") };
        let rows = chrome_rows::side_rows(active, &tabs, &groups);
        let face: Vec<Row> = rows
            .iter()
            .map(|r| match r {
                SideRow::Group { id, .. } => Row::Group(*id),
                SideRow::Tab { id, .. } => Row::Tab(*id),
                SideRow::New => Row::NewTab,
            })
            .collect();
        assert_eq!(face, strip.rows());
        assert!(rows.iter().any(|r| matches!(r, SideRow::Group { id, count: 2, collapsed: false, .. } if *id == work)));
        assert!(rows.iter().any(|r| matches!(r, SideRow::Group { id, count: 1, collapsed: true, .. } if *id == side)));
        let marked: Vec<u64> = rows.iter().filter_map(|r| match r { SideRow::Tab { id, active: true, .. } => Some(*id), _ => None }).collect();
        assert_eq!(marked, vec![ids[2]]);
        assert_eq!(
            (chrome_rows::SIDE_W, chrome_rows::RAIL_W, chrome_rows::ROW_H),
            (chrome::sidetabs::SIDE_W, chrome::sidetabs::RAIL_W, chrome::sidetabs::ROW_H)
        );
    }

    /// AETHERMACCHROME (SR205): the verbs the AppKit column and find bar fire drive the model the way
    /// `Coordinator::on_bus` applies them: a tab row selects (`TabStrip::select`), its close box closes
    /// (`TabStrip::close`), `+` opens (`TabStrip::open`), a group header toggles (`chrome::apply_tab_verb`), and the
    /// republished wire's rows follow; the find bar's verb is the one the shell routes to the active tab.
    #[test]
    fn aethermacchrome_verbs_drive_the_model_kat() {
        use chrome::tabs::{GroupColor, TabStrip};
        use quartzite::widgets::chrome_rows::{self, SideRow};
        let rows_of = |strip: &TabStrip| {
            let SMessage::BrowserTabs { active, tabs, groups } = chrome::tabs_message(strip) else { panic!("not BrowserTabs") };
            chrome_rows::side_rows(active, &tabs, &groups)
        };
        // What `Coordinator::on_bus` does with each verb (without the engine threads).
        let apply = |strip: &mut TabStrip, m: SMessage| match m {
            SMessage::BrowserTabNew => {
                strip.open();
            }
            SMessage::BrowserTabClose(id) => {
                let id = id.unwrap_or(strip.active());
                if strip.get(id).is_some() {
                    strip.close(id);
                }
            }
            SMessage::BrowserTabSelect(id) => {
                strip.select(id);
            }
            other => {
                assert!(chrome::apply_tab_verb(strip, &other).is_some(), "not a tab verb: {other:?}");
            }
        };
        let mut strip = TabStrip::new();
        let a = strip.open();
        let b = strip.open();
        let g = strip.group_new("g", GroupColor::Green, &[b]).expect("group");

        let row_a = rows_of(&strip).into_iter().find(|r| matches!(r, SideRow::Tab { id, .. } if *id == a)).expect("row a");
        apply(&mut strip, chrome_rows::row_verb(&row_a, false));
        assert_eq!(strip.active(), a);
        assert!(rows_of(&strip).contains(&SideRow::Tab { id: a, label: "New Tab".into(), active: true, grouped: false }));

        let header = rows_of(&strip).into_iter().find(|r| matches!(r, SideRow::Group { .. })).expect("header");
        apply(&mut strip, chrome_rows::row_verb(&header, false));
        assert!(rows_of(&strip).contains(&SideRow::Group { id: g, name: "g".into(), count: 1, collapsed: true }));
        assert!(!rows_of(&strip).iter().any(|r| matches!(r, SideRow::Tab { id, .. } if *id == b)));

        apply(&mut strip, chrome_rows::row_verb(&SideRow::New, false));
        assert_eq!(strip.len(), 3);

        let row_a = rows_of(&strip).into_iter().find(|r| matches!(r, SideRow::Tab { id, .. } if *id == a)).expect("row a");
        apply(&mut strip, chrome_rows::row_verb(&row_a, true));
        assert!(strip.get(a).is_none());
        assert_eq!(strip.len(), 2);

        assert_eq!(format!("{:?}", chrome_rows::find_msg("needle", true)), r#"BrowserFind { query: "needle", forward: true }"#);
    }

    /// STRIP2 (SR219): what chrome_rows derives for both faces' strips is the model's. The tab search over the wire is
    /// `TabStrip::search`; the top strip's walk is `TabStrip::rows` without `+` (open and collapsed); a drop's verb,
    /// applied as `Coordinator::on_bus` applies it (`chrome::apply_tab_verb`), lands the tab where the model puts it;
    /// the layout row and its parse and the favicon tile's side are the model's.
    #[test]
    fn aethermacstrip2_model_kat() {
        use chrome::sidetabs::{self, TabLayout};
        use chrome::tabs::{GroupColor, Row, TabStrip};
        use quartzite::widgets::chrome_rows::{self, DropOn, SideRow, TabWire};
        let mut strip = TabStrip::new();
        let ids: Vec<u64> = (0..5).map(|_| strip.open()).collect();
        let pages = [
            ("Rust Docs", "https://doc.rust-lang.org/"),
            ("News", "https://news.example/rust"),
            ("Mail", "https://mail.example/"),
            ("Maps", "https://maps.example/"),
            ("Video", "https://video.example/"),
        ];
        for (k, (title, url)) in pages.iter().enumerate() {
            assert!(strip.update(ids[k], Some(title), Some(url), Some(false)));
        }
        let g = strip.group_new("work", GroupColor::Blue, &ids[1..3]).expect("group");
        let wire_of = |strip: &TabStrip| {
            let mut w = TabWire::default();
            assert!(w.take(&chrome::tabs_message(strip)));
            w
        };
        let face_of = |w: &TabWire| -> Vec<Row> {
            chrome_rows::top_rows(w.active, &w.tabs, &w.groups)
                .iter()
                .map(|r| match r {
                    SideRow::Group { id, .. } => Row::Group(*id),
                    SideRow::Tab { id, .. } => Row::Tab(*id),
                    SideRow::New => Row::NewTab,
                })
                .collect()
        };
        let w = wire_of(&strip);
        for q in ["rust", "  MA ", "", "example/", "nothing"] {
            assert_eq!(w.search(q).iter().map(|t| t.id).collect::<Vec<_>>(), strip.search(q), "query {q:?}");
        }
        for collapse in [false, true] {
            if collapse {
                assert_eq!(strip.group_toggle(g), Some(true));
            }
            let mut rows = strip.rows();
            assert_eq!(rows.pop(), Some(Row::NewTab));
            assert_eq!(face_of(&wire_of(&strip)), rows, "collapsed {collapse}");
        }
        assert_eq!(strip.group_toggle(g), Some(false));

        // The drops, applied the shell's way.
        let drop = |strip: &mut TabStrip, id: u64, on: DropOn| {
            let verb = wire_of(strip).drop_verb(id, on).expect("a drop verb");
            assert_eq!(chrome::apply_tab_verb(strip, &verb), Some(true), "{verb:?}");
        };
        drop(&mut strip, ids[4], DropOn::Tab(ids[0]));
        assert_eq!(strip.tabs().first().map(|t| t.id), Some(ids[4]));
        drop(&mut strip, ids[0], DropOn::End);
        assert_eq!(strip.tabs().last().map(|t| t.id), Some(ids[0]));
        drop(&mut strip, ids[3], DropOn::Group(g));
        assert_eq!(strip.get(ids[3]).and_then(|t| t.group), Some(g));
        assert!(wire_of(&strip).drop_verb(ids[3], DropOn::Tab(ids[3])).is_none());

        // The layout row, its parse, the favicon tile.
        assert_eq!((chrome_rows::LAYOUT_NS, chrome_rows::LAYOUT_KEY), (sidetabs::PREF_NS, sidetabs::PREF_KEY));
        for v in ["side", " SIDE ", "top", "", "left"] {
            assert_eq!(chrome_rows::layout_is_side(v), TabLayout::parse(v) == TabLayout::Side, "{v:?}");
        }
        assert_eq!(chrome_rows::FAVICON_PX, sidetabs::FAVICON_PX);
        let tile = sidetabs::favicon_tile(32, 32, &vec![200u8; 32 * 32 * 4]).expect("tile");
        assert_eq!(chrome_rows::favicon_rgba(sidetabs::FAVICON_PX, &tile).map(|p| p.len()), Some(16 * 16 * 4));
    }

    /// STRIP2 (SR219): the chrome's keys (`chrome_rows::key_verbs`, both faces' table) drive the model the way
    /// `Coordinator::on_bus` applies them: Ctrl+Tab / Ctrl+PgDn step right, Ctrl+Shift+Tab / Ctrl+PgUp step left
    /// (`TabStrip::step`, wrapping), Cmd+W closes the active tab, Cmd+T opens one; zoom and the bookmark are the
    /// shell's existing `BrowserZoom` / `BrowserBookmarkToggle` arms.
    #[test]
    fn aethermacstrip2_keys_drive_the_model_kat() {
        use chrome::tabs::TabStrip;
        use quartzite::widgets::chrome_rows::{key_verbs, KeyMods};
        let verb = |key: &str, mods: KeyMods| key_verbs().into_iter().find(|k| k.key == key && k.mods == mods).map(|k| k.msg).expect("a key");
        let apply = |strip: &mut TabStrip, m: SMessage| match m {
            SMessage::BrowserTabNew => {
                strip.open();
            }
            SMessage::BrowserTabClose(id) => {
                let id = id.unwrap_or(strip.active());
                if strip.get(id).is_some() {
                    strip.close(id);
                }
            }
            SMessage::BrowserTabStep(n) => {
                strip.step(n);
            }
            other => panic!("not a strip key: {other:?}"),
        };
        let mut strip = TabStrip::new();
        let a = strip.open();
        let b = strip.open();
        let c = strip.open();
        assert!(strip.select(a));
        apply(&mut strip, verb("Tab", KeyMods::Control));
        assert_eq!(strip.active(), b);
        apply(&mut strip, verb("Page_Down", KeyMods::Control));
        assert_eq!(strip.active(), c);
        apply(&mut strip, verb("Tab", KeyMods::Control));
        assert_eq!(strip.active(), a, "wraps");
        apply(&mut strip, verb("Tab", KeyMods::ControlShift));
        assert_eq!(strip.active(), c);
        apply(&mut strip, verb("Page_Up", KeyMods::Control));
        assert_eq!(strip.active(), b);
        apply(&mut strip, verb("w", KeyMods::Primary));
        assert!(strip.get(b).is_none());
        assert_eq!(strip.len(), 2);
        apply(&mut strip, verb("t", KeyMods::Primary));
        assert_eq!(strip.len(), 3);
        for k in key_verbs() {
            assert!(
                matches!(k.msg, SMessage::BrowserTabNew | SMessage::BrowserTabClose(None) | SMessage::BrowserTabStep(_) | SMessage::BrowserZoom(_) | SMessage::BrowserBookmarkToggle),
                "{:?}",
                k.msg
            );
        }
    }

    /// AETHERMACDEVTOOLS (SR312): the faces' developer-tools, console and accessibility rows
    /// (`quartzite::widgets::{devtools_rows, console_rows, a11y_rows}`, both faces' one copy) against the model: the panel
    /// labels are `Panel::ALL`'s; the face's toggle and GTK's Ctrl+Shift+I are `is_devtools_toggle`'s; AppKit's
    /// JavaScript Console key opens a closed pane on the Console panel and never closes an open one (applied as
    /// `Coordinator::on_devtools` and the tab's `BrowserDevtoolsPanel` arm apply them), and the layout the face receives
    /// reads open / closed; the console filter over a `LogTail`; the face's accessibility rows reach the engine as the
    /// prefs Principia's values mean (`A11yPrefs::from_rows` == `from_prefs`); F6 alternates the address and the page.
    #[test]
    fn aethermacdevtools_model_kat() {
        use chrome::devtools::Panel;
        use quartzite::widgets::{a11y_rows, console_rows, devtools_rows};
        let labels: Vec<&str> = Panel::ALL.iter().map(|p| p.label()).collect();
        assert_eq!(labels, devtools_rows::PANELS);

        let is_toggle = |m: &SMessage| match m {
            SMessage::BrowserDevtoolsKey { key, ctrl, shift, alt } => chrome::is_devtools_toggle(key, *ctrl, *shift, *alt),
            _ => false,
        };
        assert!(is_toggle(&devtools_rows::toggle_key()));
        assert!(is_toggle(&SMessage::BrowserDevtoolsKey { key: "I".into(), ctrl: true, shift: true, alt: false }));

        fn apply(c: &mut chrome::DevtoolsChrome, panel: &mut Panel, msgs: Vec<SMessage>) {
            for m in msgs {
                match m {
                    SMessage::BrowserDevtoolsKey { key, ctrl, shift, alt } => {
                        c.on_key(&key, ctrl, shift, alt);
                    }
                    SMessage::BrowserDevtoolsPanel(label) => {
                        if let Some(p) = Panel::ALL.iter().find(|p| p.label().eq_ignore_ascii_case(&label)) {
                            *panel = *p;
                        }
                    }
                    other => panic!("not a pane verb: {other:?}"),
                }
            }
        }
        let mut c = chrome::DevtoolsChrome::default();
        let mut panel = Panel::Elements;
        let area = Some((1000, 800));
        assert_eq!(devtools_rows::pane_open(&devtools_layout(&c, area)), Some(false));
        let v = devtools_rows::console_verbs(c.open);
        apply(&mut c, &mut panel, v);
        assert!(c.open);
        assert_eq!(panel, Panel::Console);
        assert_eq!(devtools_rows::pane_open(&devtools_layout(&c, area)), Some(true));
        panel = Panel::Network;
        let v = devtools_rows::console_verbs(c.open);
        apply(&mut c, &mut panel, v);
        assert!(c.open, "an open pane stays open");
        assert_eq!(panel, Panel::Console);
        apply(&mut c, &mut panel, vec![devtools_rows::toggle_key()]);
        assert_eq!(devtools_rows::pane_open(&devtools_layout(&c, area)), Some(false));

        let tail = [
            bandy::state::LogLine { seq: 1, level: "INFO".into(), source: "net".into(), content: "up".into() },
            bandy::state::LogLine { seq: 2, level: "ERROR".into(), source: "usb".into(), content: "gone".into() },
        ];
        let rows = console_rows::rows_from_tail(&tail);
        assert_eq!(console_rows::render_body(&console_rows::filtered(&rows, console_rows::LevelFilter::All)), "net  up\nusb  gone");
        assert_eq!(console_rows::render_body(&console_rows::filtered(&rows, console_rows::LevelFilter::Warn)), "usb  gone");

        let stored = |k: &str| match k {
            "accessibility.reduce_motion" => Some("on".to_string()),
            "accessibility.contrast" => Some("more".to_string()),
            "accessibility.forced_colors" => Some("true".to_string()),
            _ => None,
        };
        let face = a11y_rows::A11yRows::from_values(|k| stored(k).map(bandy::PrefValue::Str));
        let SMessage::BrowserA11yPrefs { reduce_motion, contrast, forced_colors } = face.message() else { panic!("not the rows") };
        let applied = aether::dom::a11y::prefs::A11yPrefs::from_rows(reduce_motion, &contrast, forced_colors);
        assert_eq!(applied, aether::dom::a11y::prefs::A11yPrefs::from_prefs(stored));
        assert!(matches!(
            a11y_rows::A11yRows::from_values(|_| None).message(),
            SMessage::BrowserA11yPrefs { reduce_motion: false, ref contrast, forced_colors: false } if contrast == "no-preference"
        ));

        use a11y_rows::FocusStop::{Address, Page};
        assert_eq!(a11y_rows::f6_step(Some(Page), false), Address);
        assert_eq!(a11y_rows::f6_step(Some(Address), false), Page);
        assert_eq!(a11y_rows::f6_step(None, true), Page);
}

    /// AETHERMACGPU-DAMAGE (SR320): two frames of a real engine that differ in one row blit as that row alone (the
    /// shell's `Tab::blit` path: `present_rgba` through `SurfaceDamage`), and the saving is the frame's height.
    #[test]
    fn aethermacgpudamage_one_row_kat() {
        let mut engine = AetherEngine::new();
        engine.load_html("about:blank", "<html><body><p>damage</p></body></html>", true);
        let _ = engine.render_frame();
        let mut sent = quartzite::tetra::SurfaceDamage::default();
        let (w, h, first) = engine.present_rgba();
        let Some(SMessage::SurfaceBlit { damage: None, pixels, .. }) = sent.frame("viewport", w, h, first) else { panic!("first blit is whole") };
        let whole = pixels.len();
        assert_eq!(whole, (w * h * 4) as usize);
        let y = h / 2;
        let at = ((y * w + 3) * 4) as usize;
        engine.surface[at] ^= 0xFF; // one pixel of row y
        let (w2, h2, second) = engine.present_rgba();
        assert_eq!((w2, h2), (w, h));
        let Some(SMessage::SurfaceBlit { damage, pixels, width, height, .. }) = sent.frame("viewport", w2, h2, second.clone()) else { panic!("a changed frame blits") };
        assert_eq!((width, height), (w, h));
        assert_eq!(damage, Some(vec![(0, y, w, 1)]));
        let stride = (w * 4) as usize;
        assert_eq!(pixels, second[y as usize * stride..(y as usize + 1) * stride]);
        assert_eq!(whole / pixels.len(), h as usize, "one row instead of {h}");
        assert!(sent.frame("viewport", w2, h2, second).is_none(), "an identical frame sends nothing");
    }

    /// AETHERMACGPU-PRESENTRECTS / -SCROLL (SR351): the shell's `Tab::blit` chain on a real engine at zoom 100 and 200: a
    /// viewport scroll blits as the copy pair plus the band's rows only (under a quarter of the frame), converted into
    /// the kept frame, and a receiver applying it (`tetra::surface_apply`) to the frame it held ends on `present_rgba`'s
    /// whole new frame; a following rect blit does too.
    #[test]
    fn presentrects_scroll_chain_kat() {
        let html = r#"<html><body style="margin:0"><div style="height:3000px;background:linear-gradient(red,blue)"></div>
            <p style="position:absolute;top:30px;left:10px">scroll</p></body></html>"#;
        for (zoom, device, dy) in [(100u32, (300u32, 200u32), -40), (200, (600, 400), -80)] {
            let mut engine = AetherEngine::new();
            engine.set_device_size(device.0, device.1);
            engine.set_zoom_pct(zoom);
            engine.load_html("file:///page/index.html", html, true);
            let damages = engine.render_frame();
            let mut sent = quartzite::tetra::SurfaceDamage::default();
            let mut painted = aether::render::PresentMark::default();
            let mut blit = |engine: &AetherEngine, damages: &[(u32, u32, u32, u32)]| {
                let (rects, scroll) = aether::render::present_scroll(engine, damages, &mut painted);
                let (w, h) = engine.device_size();
                sent.present("viewport", w, h, &rects, scroll, |f, l| engine.present_rects(f, l), || engine.present_rgba())
            };
            let Some(SMessage::SurfaceBlit { damage: None, pixels, .. }) = blit(&engine, &damages) else { panic!("first blit whole") };
            let mut rx = pixels;
            engine.handle_event(aether::api::events::Event::Scroll(0.0, 40.0));
            let damages = engine.render_frame();
            let Some(SMessage::SurfaceBlit { damage: Some(list), pixels, scroll, width, height, .. }) = blit(&engine, &damages) else {
                panic!("zoom {zoom}: a scroll blit")
            };
            assert_eq!(scroll, Some((0, dy)), "zoom {zoom}: the pair");
            assert!(pixels.len() * 4 < rx.len(), "zoom {zoom}: the band, not the frame ({} of {})", pixels.len(), rx.len());
            assert!(quartzite::tetra::surface_apply(&mut rx, width, height, &list, &pixels, scroll));
            assert_eq!(rx, engine.present_rgba().2, "zoom {zoom}: the receiver's frame is the new frame");
            engine.damage_rects.push((20, 20, 10, 10));
            let damages = engine.render_frame();
            let Some(SMessage::SurfaceBlit { damage: Some(list), pixels, scroll: None, width, height, .. }) = blit(&engine, &damages) else {
                panic!("zoom {zoom}: a rect blit")
            };
            assert!(quartzite::tetra::surface_apply(&mut rx, width, height, &list, &pixels, None));
            assert_eq!(rx, engine.present_rgba().2, "zoom {zoom}: still the frame");
        }
    }

    /// AETHERSURFACEHEIGHT (SR411): the page surface's ONE scale, through the shell's own chain on a fake 1000x800-pt
    /// view at backing scale 2 (no AppKit: the arithmetic is `quartzite::platforms::page_geometry`'s, which the AppKit
    /// face's `fire_resize` and `sync_metal_layer` read): the viewport the face sends is the points, the engine's device
    /// and CSS viewport are 1000x800, the frame and the blit are 1000x800, the quad covers the view and only the
    /// drawable is 2000x1600; a pixel-sized frame (top-left quarter) and a half-height frame are both flagged; zoom 200
    /// keeps the device and halves the CSS viewport (the engine's one scale is zoom).
    #[test]
    fn surfaceheight_one_scale_chain_kat() {
        let view = (1000.0, 800.0);
        let probe = quartzite::platforms::page_geometry(view, 2.0, (0, 0));
        assert_eq!(probe.viewport, (1000, 800), "BrowserResize carries the view in points");
        let mut engine = AetherEngine::new();
        engine.set_device_size(probe.viewport.0, probe.viewport.1); // as `Tab::fit_page` does with the pane closed
        engine.load_html("about:blank", "<html><body><p>surface</p></body></html>", true);
        let _ = engine.render_frame();
        assert_eq!(engine.device_size(), (1000, 800));
        assert_eq!((engine.width, engine.height), (1000, 800), "CSS viewport = points at zoom 100");
        let (w, h, frame) = engine.present_rgba();
        assert_eq!((w, h), (1000, 800));
        let mut sent = quartzite::tetra::SurfaceDamage::default();
        let Some(SMessage::SurfaceBlit { width, height, damage: None, .. }) = sent.frame("viewport", w, h, frame) else { panic!("first blit is whole") };
        assert_eq!((width, height), (1000, 800), "texture = the blit");
        let g = quartzite::platforms::page_geometry(view, 2.0, (width, height));
        assert!(g.covers(), "{}", g.witness());
        assert_eq!(g.drawable, (2000, 1600), "the backing scale enters only at the drawable");
        assert_eq!(g.witness(), "view=1000x800pt scale=2 viewport=1000x800 frame=1000x800 drawable=2000x1600px covers=yes");
        // The two wrong shapes: a pixel-sized frame shows the top-left quarter; a half-height frame stops mid-view.
        let px = quartzite::platforms::page_geometry(view, 2.0, (2000, 1600));
        assert_eq!(px.quad, Some([-1.0, 1.0, 3.0, -3.0]));
        assert!(!px.covers());
        let half = quartzite::platforms::page_geometry(view, 2.0, (1000, 400));
        assert_eq!(half.quad, Some([-1.0, 1.0, 1.0, 0.0]));
        assert!(half.witness().ends_with("covers=no"));
        // Zoom 200 on the same view: the device stays the points, the CSS viewport halves, the frame stays the device.
        engine.set_zoom_pct(200);
        let _ = engine.render_frame();
        assert_eq!(engine.device_size(), (1000, 800));
        assert_eq!((engine.width, engine.height), (500, 400));
        let (zw, zh, _) = engine.present_rgba();
        assert!(quartzite::platforms::page_geometry(view, 2.0, (zw, zh)).covers());
    }
}

/// AETHERMAC (SR196): every face opens the first argument that is not a flag as the first page
/// (`cargo run -p aether-shell --features macos -- https://example.com`), through the same `OpenDocument` the
/// omnibox fires. The coordinator subscribed before this fires, so its first tab receives it. AETHERMACCHROME
/// (SR205): the GTK face too, since its `Backend::run` hands GApplication no argv (`run_with_args`).
fn start_url(bus: &Synapse) {
    if let Some(url) = std::env::args().skip(1).find(|a| !a.starts_with('-')) {
        bus.fire(SMessage::OpenDocument { url });
    }
}

#[cfg(test)]
mod surface_resend; #[cfg(test)] mod frame_copy; // SR1888
