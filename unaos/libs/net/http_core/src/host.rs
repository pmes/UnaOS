//! The host transport (feature `host`, std): HTTP/1.1 over a std `TcpStream`, plain for `http://` and under
//! UnaOS's own TLS 1.3 / 1.2 (`tls_core`, crypto from CRYPTOCORE) for `https://`, every certificate verified against
//! a PEM trust store at the system clock and the host name matched (RFC 6125) — the same verifier VEINTLS runs
//! on the metal. ALPN offers `h2` first, then `http/1.1` (AETHERCACHE, SR88). HTTP CONNECT proxies
//! (`HTTPS_PROXY`/`HTTP_PROXY`, `NO_PROXY`) are honoured as every other client on the machine honours them.
//!
//! Threading: `tls_core`'s client borrows a provider that is not `Sync`, so a TLS connection cannot change
//! threads. Each connection therefore OWNS a thread: it connects, handshakes, serves one exchange at a time
//! from a job channel, and parks in the [`Agent`]'s pool between exchanges (keep-alive, RFC 9112 §9.3) until
//! it idles out. Response events (head, body chunks, end) go back through an [`EventSink`] — a std channel for
//! the blocking API here, a tokio channel in `gneiss_pal::api::http`. Content codings are decoded on that
//! thread as the body arrives (pixel_core's inflater over the live body).
//!
//! HTTP/2 (RFC 9113) is the default for `https://`: one connection per origin carries every concurrent request
//! as its own stream. An `h2` connection stays in the pool while it serves (a dispatcher hands it a job without
//! taking it out); its thread admits jobs from the channel, opens streams up to the peer's
//! SETTINGS_MAX_CONCURRENT_STREAMS, and reads ONE frame at a time only when bytes wait (a frame already
//! buffered, decrypted plaintext pending, or a `peek` on the socket within [`MUX_POLL`]) so a new job is
//! admitted while other streams are idle. The socket under TLS is read record by record ([`RecordBound`]),
//! so `tls_core` never holds a whole record the `peek` cannot see. A burst of requests to an origin whose
//! connection is still handshaking WAITS for it (coalescing): if ALPN says `h2` they all become its streams,
//! otherwise each gets its own HTTP/1.1 connection as before. GOAWAY / REFUSED_STREAM: unprocessed streams are
//! retried on a new connection; `Alt-Svc` is ignored. A gzip/deflate/br body on an h2 stream is decoded as it
//! arrives on a decoder thread of its own ([`DecodeSink`], NETDEBT SR97).
//!
//! Trust: `AgentConfig::trust`, else `$SSL_CERT_FILE` (the convention OpenSSL, curl and rustls-native follow),
//! else UnaOS's staged Mozilla bundle `system/trust/roots.pem` when present, else the distribution bundle.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tls_core::cryptocore_provider::CryptoCoreProvider;
use tls_core::x509::verify::{Clock, TrustStore, WebPkiVerifier};
use tls_core::{Client as TlsClient, ClientConfig, TlsError};

use crate::conn::{Conn, Error, Transport};
use crate::cookie::CookieJar;
use crate::encoding::{self, Coding};
use crate::h1::{self, BodyDecoder, Framing, H1Error, ResponseHead};
use crate::headers::Headers;
use crate::redirect::{self, MAX_REDIRECTS};
use crate::url::{Host, Url};

// ---------------------------------------------------------------- clock and trust

/// Wall-clock seconds for certificate validity.
pub struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> i64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
    }
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
    }
}

// ---------------------------------------------------------------- TLS 1.3 tickets (TLSCORE2)

/// TLS 1.3 session tickets (tls_core's `TicketStore` seam, TLSCORE2 / SR58) shared by every connection thread of
/// an [`Agent`] — and by every Agent holding the same `Arc` — so a NEW connection to a host this process (or, with
/// [`SharedTicketStore::file`], an earlier process) already talked to resumes with PSK + (EC)DHE instead of a full
/// handshake. Each ticket is used once; at most 4 are kept per host. The file holds resumption PSKs: it is written
/// 0600, atomically (temp + rename).
pub struct SharedTicketStore {
    inner: Mutex<Vec<tls_core::resumption::Ticket>>,
    path: Option<std::path::PathBuf>,
}

const TICKET_FILE_MAGIC: &[u8; 4] = b"UTKS";
const TICKETS_PER_HOST: usize = 4;

impl SharedTicketStore {
    /// In memory only (the [`AgentConfig`] default).
    pub fn memory() -> Self {
        SharedTicketStore { inner: Mutex::new(Vec::new()), path: None }
    }

    /// Backed by `path`: loaded now (a missing or malformed file is an empty store), rewritten on every change.
    pub fn file(path: impl Into<std::path::PathBuf>) -> Self {
        let path = path.into();
        let mut v = Vec::new();
        if let Ok(b) = std::fs::read(&path) {
            if b.len() >= 4 && &b[..4] == TICKET_FILE_MAGIC {
                let mut at = 4;
                while at + 4 <= b.len() {
                    let n = u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize;
                    at += 4;
                    let Some(rec) = b.get(at..at + n) else { break };
                    if let Some(t) = tls_core::resumption::Ticket::from_bytes(rec) {
                        v.push(t);
                    }
                    at += n;
                }
            }
        }
        SharedTicketStore { inner: Mutex::new(v), path: Some(path) }
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|v| v.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn save(&self, v: &[tls_core::resumption::Ticket]) {
        let Some(path) = &self.path else { return };
        let now = SystemClock.now_ms();
        let mut out = TICKET_FILE_MAGIC.to_vec();
        for t in v.iter().filter(|t| t.usable_at(now)) {
            let b = t.to_bytes();
            out.extend_from_slice(&(b.len() as u32).to_be_bytes());
            out.extend_from_slice(&b);
        }
        let tmp = path.with_extension("tmp");
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        if let Ok(mut f) = opts.open(&tmp) {
            if f.write_all(&out).is_ok() && f.sync_all().is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }
}

impl tls_core::resumption::TicketStore for SharedTicketStore {
    fn put(&self, ticket: tls_core::resumption::Ticket) {
        let Ok(mut v) = self.inner.lock() else { return };
        let host = ticket.server_name.clone();
        v.insert(0, ticket);
        let mut seen = 0;
        v.retain(|t| {
            if t.server_name != host {
                return true;
            }
            seen += 1;
            seen <= TICKETS_PER_HOST
        });
        self.save(&v);
    }
    fn take(&self, server_name: &str) -> Option<tls_core::resumption::Ticket> {
        let mut v = self.inner.lock().ok()?;
        let i = v.iter().position(|t| t.server_name == server_name)?;
        let t = v.remove(i);
        self.save(&v);
        Some(t)
    }
}

/// Where the trust anchors come from.
#[derive(Clone)]
pub enum Trust {
    /// `$SSL_CERT_FILE`, else UnaOS's `system/trust/roots.pem`, else the distribution bundle.
    System,
    /// A PEM bundle at this path.
    PemFile(String),
    /// An already-parsed store.
    Store(Arc<TrustStore>),
}

const DISTRO_BUNDLES: [&str; 5] = [
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/ca-bundle.pem",
    "/etc/ssl/cert.pem",
    "/usr/local/etc/openssl/cert.pem",
];

fn load_pem(path: &str) -> Result<Arc<TrustStore>, Error> {
    let text = std::fs::read_to_string(path).map_err(|e| Error::Tls(format!("trust bundle {path}: {e}")))?;
    let (store, report) = TrustStore::from_pem(&text);
    if report.loaded == 0 {
        return Err(Error::Tls(format!("trust bundle {path}: no certificates")));
    }
    Ok(Arc::new(store))
}

/// The system trust store, parsed once per process. Returns the store and the file it came from.
pub fn system_trust() -> Result<(Arc<TrustStore>, String), Error> {
    static SYS: OnceLock<Result<(Arc<TrustStore>, String), Error>> = OnceLock::new();
    SYS.get_or_init(|| {
        let mut candidates: Vec<String> = Vec::new();
        if let Ok(p) = std::env::var("SSL_CERT_FILE") {
            candidates.push(p);
        }
        if let Ok(p) = std::env::var("UNAOS_TRUST_BUNDLE") {
            candidates.insert(0, p);
        }
        for base in [std::env::var("UNAOS_ROOT").ok(), Some(String::from("."))].into_iter().flatten() {
            candidates.push(format!("{base}/system/trust/roots.pem"));
        }
        candidates.extend(DISTRO_BUNDLES.iter().map(|s| s.to_string()));
        for c in candidates {
            if std::path::Path::new(&c).is_file() {
                if let Ok(s) = load_pem(&c) {
                    return Ok((with_staged_extras(s, &c), c));
                }
            }
        }
        Err(Error::Tls("no trust bundle found (set SSL_CERT_FILE)".into()))
    })
    .clone()
}

/// CTCORE (SR60): beside a staged `system/trust/roots.pem`, the CCADB intermediate pool `inters.pem` (pinned by
/// `inters.pem.sha256`) and the CT log list.
fn with_staged_extras(store: Arc<TrustStore>, roots_path: &str) -> Arc<TrustStore> {
    let mut store = store;
    if let Some(dir) = roots_path.strip_suffix("roots.pem").filter(|_| roots_path.ends_with("system/trust/roots.pem")) {
        let inters = format!("{dir}inters.pem");
        if let (Ok(text), Ok(pin)) = (std::fs::read(&inters), std::fs::read_to_string(format!("{inters}.sha256"))) {
            let p = CryptoCoreProvider::new();
            let have: String = tls_core::CryptoProvider::hash(&p, tls_core::crypto::HashAlg::Sha256, &[&text]).as_bytes().iter().map(|b| format!("{b:02x}")).collect();
            if pin.split_whitespace().next() == Some(have.as_str()) {
                let mut s = (*store).clone();
                s.add_intermediates_pem(&String::from_utf8_lossy(&text));
                store = Arc::new(s);
            }
        }
    }
    with_ct_logs(store, roots_path)
}

/// CTCORE (SR60): attach a CT log list to the store — `$UNAOS_CT_LOGS`, else `ctlogs.jsn` beside a staged
/// `system/trust/roots.pem` (checked against its `ctlogs.jsn.sha256` pin). `$UNAOS_CT=strict` refuses chains that
/// miss Chrome's CT policy; otherwise the verdict is only reported (`Negotiated::ct`). No list → `ct=off`.
fn with_ct_logs(store: Arc<TrustStore>, roots_path: &str) -> Arc<TrustStore> {
    let path = std::env::var("UNAOS_CT_LOGS").ok().or_else(|| {
        roots_path.strip_suffix("roots.pem").filter(|_| roots_path.ends_with("system/trust/roots.pem")).map(|d| format!("{d}ctlogs.jsn"))
    });
    let Some(path) = path else { return store };
    let Ok(bytes) = std::fs::read(&path) else { return store };
    let p = CryptoCoreProvider::new();
    let pin = std::fs::read_to_string(format!("{path}.sha256")).ok();
    let have: String = tls_core::CryptoProvider::hash(&p, tls_core::crypto::HashAlg::Sha256, &[&bytes]).as_bytes().iter().map(|b| format!("{b:02x}")).collect();
    if pin.as_deref().and_then(|p| p.split_whitespace().next()).is_some_and(|p| p != have) {
        return store; // a list that is not the pinned one is not used
    }
    let Ok(list) = tls_core::ct::LogList::parse_v3(&p, &bytes, tls_core::ct::LIST_GOOGLE) else { return store };
    let mode = if std::env::var("UNAOS_CT").as_deref() == Ok("strict") { tls_core::ct::CtMode::Strict } else { tls_core::ct::CtMode::Report };
    let mut s = (*store).clone();
    s.ct = Some(tls_core::ct::CtConfig { list, mode });
    Arc::new(s)
}

fn resolve_trust(t: &Trust) -> Result<Arc<TrustStore>, Error> {
    match t {
        Trust::System => system_trust().map(|(s, _)| s),
        Trust::PemFile(p) => load_pem(p),
        Trust::Store(s) => Ok(s.clone()),
    }
}

/// tls_core's failure as a stable reason (the same words VEINTLS reports on the metal).
pub fn describe_tls(e: &TlsError) -> String {
    use tls_core::error::CertError;
    match e {
        TlsError::Certificate(CertError::UnknownIssuer) => "cert-unknown-issuer".into(),
        TlsError::Certificate(CertError::NameMismatch) => "cert-name-mismatch".into(),
        TlsError::Certificate(CertError::Expired) => "cert-expired".into(),
        TlsError::Certificate(CertError::NotYetValid) => "cert-not-yet-valid".into(),
        TlsError::Transport => "transport".into(),
        TlsError::UnexpectedEof => "unexpected-eof".into(),
        other => format!("{other:?}"),
    }
}

// ---------------------------------------------------------------- proxies

/// Proxy selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxyMode {
    /// `HTTPS_PROXY`/`https_proxy` for https, `HTTP_PROXY`/`http_proxy` for http, minus `NO_PROXY`.
    Env,
    None,
    /// Always this proxy (`http://host:port`).
    Fixed(String),
}

fn env_any(names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty()))
}

fn ipv4_of(s: &str) -> Option<u32> {
    s.parse::<std::net::Ipv4Addr>().ok().map(u32::from)
}

/// `NO_PROXY` matching: `*`, exact names, `.suffix` / `suffix` domain suffixes, `*.suffix`, IPv4 CIDR blocks.
pub fn no_proxy_matches(list: &str, host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    for raw in list.split(',') {
        let e = raw.trim().to_ascii_lowercase();
        if e.is_empty() {
            continue;
        }
        if e == "*" || e == host {
            return true;
        }
        if let Some((net, bits)) = e.split_once('/') {
            if let (Some(n), Ok(b), Some(h)) = (ipv4_of(net), bits.parse::<u32>(), ipv4_of(&host)) {
                let mask = if b == 0 { 0 } else { u32::MAX << (32 - b.min(32)) };
                if n & mask == h & mask {
                    return true;
                }
            }
            continue;
        }
        let suffix = e.trim_start_matches("*.").trim_start_matches('.');
        if host == suffix || host.ends_with(&format!(".{suffix}")) {
            return true;
        }
    }
    false
}

fn proxy_for(mode: &ProxyMode, url: &Url) -> Option<(String, u16)> {
    let p = match mode {
        ProxyMode::None => return None,
        ProxyMode::Fixed(p) => p.clone(),
        ProxyMode::Env => {
            let host = url.hostname();
            if let Some(np) = env_any(&["NO_PROXY", "no_proxy"]) {
                if no_proxy_matches(&np, &host) {
                    return None;
                }
            }
            if url.scheme() == "https" {
                env_any(&["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"])?
            } else {
                env_any(&["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"])?
            }
        }
    };
    let pu = Url::parse(&p).or_else(|_| Url::parse(&format!("http://{p}"))).ok()?;
    if pu.scheme() != "http" {
        return None; // https:// and socks proxies are not spoken
    }
    Some((pu.hostname(), pu.port_or_default().unwrap_or(80)))
}

// ---------------------------------------------------------------- transports

/// AETHERWSS (SR77): the upgraded-connection API ([`Agent::upgrade`]) — the 101 stream as one `Read + Write + Send`.
mod upgrade;
pub use upgrade::Upgraded;

/// A std socket as a byte transport, remembering why it failed.
struct Tcp {
    s: TcpStream,
    last: Option<Error>,
    /// Under TLS: reads stop at record boundaries (see [`RecordBound`]).
    rec: Option<RecordBound>,
}

/// TLS record framing (RFC 8446 §5.1: a 5-byte header whose last two bytes are the length) tracked under
/// `tls_core`, so a read never hands it bytes past the record it is assembling. After `recv` returns, the
/// library therefore buffers nothing undelivered, and a `peek` on the socket tells the h2 loop truthfully
/// whether a frame can be read without waiting.
#[derive(Default)]
struct RecordBound {
    hdr: [u8; 5],
    got: usize,
    left: usize,
}

impl RecordBound {
    /// How many bytes the next read may take.
    fn limit(&self, want: usize) -> usize {
        if self.left > 0 { want.min(self.left) } else { want.min(5 - self.got) }
    }
    fn account(&mut self, b: &[u8]) {
        let mut b = b;
        while !b.is_empty() {
            if self.left > 0 {
                let n = b.len().min(self.left);
                self.left -= n;
                b = &b[n..];
            } else {
                let n = b.len().min(5 - self.got);
                self.hdr[self.got..self.got + n].copy_from_slice(&b[..n]);
                self.got += n;
                b = &b[n..];
                if self.got == 5 {
                    self.got = 0;
                    self.left = u16::from_be_bytes([self.hdr[3], self.hdr[4]]) as usize;
                }
            }
        }
    }
}

fn io_err(e: std::io::Error) -> Error {
    match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => Error::Timeout,
        _ => Error::Io(e.to_string()),
    }
}

impl Transport for Tcp {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        self.s.read(buf).map_err(io_err)
    }
    fn write_all(&mut self, data: &[u8]) -> Result<(), Error> {
        self.s.write_all(data).map_err(io_err)
    }
}

impl tls_core::Transport for Tcp {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, TlsError> {
        let n = match &self.rec {
            Some(r) => r.limit(buf.len()),
            None => buf.len(),
        };
        let got = self.s.read(&mut buf[..n]).map_err(|e| {
            self.last = Some(io_err(e));
            TlsError::Transport
        })?;
        if let Some(r) = &mut self.rec {
            r.account(&buf[..got]);
        }
        Ok(got)
    }
    fn write_all(&mut self, data: &[u8]) -> Result<(), TlsError> {
        self.s.write_all(data).map_err(|e| {
            self.last = Some(io_err(e));
            TlsError::Transport
        })
    }
}

/// A TLS session as a byte transport for the HTTP layer.
struct Tls<'a> {
    c: TlsClient<'a, Tcp>,
    pending: Vec<u8>,
    pos: usize,
}

impl Tls<'_> {
    /// Decrypted application data not yet handed to the HTTP layer.
    fn has_pending(&self) -> bool {
        self.pos < self.pending.len()
    }
    fn err(&mut self, e: TlsError) -> Error {
        match (e, self.c.transport_mut().last.take()) {
            (TlsError::Transport, Some(io)) => io,
            (e, _) => Error::Tls(describe_tls(&e)),
        }
    }
}

impl Transport for Tls<'_> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Error> {
        while self.pos >= self.pending.len() {
            match self.c.recv() {
                Ok(Some(d)) => {
                    self.pending = d;
                    self.pos = 0;
                }
                Ok(None) => return Ok(0),
                // A peer that closes TCP without close_notify: an EOF to the HTTP framing, which still refuses
                // a truncated length-delimited or chunked body.
                Err(TlsError::UnexpectedEof) => return Ok(0),
                Err(e) => return Err(self.err(e)),
            }
        }
        let n = buf.len().min(self.pending.len() - self.pos);
        buf[..n].copy_from_slice(&self.pending[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
    fn write_all(&mut self, data: &[u8]) -> Result<(), Error> {
        self.c.send(data).map_err(|e| self.err(e))
    }
}

// ---------------------------------------------------------------- jobs and events

/// What a connection thread reports for one exchange.
#[derive(Debug)]
pub enum Event {
    Head(ResponseHead),
    Data(Vec<u8>),
    End(Result<(), Error>),
}

/// Where a connection thread sends events. `false` = the receiver is gone (the exchange is abandoned).
pub trait EventSink: Send {
    fn send(&mut self, ev: Event) -> bool;
    /// NETDEBT (SR97): send without waiting — an h2 connection serves many streams on one thread and must not
    /// block on one slow reader. `Full` hands the event back to be offered again. Default: the blocking `send`
    /// (a sink that cannot tell is never full).
    fn try_send(&mut self, ev: Event) -> TrySend {
        if self.send(ev) { TrySend::Sent } else { TrySend::Gone }
    }
    /// NETDEBT (SR97): the TLS peer of the connection that is about to answer this exchange, told before its
    /// `Head` (again if the job moves to another connection). Default: ignored. [`WithPeer`] keeps it.
    fn peer(&mut self, _chain: &Arc<PeerChain>) {}
}

/// NETDEBT (SR97): what the TLS handshake of a response's connection established about the server — the
/// certificate chain for a page-info view (gneiss_pal `Response::peer_chain`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerChain {
    /// DER certificates as the server sent them, leaf first. Empty when the session was resumed from a ticket
    /// (no Certificate message; the chain was verified on the connection that issued the ticket).
    pub certs: Vec<Vec<u8>>,
    pub resumed: bool,
    /// 0x0304 (TLS 1.3) or 0x0303 (TLS 1.2).
    pub tls_version: u16,
}

impl PeerChain {
    fn of<T: tls_core::Transport>(c: &TlsClient<'_, T>) -> Arc<PeerChain> {
        let n = c.negotiated();
        Arc::new(PeerChain { certs: n.peer_chain.clone(), resumed: n.resumed, tls_version: n.version })
    }
}

/// Where a [`WithPeer`] sink leaves the peer it was told about.
pub type PeerSlot = Arc<Mutex<Option<Arc<PeerChain>>>>;

/// Any sink, plus a [`PeerSlot`] the connection fills with the answering connection's [`PeerChain`].
pub struct WithPeer<S: EventSink> {
    pub inner: S,
    pub slot: PeerSlot,
}

impl<S: EventSink> WithPeer<S> {
    pub fn new(inner: S, slot: PeerSlot) -> Self {
        WithPeer { inner, slot }
    }
}

impl<S: EventSink> EventSink for WithPeer<S> {
    fn send(&mut self, ev: Event) -> bool {
        self.inner.send(ev)
    }
    fn try_send(&mut self, ev: Event) -> TrySend {
        self.inner.try_send(ev)
    }
    fn peer(&mut self, chain: &Arc<PeerChain>) {
        if let Ok(mut s) = self.slot.lock() {
            *s = Some(chain.clone());
        }
        self.inner.peer(chain);
    }
}

/// What [`EventSink::try_send`] did.
#[derive(Debug)]
pub enum TrySend {
    Sent,
    /// The receiver has no room now: the event, to offer again later.
    Full(Event),
    /// The receiver is gone (the exchange is abandoned).
    Gone,
}

impl EventSink for SyncSender<Event> {
    fn send(&mut self, ev: Event) -> bool {
        SyncSender::send(self, ev).is_ok()
    }
    fn try_send(&mut self, ev: Event) -> TrySend {
        match SyncSender::try_send(self, ev) {
            Ok(()) => TrySend::Sent,
            Err(mpsc::TrySendError::Full(ev)) => TrySend::Full(ev),
            Err(mpsc::TrySendError::Disconnected(_)) => TrySend::Gone,
        }
    }
}

/// One hop as the connection thread executes it.
pub struct Job {
    pub method: String,
    pub url: Url,
    pub headers: Headers,
    pub body: Arc<Vec<u8>>,
    /// Decode gzip/deflate bodies (and drop Content-Encoding/Content-Length from the head).
    pub decode: bool,
    /// Read and discard the body of a redirect that carries a Location (the dispatcher follows it).
    pub discard_redirect_body: bool,
    pub sink: Box<dyn EventSink>,
    /// [`Request::at`].
    at: Vec<SocketAddr>,
    /// Times this job was handed to another connection (a stale keep-alive, a refused h2 stream).
    retries: u8,
}

/// After this many re-dispatches a job goes to a brand-new connection (never a parked one) or fails.
const MAX_RETRIES: u8 = 3;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct PoolKey {
    scheme: String,
    host: String,
    port: u16,
    proxy: Option<(String, u16)>,
    /// [`Request::at`]: a connection made to other addresses serves nobody who looked at these.
    at: Vec<SocketAddr>,
}

impl PoolKey {
    /// Of a request to connect to `at` only.
    fn at(mut self, at: &[SocketAddr]) -> PoolKey {
        if self.proxy.is_none() {
            self.at = at.to_vec();
        }
        self
    }

    /// The addresses its host has.
    fn pins(&self, cfg: &AgentConfig) -> Vec<(String, SocketAddr)> {
        if self.at.is_empty() {
            return cfg.resolve.clone();
        }
        let bare = self.host.trim_start_matches('[').trim_end_matches(']');
        self.at.iter().map(|a| (bare.to_string(), *a)).collect()
    }
}

struct Idle {
    id: u64,
    tx: Sender<Job>,
    /// An h2 connection: it takes every job for its origin and stays parked while it serves.
    mux: bool,
}

/// Agent configuration.
#[derive(Clone)]
pub struct AgentConfig {
    /// Per-read/-write socket timeout (the whole exchange may take longer while bytes keep flowing).
    pub timeout: Option<Duration>,
    pub connect_timeout: Duration,
    /// How long a parked connection waits for its next exchange.
    pub idle_timeout: Duration,
    pub user_agent: Option<String>,
    /// 0 = do not follow redirects.
    pub max_redirects: usize,
    pub decode: bool,
    pub trust: Trust,
    pub proxy: ProxyMode,
    pub cookies: Option<Arc<Mutex<CookieJar>>>,
    /// ALPN protocols offered, in preference order (default `h2`, then `http/1.1`).
    pub alpn: Vec<Vec<u8>>,
    /// Name → address overrides consulted before DNS (curl's `--resolve`): tests, split-horizon setups.
    pub resolve: Vec<(String, SocketAddr)>,
    /// TLS 1.3 resumption tickets (TLSCORE2). Default: an in-memory store per Agent; `None` turns resumption off;
    /// [`SharedTicketStore::file`] persists them across processes.
    pub tickets: Option<Arc<SharedTicketStore>>,
    /// CTCORE (SR60): when a server omits an intermediate, fetch the certificate's authorityInfoAccess
    /// caIssuers URI (http:// only — never https, which could recurse) through a fresh Agent with this one's
    /// proxy and resolve settings, at most 4 per handshake, 64 KiB each (tls_core::x509::aia). Default on.
    pub aia: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        AgentConfig {
            timeout: Some(Duration::from_secs(300)),
            connect_timeout: Duration::from_secs(30),
            idle_timeout: Duration::from_secs(60),
            user_agent: None,
            max_redirects: MAX_REDIRECTS,
            decode: true,
            trust: Trust::System,
            proxy: ProxyMode::Env,
            cookies: None,
            alpn: vec![b"h2".to_vec(), b"http/1.1".to_vec()],
            resolve: Vec::new(),
            tickets: Some(Arc::new(SharedTicketStore::memory())),
            aia: true,
        }
    }
}

/// The host's caIssuers fetcher (tls_core::x509::aia::IssuerFetcher) over http_core itself.
pub struct HttpIssuerFetcher {
    agent: Agent,
}

/// The largest caIssuers body accepted (a certificate or a small certs-only CMS bundle).
pub const AIA_MAX_BYTES: usize = 64 * 1024;

impl HttpIssuerFetcher {
    pub fn new(cfg: &AgentConfig) -> Self {
        HttpIssuerFetcher {
            agent: Agent::new(AgentConfig {
                timeout: Some(Duration::from_secs(10)),
                connect_timeout: Duration::from_secs(10),
                max_redirects: 2,
                proxy: cfg.proxy.clone(),
                resolve: cfg.resolve.clone(),
                user_agent: cfg.user_agent.clone(),
                tickets: None,
                aia: false,
                ..Default::default()
            }),
        }
    }
}

impl tls_core::x509::aia::IssuerFetcher for HttpIssuerFetcher {
    fn fetch(&self, uri: &str) -> Option<Vec<u8>> {
        if !uri.starts_with("http://") {
            return None;
        }
        let mut r = self.agent.get(uri).ok()?;
        if r.status() != 200 {
            return None;
        }
        let mut body = Vec::new();
        while let Some(c) = r.chunk().ok()? {
            body.extend_from_slice(&c);
            if body.len() > AIA_MAX_BYTES {
                return None;
            }
        }
        Some(body)
    }
}

struct Inner {
    cfg: AgentConfig,
    pool: Mutex<HashMap<PoolKey, Vec<Idle>>>,
    next_id: Mutex<u64>,
    /// Origins whose (h2-offering) connection is still handshaking, with the jobs waiting to learn its ALPN.
    connecting: Mutex<HashMap<PoolKey, Vec<Job>>>,
    /// Origins that answered ALPN with HTTP/1.1: a burst to them no longer waits on a handshake.
    h1_origins: Mutex<std::collections::HashSet<PoolKey>>,
    /// NETDEBT (SR97): HTTP/1.1 connection threads per origin and the jobs waiting for one
    /// ([`MAX_H1_PER_ORIGIN`]). Lock order: `connecting`, then `h1_slots`, then `pool`.
    h1_slots: Mutex<HashMap<PoolKey, H1Slots>>,
}

/// NETDEBT (SR97): at most [`MAX_H1_PER_ORIGIN`] HTTP/1.1 connections per origin at once. A request beyond it
/// waits for one of them to finish an exchange (it is served next on that connection) or to close (a new connection
/// is opened for it). NETDEBT2 (SR113): the constant lives in the no_std [`crate::conn`] so AETHER.ELF's pool reads
/// the SAME limit; re-exported here so `host::MAX_H1_PER_ORIGIN` still names it.
pub use crate::conn::MAX_H1_PER_ORIGIN;

#[derive(Default)]
struct H1Slots {
    /// Connection threads that hold a slot (dialling, handshaking, serving or parked).
    live: usize,
    waiting: alloc::collections::VecDeque<Job>,
}

/// What [`Agent::admit`] decided for a job that needs a new connection.
enum Admit {
    /// A slot is taken: spawn the connection.
    Spawn(Job),
    /// At the cap, but a parked connection is free: hand it the job.
    Idle(Sender<Job>, Job),
    /// At the cap: the job waits for a slot.
    Queued,
}

/// The slot a connection thread holds; released when the thread ends or its connection turns out to be h2.
/// A waiting job inherits a released slot on a connection of its own.
struct H1Slot {
    inner: Arc<Inner>,
    key: PoolKey,
    held: bool,
}

impl H1Slot {
    fn release(&mut self) {
        if !self.held {
            return;
        }
        self.held = false;
        let next = self.inner.h1_slots.lock().ok().and_then(|mut m| {
            let e = m.get_mut(&self.key)?;
            match e.waiting.pop_front() {
                Some(j) => Some(j), // the slot passes to it: `live` unchanged
                None => {
                    e.live = e.live.saturating_sub(1);
                    if e.live == 0 {
                        m.remove(&self.key);
                    }
                    None
                }
            }
        });
        if let Some(j) = next {
            spawn_connection(self.inner.clone(), self.key.clone(), j, false);
        }
    }
}

impl Drop for H1Slot {
    fn drop(&mut self) {
        self.release();
    }
}

/// A connection thread for `job` that already owns a slot for `key`.
fn spawn_connection(inner: Arc<Inner>, key: PoolKey, job: Job, owns_coalesce: bool) {
    let id = {
        let mut n = inner.next_id.lock().unwrap();
        *n += 1;
        *n
    };
    let slot = H1Slot { inner: inner.clone(), key: key.clone(), held: true };
    std::thread::Builder::new()
        .name(format!("http-conn-{id}"))
        .spawn(move || connection_thread(inner, key, id, job, owns_coalesce, slot))
        .expect("spawn connection thread");
}

/// A client: configuration, a cookie jar (optional), and a pool of keep-alive connection threads.
#[derive(Clone)]
pub struct Agent {
    inner: Arc<Inner>,
}

/// A request.
#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub url: Url,
    pub headers: Headers,
    pub body: Arc<Vec<u8>>,
    /// AETHER-PAGE-ADDRESS (SR1893): the addresses to connect to for this request, and to no other: whoever made it looked at them.
    /// Empty: the host is looked up when the connection is made. Not used through a proxy.
    pub at: Vec<SocketAddr>,
}

impl Request {
    pub fn new(method: &str, url: Url) -> Self {
        Request { method: method.into(), url, headers: Headers::new(), body: Arc::new(Vec::new()), at: Vec::new() }
    }
}

/// What the dispatcher does after a hop's head arrived.
pub enum Next {
    /// This is the answer.
    Final,
    /// Follow: send this request next (the redirect body was discarded by the connection thread).
    Follow(Request),
}

fn now_secs() -> i64 {
    SystemClock.now()
}

impl Agent {
    pub fn new(cfg: AgentConfig) -> Self {
        Agent {
            inner: Arc::new(Inner {
                cfg,
                pool: Mutex::new(HashMap::new()),
                next_id: Mutex::new(1),
                connecting: Mutex::new(HashMap::new()),
                h1_origins: Mutex::new(std::collections::HashSet::new()),
                h1_slots: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub fn config(&self) -> &AgentConfig {
        &self.inner.cfg
    }

    /// Start one hop: the request goes to a parked connection for its origin, or a new connection thread.
    /// Events arrive on `sink`. Cookies from the jar are added here.
    pub fn dispatch(&self, req: &Request, sink: Box<dyn EventSink>) {
        let cfg = &self.inner.cfg;
        let headers = self.request_headers(req, cfg.decode);
        let job = Job {
            method: req.method.clone(),
            url: req.url.clone(),
            headers,
            body: req.body.clone(),
            decode: cfg.decode,
            discard_redirect_body: cfg.max_redirects > 0,
            sink,
            at: req.at.clone(),
            retries: 0,
        };
        self.route(job, true);
    }

    /// Hand a prepared job to a connection for its origin: an h2 connection (shared, stays parked), else a
    /// parked HTTP/1.1 connection (taken), else — for an h2-offering https origin — the connection still
    /// handshaking for it (coalescing), else a new connection thread. `parked = false` skips the first three.
    fn route(&self, job: Job, parked: bool) {
        let key = match pool_key(&job.url, &self.inner.cfg.proxy) {
            Ok(k) => k.at(&job.at),
            Err(e) => {
                let mut s = job.sink;
                s.send(Event::End(Err(e)));
                return;
            }
        };
        let mut job = job;
        while parked {
            let idle = self.inner.pool.lock().ok().and_then(|mut p| {
                let v = p.get_mut(&key)?;
                match v.iter().find(|i| i.mux) {
                    Some(m) => Some((m.id, m.tx.clone(), true)),
                    None => v.pop().map(|i| (i.id, i.tx, false)),
                }
            });
            match idle {
                Some((cid, tx, mux)) => match tx.send(job) {
                    Ok(()) => return,
                    Err(mpsc::SendError(j)) => {
                        // That thread is gone; forget it and try the next.
                        job = j;
                        if mux {
                            unpark(&self.inner, &key, cid);
                        }
                    }
                },
                None => break,
            }
        }
        let coalesce = key.scheme == "https"
            && offers_h2(&self.inner.cfg)
            && !self.inner.h1_origins.lock().map(|h| h.contains(&key)).unwrap_or(false);
        let owns_coalesce = coalesce && parked;
        loop {
            // NETDEBT (SR97): a new connection only under the per-origin cap.
            let admitted = if owns_coalesce {
                let Ok(mut c) = self.inner.connecting.lock() else { return };
                if let Some(waiting) = c.get_mut(&key) {
                    waiting.push(job);
                    return;
                }
                let a = self.admit(&key, job);
                if matches!(a, Admit::Spawn(_)) {
                    c.insert(key.clone(), Vec::new());
                }
                a
            } else {
                self.admit(&key, job)
            };
            match admitted {
                Admit::Spawn(j) => return spawn_connection(self.inner.clone(), key, j, owns_coalesce),
                Admit::Queued => return,
                Admit::Idle(tx, j) => match tx.send(j) {
                    Ok(()) => return,
                    Err(mpsc::SendError(j)) => job = j, // that thread is gone (its slot goes with it): again
                },
            }
        }
    }

    /// NETDEBT (SR97): take a connection slot for `key`, or — at [`MAX_H1_PER_ORIGIN`] — a parked HTTP/1.1
    /// connection that is free after all, or queue the job until a slot frees. Checked under the slots lock,
    /// which `serve` also holds while it parks, so a job is never queued past a connection that just parked.
    fn admit(&self, key: &PoolKey, job: Job) -> Admit {
        let Ok(mut m) = self.inner.h1_slots.lock() else { return Admit::Spawn(job) };
        let e = m.entry(key.clone()).or_default();
        if e.live < MAX_H1_PER_ORIGIN {
            e.live += 1;
            return Admit::Spawn(job);
        }
        let idle = self.inner.pool.lock().ok().and_then(|mut p| {
            let v = p.get_mut(key)?;
            let i = v.iter().rposition(|i| !i.mux)?;
            Some(v.remove(i).tx)
        });
        match idle {
            Some(tx) => Admit::Idle(tx, job),
            None => {
                e.waiting.push_back(job);
                Admit::Queued
            }
        }
    }

    /// The fields every request carries from this Agent: the jar's cookies, the User-Agent, and (when the
    /// body will be decoded) Accept-Encoding — each only when the caller did not set it.
    fn request_headers(&self, req: &Request, accept_encoding: bool) -> Headers {
        let cfg = &self.inner.cfg;
        let mut headers = req.headers.clone();
        if let Some(jar) = &cfg.cookies {
            if !headers.contains("cookie") {
                if let Some(c) = jar.lock().ok().and_then(|mut j| j.cookie_header(&req.url, now_secs(), true)) {
                    let _ = headers.set("Cookie", &c);
                }
            }
        }
        if let Some(ua) = &cfg.user_agent {
            if !headers.contains("user-agent") {
                let _ = headers.set("User-Agent", ua);
            }
        }
        if accept_encoding && !headers.contains("accept-encoding") {
            let _ = headers.set("Accept-Encoding", encoding::ACCEPT_ENCODING);
        }
        headers
    }

    /// After a hop's head: store its cookies, and decide whether to follow a redirect. `hops` = redirects
    /// followed so far.
    pub fn after_head(&self, req: &Request, head: &ResponseHead, hops: usize) -> Result<Next, Error> {
        let cfg = &self.inner.cfg;
        if let Some(jar) = &cfg.cookies {
            if let Ok(mut j) = jar.lock() {
                for sc in head.headers.get_all("set-cookie") {
                    j.set_cookie(&req.url, sc, now_secs(), true);
                }
            }
        }
        if cfg.max_redirects == 0 {
            return Ok(Next::Final);
        }
        match redirect::next_hop(head.status, &req.method, &req.url, head.headers.get("location")) {
            None => Ok(Next::Final),
            Some(Err(e)) => Err(Error::Redirect(e)),
            Some(Ok(hop)) => {
                if hops >= cfg.max_redirects {
                    return Err(Error::TooManyRedirects);
                }
                let mut next = req.clone();
                redirect::rewrite_headers(&mut next.headers, &hop);
                if hop.drop_body {
                    next.body = Arc::new(Vec::new());
                }
                next.method = hop.method;
                next.url = hop.url;
                Ok(Next::Follow(next))
            }
        }
    }

    /// Blocking: send `req`, following redirects; the response body streams from [`Response::chunk`].
    pub fn send(&self, mut req: Request) -> Result<Response, Error> {
        let mut hops = 0;
        loop {
            let (tx, rx) = mpsc::sync_channel::<Event>(16);
            let peer: PeerSlot = Arc::new(Mutex::new(None));
            self.dispatch(&req, Box::new(WithPeer::new(tx, peer.clone())));
            let head = match rx.recv() {
                Ok(Event::Head(h)) => h,
                Ok(Event::End(Err(e))) => return Err(e),
                Ok(_) | Err(_) => return Err(Error::Io("connection thread ended without a response".into())),
            };
            match self.after_head(&req, &head, hops)? {
                Next::Final => return Ok(Response { head, url: req.url, rx, done: false, peer }),
                Next::Follow(next) => {
                    // Wait for the discarded body to finish so the connection is parked before reuse.
                    while let Ok(ev) = rx.recv() {
                        if matches!(ev, Event::End(_)) {
                            break;
                        }
                    }
                    req = next;
                    hops += 1;
                }
            }
        }
    }

    pub fn get(&self, url: &str) -> Result<Response, Error> {
        self.send(Request::new("GET", Url::parse(url)?))
    }

    /// Parked connections, all origins (for tests and diagnostics).
    pub fn idle_connections(&self) -> usize {
        self.inner.pool.lock().map(|p| p.values().map(Vec::len).sum()).unwrap_or(0)
    }
}

/// A blocking response.
pub struct Response {
    pub head: ResponseHead,
    /// The final URL (after redirects).
    pub url: Url,
    rx: Receiver<Event>,
    done: bool,
    peer: PeerSlot,
}

impl Response {
    pub fn status(&self) -> u16 {
        self.head.status
    }
    /// NETDEBT (SR97): the TLS peer of the connection that answered (`None` over plain HTTP).
    pub fn peer_chain(&self) -> Option<Arc<PeerChain>> {
        self.peer.lock().ok().and_then(|s| s.clone())
    }
    pub fn headers(&self) -> &Headers {
        &self.head.headers
    }
    /// The next decoded body chunk; `None` at the end.
    pub fn chunk(&mut self) -> Result<Option<Vec<u8>>, Error> {
        if self.done {
            return Ok(None);
        }
        match self.rx.recv() {
            Ok(Event::Data(d)) => Ok(Some(d)),
            Ok(Event::End(r)) => {
                self.done = true;
                r.map(|_| None)
            }
            Ok(Event::Head(_)) | Err(_) => {
                self.done = true;
                Err(Error::Io("connection thread ended mid-body".into()))
            }
        }
    }
    pub fn bytes(mut self) -> Result<Vec<u8>, Error> {
        let mut all = Vec::new();
        while let Some(c) = self.chunk()? {
            all.extend_from_slice(&c);
        }
        Ok(all)
    }
    pub fn text(self) -> Result<String, Error> {
        self.bytes().map(|b| String::from_utf8_lossy(&b).into_owned())
    }
}

// ---------------------------------------------------------------- the connection thread

fn pool_key(url: &Url, proxy: &ProxyMode) -> Result<PoolKey, Error> {
    let scheme = url.scheme().to_string();
    if scheme != "http" && scheme != "https" {
        return Err(Error::Io(format!("unsupported scheme {scheme}")));
    }
    let host = match url.host() {
        Some(Host::Domain(d)) => d.clone(),
        Some(h @ (Host::Ipv4(_) | Host::Ipv6(_))) => h.to_string(),
        _ => return Err(Error::Url(crate::url::UrlError::HostMissing)),
    };
    let port = url.port_or_default().unwrap_or(80);
    Ok(PoolKey { scheme, host, port, proxy: proxy_for(proxy, url), at: Vec::new() })
}

fn tcp_connect(host: &str, port: u16, timeout: Duration, resolve: &[(String, SocketAddr)]) -> Result<TcpStream, Error> {
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let pinned: Vec<SocketAddr> = resolve.iter().filter(|(h, _)| h.eq_ignore_ascii_case(bare)).map(|(_, a)| *a).collect();
    let addrs: Vec<SocketAddr> = if !pinned.is_empty() {
        pinned
    } else {
        (bare, port).to_socket_addrs().map_err(|e| Error::Io(format!("resolve {bare}: {e}")))?.collect()
    };
    let mut last = Error::Io(format!("resolve {bare}: no addresses"));
    for a in addrs {
        match TcpStream::connect_timeout(&a, timeout) {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Err(e) => last = io_err(e),
        }
    }
    Err(last)
}

/// RFC 9110 §9.3.6 CONNECT through an HTTP proxy.
fn tunnel(t: &mut Tcp, host: &str, port: u16) -> Result<(), Error> {
    let authority = format!("{host}:{port}");
    let head = h1::encode_request_head("CONNECT", &authority, &authority, &Headers::new(), None)?;
    let mut c = Conn::new(&mut *t);
    c.send(&head, b"")?;
    let (h, _) = c.read_head("CONNECT")?;
    if !(200..300).contains(&h.status) {
        return Err(Error::Proxy(format!("CONNECT {authority} answered {} {}", h.status, h.reason)));
    }
    if c.buffered() != 0 {
        return Err(Error::Proxy("proxy sent bytes before the tunnel opened".into()));
    }
    Ok(())
}

/// The TLS client for `host` over `t`, exactly as every exchange builds it: the Agent's trust store (CTCORE
/// intermediates and CT list attached), the AIA issuer fetcher when `cfg.aia`, TLS 1.2 enabled beside 1.3, the
/// Agent's ticket store for resumption, and `alpn` offered. `tls_core`'s client borrows its provider, config and
/// verifier, so the session lives inside `f` (on the calling thread) and never outlives this frame.
fn with_tls<R>(cfg: &AgentConfig, host: &str, alpn: Vec<Vec<u8>>, t: Tcp, f: impl for<'a> FnOnce(Result<TlsClient<'a, Tcp>, Error>) -> R) -> R {
    let store = match resolve_trust(&cfg.trust) {
        Ok(s) => s,
        Err(e) => return f(Err(e)),
    };
    let provider = CryptoCoreProvider::new();
    let web = WebPkiVerifier { store: &store, clock: &SystemClock };
    let fetcher = HttpIssuerFetcher::new(cfg);
    let aia = tls_core::x509::aia::AiaVerifier::new(WebPkiVerifier { store: &store, clock: &SystemClock }, &fetcher);
    let verifier: &dyn tls_core::ServerCertVerifier = if cfg.aia { &aia } else { &web };
    let name = host.trim_start_matches('[').trim_end_matches(']').to_string();
    let mut tcfg = ClientConfig::new(Some(&name), verifier);
    tcfg.enable_tls12(); // TLSCORE2 (SR58): TLS 1.3 preferred, 1.2 (ECDHE + AEAD, EMS) for the long tail
    tcfg.alpn = alpn;
    tcfg.resumption = cfg
        .tickets
        .as_ref()
        .map(|t| tls_core::resumption::Resumption { store: &**t, clock: &SystemClock });
    match TlsClient::connect(&provider, &tcfg, t) {
        Ok(c) => f(Ok(c)),
        Err(e) => f(Err(Error::Tls(describe_tls(&e)))),
    }
}

fn offers_h2(cfg: &AgentConfig) -> bool {
    cfg.alpn.iter().any(|p| p.as_slice() == b"h2")
}

/// Drop connection `id` from the pool (an h2 connection leaving service).
fn unpark(inner: &Arc<Inner>, key: &PoolKey, id: u64) {
    if let Ok(mut p) = inner.pool.lock() {
        if let Some(v) = p.get_mut(key) {
            v.retain(|i| i.id != id);
        }
    }
}

/// The coalescing slot a connection thread owns while it handshakes: released with the waiting jobs either
/// into its own h2 queue, or — HTTP/1.1, or any failure (Drop) — each onto a connection of its own.
struct Coalesce {
    inner: Arc<Inner>,
    key: PoolKey,
    armed: bool,
}

impl Coalesce {
    fn take(&mut self) -> Vec<Job> {
        if !self.armed {
            return Vec::new();
        }
        self.armed = false;
        self.inner.connecting.lock().ok().and_then(|mut c| c.remove(&self.key)).unwrap_or_default()
    }
}

impl Drop for Coalesce {
    fn drop(&mut self) {
        let agent = Agent { inner: self.inner.clone() };
        for j in self.take() {
            agent.route(j, false);
        }
    }
}

fn connection_thread(inner: Arc<Inner>, key: PoolKey, id: u64, first: Job, coalescing: bool, slot: H1Slot) {
    let mut slot = slot;
    let mut coalesce = coalescing.then(|| Coalesce { inner: inner.clone(), key: key.clone(), armed: true });
    let cfg = inner.cfg.clone();
    let fail = |job: Job, e: Error| {
        let mut s = job.sink;
        s.send(Event::End(Err(e)));
    };
    let (dial_host, dial_port) = key.proxy.clone().unwrap_or((key.host.clone(), key.port));
    let tcp = match tcp_connect(&dial_host, dial_port, cfg.connect_timeout, &key.pins(&cfg)) {
        Ok(s) => s,
        Err(e) => return fail(first, e),
    };
    let _ = tcp.set_read_timeout(cfg.timeout);
    let _ = tcp.set_write_timeout(cfg.timeout);
    let mut t = Tcp { s: tcp, last: None, rec: None };
    if key.scheme == "https" && key.proxy.is_some() {
        if let Err(e) = tunnel(&mut t, &key.host, key.port) {
            return fail(first, e);
        }
    }
    if key.scheme == "https" {
        let store = match resolve_trust(&cfg.trust) {
            Ok(s) => s,
            Err(e) => return fail(first, e),
        };
        let provider = CryptoCoreProvider::new();
        let web = WebPkiVerifier { store: &store, clock: &SystemClock };
        let fetcher = HttpIssuerFetcher::new(&cfg);
        let aia = tls_core::x509::aia::AiaVerifier::new(WebPkiVerifier { store: &store, clock: &SystemClock }, &fetcher);
        let verifier: &dyn tls_core::ServerCertVerifier = if cfg.aia { &aia } else { &web };
        let name = key.host.trim_start_matches('[').trim_end_matches(']').to_string();
        let mut tcfg = ClientConfig::new(Some(&name), verifier);
        tcfg.enable_tls12(); // TLSCORE2 (SR58): TLS 1.3 preferred, 1.2 (ECDHE + AEAD, EMS) for the long tail
        tcfg.alpn = cfg.alpn.clone();
        tcfg.resumption = cfg
            .tickets
            .as_ref()
            .map(|t| tls_core::resumption::Resumption { store: &**t, clock: &SystemClock });
        // A second handle on the socket for the h2 loop's readiness `peek` (never read through).
        let probe = t.s.try_clone().ok();
        t.rec = Some(RecordBound::default());
        let client = match TlsClient::connect(&provider, &tcfg, t) {
            Ok(c) => c,
            Err(e) => {
                return fail(first, Error::Tls(describe_tls(&e)));
            }
        };
        let alpn_h2 = client.negotiated().alpn.as_deref() == Some(b"h2");
        let peer = PeerChain::of(&client);
        let tls = Tls { c: client, pending: Vec::new(), pos: 0 };
        if alpn_h2 {
            // An h2 connection multiplexes: it is not one of the origin's HTTP/1.1 connections.
            slot.release();
            let mut h2c = match crate::h2::H2Conn::handshake(tls) {
                Ok(c) => c,
                Err(e) => return fail(first, e),
            };
            serve_h2(&inner, &key, id, first, &mut h2c, probe.as_ref(), coalesce.as_mut(), &peer);
            let _ = h2c.transport_mut().c.close();
            return;
        }
        // HTTP/1.1: whoever waited on this handshake gets a connection of its own (Coalesce's Drop routes them).
        if let Ok(mut h) = inner.h1_origins.lock() {
            h.insert(key.clone());
        }
        drop(coalesce);
        let mut conn = Conn::new(tls);
        serve(&inner, &key, id, first, |mut job, reused| {
            job.sink.peer(&peer);
            exchange(&mut conn, &key, job, reused)
        });
        let _ = conn.transport.c.close();
    } else {
        let mut conn = Conn::new(t);
        serve(&inner, &key, id, first, |job, reused| exchange(&mut conn, &key, job, reused));
    }
}

/// Serve jobs on one connection until it cannot be reused or idles out.
fn serve(inner: &Arc<Inner>, key: &PoolKey, id: u64, first: Job, mut run: impl FnMut(Job, bool) -> Outcome) {
    let (tx, rx) = mpsc::channel::<Job>();
    let mut job = first;
    let mut reused = false;
    loop {
        let outcome = run(job, reused);
        let job_back = match outcome {
            Outcome::Reusable(finish) => {
                // NETDEBT (SR97): a job waiting on the origin's connection cap is served here next; otherwise
                // park BEFORE telling the caller the exchange ended, so its next request finds this connection.
                // Both under the slots lock (see `Agent::admit`).
                let queued = match inner.h1_slots.lock() {
                    Ok(mut m) => match m.get_mut(key).and_then(|e| e.waiting.pop_front()) {
                        Some(j) => Some(j),
                        None => {
                            if let Ok(mut p) = inner.pool.lock() {
                                p.entry(key.clone()).or_default().push(Idle { id, tx: tx.clone(), mux: false });
                            }
                            None
                        }
                    },
                    Err(_) => None,
                };
                if let Some((mut sink, r)) = finish {
                    sink.send(Event::End(r));
                }
                if let Some(j) = queued {
                    job = j;
                    reused = true;
                    continue;
                }
                None
            }
            Outcome::Closed => return,
            Outcome::RetryFresh(j) => Some(j),
        };
        if let Some(j) = job_back {
            // A parked connection the server had already closed: hand the job to a fresh connection.
            Agent { inner: inner.clone() }.dispatch_job(j);
            return;
        }
        let deadline = Instant::now() + inner.cfg.idle_timeout;
        job = loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(j) => break j,
                Err(RecvTimeoutError::Timeout) => {
                    let still_parked = inner
                        .pool
                        .lock()
                        .map(|mut p| {
                            let v = p.entry(key.clone()).or_default();
                            let before = v.len();
                            v.retain(|i| i.id != id);
                            before != v.len()
                        })
                        .unwrap_or(true);
                    if still_parked {
                        return;
                    }
                    // A dispatcher took us just now: its job is on the way.
                    match rx.recv() {
                        Ok(j) => break j,
                        Err(_) => return,
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        };
        reused = true;
    }
}

impl Agent {
    /// Re-dispatch an already-prepared job (cookies/UA already applied) after its connection could not serve
    /// it: through the pool while retries remain (an h2 connection or a connection being set up absorbs it),
    /// then on a brand-new connection.
    fn dispatch_job(&self, mut job: Job) {
        job.retries = job.retries.saturating_add(1);
        let parked = job.retries < MAX_RETRIES;
        self.route(job, parked);
    }
}

type Finish = (Box<dyn EventSink>, Result<(), Error>);

enum Outcome {
    /// Reusable; the End event is delivered after the connection is parked.
    Reusable(Option<Finish>),
    Closed,
    /// The connection was reused and failed before one response byte: retry on a fresh one.
    RetryFresh(Job),
}

/// Batches decoded bytes into chunks for the sink.
struct ChunkSink<'a> {
    sink: &'a mut dyn EventSink,
    buf: Vec<u8>,
    gone: bool,
}

impl ChunkSink<'_> {
    fn flush(&mut self) {
        if !self.buf.is_empty() && !self.gone {
            let d = core::mem::take(&mut self.buf);
            self.gone = !self.sink.send(Event::Data(d));
        }
    }
}

impl pixel_core::inflate::Sink for ChunkSink<'_> {
    fn push(&mut self, b: u8) -> Result<(), ()> {
        self.buf.push(b);
        if self.buf.len() >= 16 * 1024 {
            self.flush();
        }
        if self.gone { Err(()) } else { Ok(()) }
    }
}

fn exchange<T: Transport>(conn: &mut Conn<T>, key: &PoolKey, mut job: Job, reused: bool) -> Outcome {
    let via_proxy_plain = key.scheme == "http" && key.proxy.is_some();
    let target = if via_proxy_plain { job.url.serialize(true) } else { job.url.request_target() };
    let host = job.url.host_str();
    let body = job.body.clone();
    let has_body = !body.is_empty() || matches!(job.method.as_str(), "POST" | "PUT" | "PATCH");
    let head = match h1::encode_request_head(&job.method, &target, &host, &job.headers, has_body.then_some(body.len())) {
        Ok(h) => h,
        Err(e) => {
            job.sink.send(Event::End(Err(e.into())));
            return Outcome::Closed;
        }
    };
    if let Err(e) = conn.send(&head, &body) {
        if reused {
            return Outcome::RetryFresh(job);
        }
        job.sink.send(Event::End(Err(e)));
        return Outcome::Closed;
    }
    let (rhead, framing) = match conn.read_head(&job.method) {
        Ok(v) => v,
        Err(Error::Http(H1Error::Truncated)) if reused => return Outcome::RetryFresh(job),
        Err(e) => {
            job.sink.send(Event::End(Err(e)));
            return Outcome::Closed;
        }
    };
    let said_close = job.headers.has_token("connection", "close");
    let reusable = h1::keep_alive(&rhead, framing, said_close);
    let mut dec = BodyDecoder::new(framing);
    let small_redirect = matches!(framing, Framing::None | Framing::Length(0..=65536) | Framing::Chunked);
    let (clean, end) = deliver(&mut job, rhead, small_redirect, &mut || conn.read_body(&mut dec));
    finish(job, end, clean && reusable && dec.is_done() && conn.buffered() == 0)
}

/// How long the h2 loop waits for socket bytes before it looks at its job channel again.
pub const MUX_POLL: Duration = Duration::from_millis(20);

/// One request in flight as an h2 stream.
struct MuxStream {
    job: Job,
    head: bool,
    /// A followed redirect: its body is read and dropped.
    drain: bool,
    /// NETDEBT (SR97): a chunk the reader had no room for. While it is held the stream's DATA stays in
    /// `H2Conn`'s buffer, untaken, so its flow-control window is not re-opened: the server stops on THIS stream
    /// at RECV_WINDOW, and the connection thread goes on serving the others.
    held: Option<Event>,
}

/// NETDEBT (SR97): a content-coded body on a multiplexed stream is decoded AS IT ARRIVES, on a thread of its
/// own — pixel_core's inflater PULLS its input, and a pull that waited on the socket would hold every other
/// stream of the connection. The stream's sink is swapped for a [`DecodeSink`] after its head went out: DATA
/// chunks and the End are FED to the decoder thread, which owns the real sink and sends it decoded `Data`
/// (16 KiB batches, as HTTP/1.1's `deliver`) and then the End. Nothing is gathered to END_STREAM any more.
enum Feed {
    Chunk(Vec<u8>),
    End(Result<(), Error>),
}

/// Coded chunks queued for a decoder that has not taken them yet (a slow reader slows its own stream only:
/// see `pump`).
const DECODE_FEED_DEPTH: usize = 16;

/// The sink side of a decoder thread (the connection thread holds it in the stream's `Job`).
struct DecodeSink {
    feed: SyncSender<Feed>,
}

impl EventSink for DecodeSink {
    fn send(&mut self, ev: Event) -> bool {
        match ev {
            Event::Data(d) => self.feed.send(Feed::Chunk(d)).is_ok(),
            Event::End(r) => self.feed.send(Feed::End(r)).is_ok(),
            Event::Head(_) => true, // the head went to the real sink before the swap
        }
    }
    fn try_send(&mut self, ev: Event) -> TrySend {
        let feed = match ev {
            Event::Data(d) => Feed::Chunk(d),
            Event::End(r) => Feed::End(r),
            Event::Head(_) => return TrySend::Sent,
        };
        match self.feed.try_send(feed) {
            Ok(()) => TrySend::Sent,
            Err(mpsc::TrySendError::Full(Feed::Chunk(d))) => TrySend::Full(Event::Data(d)),
            Err(mpsc::TrySendError::Full(Feed::End(r))) => TrySend::Full(Event::End(r)),
            Err(mpsc::TrySendError::Disconnected(_)) => TrySend::Gone,
        }
    }
}

/// Start a decoder for `coding` that delivers to `sink` (dropped with the closure if the thread cannot start).
fn spawn_decoder(sink: Box<dyn EventSink>, coding: Coding) -> Result<DecodeSink, ()> {
    let (tx, rx) = mpsc::sync_channel::<Feed>(DECODE_FEED_DEPTH);
    std::thread::Builder::new()
        .name("http-h2-decode".into())
        .spawn(move || {
            let mut sink = sink;
            let mut pull = || match rx.recv() {
                Ok(Feed::Chunk(d)) => Ok(Some(d)),
                Ok(Feed::End(Ok(()))) => Ok(None),
                Ok(Feed::End(Err(e))) => Err(e),
                Err(_) => Err(Error::Io("h2: stream abandoned mid-body".into())),
            };
            // `None`: the reader went away; dropping `rx` makes the stream's next feed fail (→ cancelled).
            if let Some(end) = decode_into(&mut *sink, &coding, &mut pull) {
                sink.send(Event::End(end));
            }
        })
        .map(|_| DecodeSink { feed: tx })
        .map_err(|_| ())
}

enum Pump {
    Pending,
    /// The reader has no room: the stream waits for it (not for the server).
    Stalled,
    Done(Result<(), Error>),
    /// The receiver went away: cancel the stream.
    Gone,
    /// Never processed by the server: retry elsewhere.
    Refused,
}

/// Is a frame readable without blocking? A whole frame buffered, decrypted plaintext pending, or the
/// socket has bytes (or EOF / an error, which the read will report) within [`MUX_POLL`].
fn h2_ready(h2c: &mut crate::h2::H2Conn<Tls<'_>>, probe: Option<&TcpStream>, normal: Option<Duration>) -> bool {
    if h2c.has_buffered_frame() || h2c.transport_mut().has_pending() {
        return true;
    }
    let Some(p) = probe else { return true };
    let _ = p.set_read_timeout(Some(MUX_POLL));
    let mut b = [0u8; 1];
    let r = p.peek(&mut b);
    let _ = p.set_read_timeout(normal);
    !matches!(r, Err(ref e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
}

fn idempotent(method: &str) -> bool {
    matches!(method.to_ascii_uppercase().as_str(), "GET" | "HEAD" | "OPTIONS" | "TRACE" | "PUT" | "DELETE")
}

/// Advance one stream as far as its buffered frames allow, without blocking.
fn pump(h2c: &mut crate::h2::H2Conn<Tls<'_>>, sid: u32, m: &mut MuxStream) -> Pump {
    use crate::h2::client::DataPoll;
    if !m.head {
        if h2c.refused(sid) {
            return Pump::Refused;
        }
        match h2c.try_head(sid) {
            Ok(None) => return Pump::Pending,
            Err(e) => return Pump::Done(Err(e)),
            Ok(Some((status, headers))) => {
                let mut rhead = ResponseHead { version: (2, 0), status, reason: String::new(), headers };
                let mut coded: Option<Coding> = None;
                if m.job.discard_redirect_body && redirect::is_redirect(status) && rhead.headers.contains("location") {
                    m.drain = true;
                } else if m.job.decode {
                    let codings = encoding::content_codings(&rhead.headers);
                    if codings.len() == 1 && matches!(codings[0], Coding::Gzip | Coding::Deflate | Coding::Brotli) {
                        rhead.headers.remove("content-encoding");
                        rhead.headers.remove("content-length");
                        coded = Some(codings[0].clone());
                    }
                }
                m.head = true;
                if !m.job.sink.send(Event::Head(rhead)) {
                    return Pump::Gone;
                }
                if let Some(coding) = coded {
                    // The decoder takes the real sink; the stream feeds it from here on.
                    let real = core::mem::replace(&mut m.job.sink, Box::new(DecodeSink { feed: mpsc::sync_channel(0).0 }));
                    match spawn_decoder(real, coding) {
                        Ok(d) => m.job.sink = Box::new(d),
                        Err(()) => return Pump::Done(Err(Error::Io("h2: cannot start the body decoder".into()))),
                    }
                }
            }
        }
    }
    // Never block on the reader: offer, and hold what it has no room for.
    if let Some(ev) = m.held.take() {
        match m.job.sink.try_send(ev) {
            TrySend::Sent => {}
            TrySend::Full(ev) => {
                m.held = Some(ev);
                return Pump::Stalled;
            }
            TrySend::Gone => return Pump::Gone,
        }
    }
    loop {
        match h2c.try_data(sid) {
            Err(e) => return Pump::Done(Err(e)),
            Ok(DataPoll::Pending) => return Pump::Pending,
            Ok(DataPoll::End) => return Pump::Done(Ok(())),
            Ok(DataPoll::Chunk(d)) => {
                if m.drain {
                    continue;
                }
                match m.job.sink.try_send(Event::Data(d)) {
                    TrySend::Sent => {}
                    TrySend::Full(ev) => {
                        m.held = Some(ev);
                        return Pump::Stalled;
                    }
                    TrySend::Gone => return Pump::Gone,
                }
            }
        }
    }
}

/// Serve an `h2` connection: every job for this origin becomes a stream on it, concurrently, until GOAWAY,
/// a connection error, or the idle timeout with no stream open.
fn serve_h2(inner: &Arc<Inner>, key: &PoolKey, id: u64, first: Job, h2c: &mut crate::h2::H2Conn<Tls<'_>>, probe: Option<&TcpStream>, coalesce: Option<&mut Coalesce>, peer: &Arc<PeerChain>) {
    let agent = Agent { inner: inner.clone() };
    let (tx, rx) = mpsc::channel::<Job>();
    let mut queue: alloc::collections::VecDeque<Job> = alloc::collections::VecDeque::new();
    queue.push_back(first);
    if let Ok(mut p) = inner.pool.lock() {
        p.entry(key.clone()).or_default().push(Idle { id, tx, mux: true });
    }
    let mut parked = true;
    // Registered first, then the waiters move in: a dispatcher sees the pool entry or the waiting list.
    if let Some(c) = coalesce {
        queue.extend(c.take());
    }
    let mut active: alloc::collections::BTreeMap<u32, MuxStream> = alloc::collections::BTreeMap::new();
    // NETDEBT (SR97): finished streams whose End the reader had no room for yet (offered again each turn).
    let mut ending: Vec<(Box<dyn EventSink>, Event)> = Vec::new();
    let mut proven = false;
    let mut last_progress = Instant::now();
    let timeout = inner.cfg.timeout;
    // Hand a job that never reached the server to another connection (or fail it past the retry budget).
    let retry = |job: Job, why: Error| {
        if job.retries >= MAX_RETRIES {
            let mut s = job.sink;
            s.send(Event::End(Err(why)));
        } else {
            agent.dispatch_job(job);
        }
    };
    let conn_err: Option<Error> = 'conn: loop {
        while let Ok(j) = rx.try_recv() {
            queue.push_back(j);
        }
        if parked && !h2c.reusable() {
            unpark(inner, key, id);
            parked = false;
        }
        // Open streams for waiting jobs, up to the peer's limit.
        while h2c.can_open() {
            let Some(mut job) = queue.pop_front() else { break };
            job.sink.peer(peer);
            let body = job.body.clone();
            let authority = job.url.host_str();
            match h2c.send_request(&job.method, &key.scheme, &authority, &job.url.request_target(), &job.headers, &body) {
                Ok(sid) => {
                    active.insert(sid, MuxStream { job, head: false, drain: false, held: None });
                }
                Err(e) => {
                    // The connection cannot carry it (write failed, GOAWAY): a job on a connection that
                    // already served is retried elsewhere; a first job reports the failure.
                    if proven || !h2c.reusable() {
                        queue.push_front(job);
                    } else {
                        job.sink.send(Event::End(Err(e.clone())));
                    }
                    break 'conn Some(e);
                }
            }
        }
        for (mut sink, ev) in core::mem::take(&mut ending) {
            if let TrySend::Full(ev) = sink.try_send(ev) {
                ending.push((sink, ev));
            }
        }
        // Progress every stream from what is buffered (send_request may have read frames for others).
        let mut waiting_on_readers = !ending.is_empty();
        let ids: Vec<u32> = active.keys().copied().collect();
        for sid in ids {
            let m = active.get_mut(&sid).expect("listed");
            let r = pump(h2c, sid, m);
            if m.head {
                proven = true;
            }
            match r {
                Pump::Pending => {}
                Pump::Stalled => waiting_on_readers = true,
                Pump::Done(res) => {
                    h2c.close_stream(sid);
                    let m = active.remove(&sid).expect("listed");
                    let mut sink = m.job.sink;
                    if let TrySend::Full(ev) = sink.try_send(Event::End(res)) {
                        ending.push((sink, ev));
                        waiting_on_readers = true;
                    }
                }
                Pump::Gone => {
                    active.remove(&sid);
                    let _ = h2c.cancel(sid);
                }
                Pump::Refused => {
                    h2c.close_stream(sid);
                    let m = active.remove(&sid).expect("listed");
                    retry(m.job, Error::Io("h2: stream refused".into()));
                }
            }
        }
        if waiting_on_readers {
            // The connection is waiting on our readers, not on the server: that is not an idle socket.
            last_progress = Instant::now();
        }
        if active.is_empty() && ending.is_empty() {
            if !queue.is_empty() {
                if h2c.can_open() {
                    continue;
                }
                break None; // GOAWAY (or a zero stream limit) with jobs waiting: they go elsewhere below
            }
            if !h2c.reusable() {
                break None;
            }
            match rx.recv_timeout(inner.cfg.idle_timeout) {
                Ok(j) => {
                    queue.push_back(j);
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => {
                    unpark(inner, key, id);
                    parked = false;
                    // A dispatcher may have handed us a job just before the unpark.
                    while let Ok(j) = rx.try_recv() {
                        queue.push_back(j);
                    }
                    if queue.is_empty() {
                        break None;
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break None,
            }
        }
        if !h2_ready(h2c, probe, timeout) {
            if timeout.is_some_and(|t| last_progress.elapsed() > t) {
                break Some(Error::Timeout);
            }
            continue;
        }
        if let Err(e) = h2c.step_frame() {
            break Some(e);
        }
        last_progress = Instant::now();
    };
    if parked {
        unpark(inner, key, id);
    }
    while let Ok(j) = rx.try_recv() {
        queue.push_back(j);
    }
    for j in queue {
        retry(j, Error::Io("h2: connection closed before the request was sent".into()));
    }
    for (mut sink, ev) in ending {
        sink.send(ev); // the connection is ending: wait for these readers
    }
    let why = conn_err.unwrap_or_else(|| Error::Io("h2: connection closed".into()));
    for (sid, mut m) in active {
        // A stream the server never answered may be retried when that is safe (refused, or idempotent and
        // no byte of a response arrived); everything else reports the connection's failure.
        if !m.head && (h2c.refused(sid) || idempotent(&m.job.method)) {
            retry(m.job, why.clone());
        } else {
            m.job.sink.send(Event::End(Err(why.clone())));
        }
    }
}

/// A pull of body chunks as an inflater source.
struct PullSource<'a> {
    pull: &'a mut dyn FnMut() -> Result<Option<Vec<u8>>, Error>,
    chunk: Vec<u8>,
    pos: usize,
    error: Option<Error>,
    done: bool,
}

impl pixel_core::inflate::ByteSource for PullSource<'_> {
    fn next(&mut self) -> Option<u8> {
        while self.pos >= self.chunk.len() {
            if self.done || self.error.is_some() {
                return None;
            }
            match (self.pull)() {
                Ok(Some(c)) => {
                    self.chunk = c;
                    self.pos = 0;
                }
                Ok(None) => {
                    self.done = true;
                    return None;
                }
                Err(e) => {
                    self.error = Some(e);
                    return None;
                }
            }
        }
        let b = self.chunk[self.pos];
        self.pos += 1;
        Some(b)
    }
}

/// Send the head and stream the body to the job's sink (content codings decoded, followed redirects
/// drained). Returns whether the message was consumed cleanly to its end.
/// The End event: deferred until the connection is parked when it is reusable, sent now otherwise.
fn finish(job: Job, end: Option<Result<(), Error>>, reusable: bool) -> Outcome {
    let mut sink = job.sink;
    if reusable {
        return Outcome::Reusable(end.map(|r| (sink, r)));
    }
    if let Some(r) = end {
        sink.send(Event::End(r));
    }
    Outcome::Closed
}

/// Decode `coding` from the body chunks `pull` yields into `sink` as `Data` events, AS THEY ARRIVE, then consume
/// whatever framing remains (the chunked terminator, trailers, END_STREAM). The result is the End to deliver;
/// `None` when the receiver went away.
fn decode_into(sink: &mut dyn EventSink, coding: &Coding, pull: &mut dyn FnMut() -> Result<Option<Vec<u8>>, Error>) -> Option<Result<(), Error>> {
    let mut cs = ChunkSink { sink, buf: Vec::new(), gone: false };
    let mut src = PullSource { pull: &mut *pull, chunk: Vec::new(), pos: 0, error: None, done: false };
    let r = encoding::decode_stream(coding, &mut src, &mut cs);
    let (src_err, src_done) = (src.error.take(), src.done);
    cs.flush();
    if cs.gone {
        return None;
    }
    Some(match (src_err, r) {
        (Some(e), _) => Err(e),
        (None, Err(e)) => Err(Error::Decode(e)),
        (None, Ok(_)) if src_done => Ok(()),
        (None, Ok(_)) => loop {
            match pull() {
                Ok(Some(_)) => {}
                Ok(None) => break Ok(()),
                Err(e) => break Err(e),
            }
        },
    })
}

/// Returns (consumed cleanly to the end, the End result still to deliver — `None` when the receiver is gone).
fn deliver(job: &mut Job, mut rhead: ResponseHead, small_redirect: bool, pull: &mut dyn FnMut() -> Result<Option<Vec<u8>>, Error>) -> (bool, Option<Result<(), Error>>) {
    // A followed redirect: drain (small) bodies so the connection stays usable.
    if job.discard_redirect_body && redirect::is_redirect(rhead.status) && rhead.headers.contains("location") {
        let sink_ok = job.sink.send(Event::Head(rhead));
        let mut clean = false;
        if small_redirect {
            let mut total = 0usize;
            loop {
                match pull() {
                    Ok(Some(c)) => {
                        total += c.len();
                        if total > 65536 {
                            break;
                        }
                    }
                    Ok(None) => {
                        clean = true;
                        break;
                    }
                    Err(_) => break,
                }
            }
        }
        return (clean, sink_ok.then_some(Ok(())));
    }
    let codings = if job.decode { encoding::content_codings(&rhead.headers) } else { Vec::new() };
    let decodable = codings.len() == 1 && matches!(codings[0], Coding::Gzip | Coding::Deflate | Coding::Brotli);
    if decodable {
        rhead.headers.remove("content-encoding");
        rhead.headers.remove("content-length");
    }
    if !job.sink.send(Event::Head(rhead)) {
        return (false, None);
    }
    let result: Result<(), Error> = if decodable {
        match decode_into(&mut *job.sink, &codings[0], pull) {
            Some(r) => r,
            None => return (false, None),
        }
    } else {
        loop {
            match pull() {
                Ok(Some(c)) => {
                    if !job.sink.send(Event::Data(c)) {
                        return (false, None);
                    }
                }
                Ok(None) => break Ok(()),
                Err(e) => break Err(e),
            }
        }
    };
    (result.is_ok(), Some(result))
}
