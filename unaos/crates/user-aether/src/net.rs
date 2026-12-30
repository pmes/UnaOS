// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERNET (LEDGER SR110): Aether's pages off the NETWORK — `http://` and `https://` on the image. CODEX §2: Aether
// owns the Web; seam `shared-core` (every rule below is a shared no_std core's, linked; this file only sequences them).
//
// MECHANISM (one navigation, `Worker::fetch_page`, on a worker thread: AETHERLOAD SR10735):
// 1. URL — `http_core::url` (= html_core::url, URLCORE SR87, the one WHATWG parser). Only http/https; IPv6 refused.
// 2. NAME — `vein_ring3::net::resolve` = SYS_RESOLVE (57, una-abi), the kernel resolver over the DHCP-leased DNS
//    (netring3.rs → smolnet::resolve on x86; aarch64 answers -ENODEV until the NET6 resolver is bound, owed there).
//    The way crates/user-net resolves names; no new verb. A small answer cache (60 s) saves a lookup per hop. The
//    kernel says each lookup (`[dns] q=<name> -> a=<ip>|none ms=<n>`, AETHERNET2 SR187); a refusal is `reason=dns
//    code=<errno>` (-19 no link, -2 no answer).
// 3. SOCKET — `vein_ring3::net::Tcp` over SYS_SOCKET 40 / SYS_CONNECT 44 / SYS_SEND 45 / SYS_SOCK_RECV 46 / SYS_CLOSE
//    17 (non-blocking verbs polled, connect bounded at 15 s, I/O idle at 120 s), plus this file's per-navigation
//    deadline (`FETCH_MS`) through `vein_ring3::net::set_tick`: past it every wait answers ECANCELED → `timeout`.
// 4. TLS — `vein_ring3::tls::with_session_alpn` (ALPN `h2, http/1.1`, NETDEBT2 SR113) over
//    `vein_ring3::TlsSetup::load()` (VEINTLS SR36: tls_core on CRYPTOCORE, the chain built to /system/trust/roots.pem,
//    checked at SYS_TIME, RFC 6125 name match; the CT list and CCADB intermediates when staged). Exactly NET.ELF's and
//    LUMEN.ELF's root pinning — loaded once, on the first https navigation. No provider / no trust store / no clock = a named refusal; there is no insecure mode.
//    AETHERNET2 (SR187): the store is read through SYS_PATH_READ (the VFS — /system is on the UnaFS root), so the
//    `tls-no-trust-store` refusal's `code=` is the reader's errno (-2 = no bundle staged on the volume).
// 5. HTTP — over TLS the handshake offers ALPN `h2, http/1.1` and `Session::alpn` says what the server chose
//    (NETDEBT2 SR113). `h2`: `http_core::h2::H2Conn` (no_std, the SAME client the host transport multiplexes with) —
//    preface + SETTINGS, one stream per navigation (HEADERS with :method/:scheme/:authority/:path, the fields below
//    minus the connection-specific ones), the head, DATA under both receive windows, the stream closed; the TLS
//    session ends with the navigation as before. Otherwise (and always for plain http) HTTP/1.1:
//    `http_core::h1::encode_request_head` + `http_core::Conn` (interim 1xx skipped, §6.3 framing, chunked),
//    `h1::keep_alive` for reuse. The wire's `proto=h2|h1` says which carried the page.
// 6. CODINGS — `http_core::encoding` (gzip/deflate through pixel_core's inflater, br through the core's RFC 7932
//    decoder; `Accept-Encoding` is the core's `ACCEPT_ENCODING` = `gzip, deflate, br`, what the host sends too).
// 7. COOKIES — `http_core::cookie::CookieJar` (RFC 6265bis: Secure, __Host-/__Secure- prefixes, SameSite with Lax
//    default, Partitioned, the public-suffix Domain refusal through psl_core) in a `CookieContext` this file fills
//    from psl_core's registrable domain: `cross_site` = the target's site differs from the last network page's,
//    `top_level_navigation` + `safe_method` (every fetch here is a top-level GET), `partition` = the target's site.
// 8. REDIRECTS — `http_core::redirect::next_hop` (Fetch §4.4: 301/302/303/307/308, Location joined, fragment
//    inherited, only http/https followed) up to `redirect::MAX_REDIRECTS` (20); the request is rebuilt per hop, so the
//    core's credential rule holds (cookies recomputed by the jar for the new URL; no Authorization is ever sent).
// 9. CONNECTIONS — plain-HTTP keep-alive sockets are parked per origin and reused; at most `MAX_PER_ORIGIN` (=
//    `http_core::MAX_H1_PER_ORIGIN`, the no_std const the host pool reads too — ONE limit, NETDEBT2 SR113) are
//    open to one origin, and `sockets::SOCKETS` in all (sockets.rs says when parked ones are closed). A TLS session lives inside `with_session`'s closure, so an
//    https request is one connection with `Connection: close`.
//
// SECURITY POLICY (SR86 AETHERORIGIN). Its CORS / CSP / mixed-content / SRI / Referrer modules live in
// handlers/aether/src/security (std, host-only) and are not linked here. This program runs no script and fetches two kinds of
// sub-resource, pictures and the page's icon; parts.rs `one` fetches both, and its rule is [`Worker::fetch_sub`]
// (FONTSIZE, SR10610): what a page that came over `https` holds is asked for over `https` or not at all. The parts of SR86 that live in the shared cores ARE the ones used: the RFC 6265bis jar (cookie.rs) and the
// redirect credential rule (redirect.rs). Nothing is re-implemented here, so there is no second switch.
//
// WIRE, one line per navigation:
// `:: AETHER: net url=<final url> status=<n> bytes=<decoded body> ms=<n> tls=<1.3|1.2|off> [cipher=<name>] proto=<h2|h1>
//  hops=<n> conn=<new|reused> coding=<identity|gzip|deflate|br> [issuer=<CN>] -> PASS|FAIL [reason=<why> code=<n>] ::`
// — PASS when a final answer arrived (any status: a 404 page is a page); FAIL names the stage (`dns`, `connect`,
// `tls-<why>`, `h2-protocol`, `timeout`, ...).
//
// AETHERLIB (LEDGER SR193): steps 2, 3's retry, 4's refusals, 8 and 9's pool are SEQUENCED by one std-free model,
// handlers/aether/src/net/fetchseq.rs, linked here by `#[path]` (R104, the AETHERSCALE shape) and driven on the host by a
// stub: the answer cache, the keep-alive pool, the hop order, the redirect count and the `reason=` words live there; this
// file implements its `Io` over vein_ring3 + http_core (the `Elf` below) and writes the wire line from its `Nav`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use http_core::cookie::{parse_set_cookie, CookieContext, CookieJar};
use http_core::encoding::{self, Coding};
use http_core::h1::{self, BodyDecoder};
use http_core::h2::H2Conn;
use http_core::url::Url;
use http_core::{redirect, Conn, Headers};
use vein_core::client::Transport as VeinTransport;
use vein_ring3::net::{Tcp, ECANCELED};
use vein_ring3::tls::TlsContext;
use tls_core::x509::TrustStore;
use tls_core::CryptoProvider;

use crate::parts::{self, Host};
use crate::pdf::Got;
use crate::sockets::{self, Permit, Sock, BUSY, EMFILE, ENFILE};
use crate::thread::{self, Lock, WORKERS};
use crate::Line;

// AETHERLIB (SR193): the sequencer's model — the bytes the host test drives (handlers/aether/src/net/fetchseq.rs).
#[allow(dead_code)]
#[path = "../../../../handlers/aether/src/net/fetchseq.rs"]
pub(crate) mod fetchseq;
use fetchseq::{fail, Fail, Gate, Session};
pub use fetchseq::Asker;
// AETHER-ELF-FILE-REACH (SR10590): what a page's or the person's address resolves to, host-tested the same way.
#[path = "../../../../handlers/aether/src/net/pageaddr.rs"]
mod pageaddr;
pub use pageaddr::{given, icon, is_net, link, picture, To};
/// The host's test has no network: a list of answers stands for it, and the requests are written down.
#[cfg(test)]
#[path = "../../../../handlers/aether/tests/elf_chrome/stand.rs"]
pub mod stand;

/// The per-origin HTTP/1.1 connection cap: http_core's shared `MAX_H1_PER_ORIGIN` (NETDEBT SR97), the SAME constant
/// the host transport's pool reads (NETDEBT2 SR113) — never a copy.
pub const MAX_PER_ORIGIN: usize = http_core::MAX_H1_PER_ORIGIN;
/// Every navigation (all hops, DNS, connect, TLS, body) finishes inside this or ends `timeout`.
pub const FETCH_MS: u64 = 30_000;
/// The largest body read, and the most one decodes to; Aether's file pages stop at 1 MiB, the network at 4.
pub(crate) const BODY_MAX: usize = 4 * 1024 * 1024; // PDF4KERNEL (B999): a PDF off the network too (pdf.rs CAP)
const UA: &str = "Mozilla/5.0 (UnaOS) Aether/1";
const ACCEPT: &str = "text/html,application/xhtml+xml,text/plain;q=0.9,*/*;q=0.8";

/// `aether <address>`: argv[1] when it is an http(s) URL, a `file:` address or a volume path (SR10590) — the page to open after
/// the first one is reported.
pub fn arg_url() -> Option<String> {
    #[cfg(target_os = "none")]
    let a = una_abi::args()?;
    #[cfg(not(target_os = "none"))]
    let a: Vec<&[u8]> = Vec::new(); // a host's test has none
    let u = core::str::from_utf8(a.get(1)?).ok()?;
    if pageaddr::opens_at_launch(u) { Some(String::from(u)) } else { None }
}

// ---- state --------------------------------------------------------------------------------------------------

/// What one thread fetches with. AETHERLOAD (SR10730): each worker has one for its life ([`Worker::take`]). The window's thread has none:
/// it fetches nothing (SR10735).
struct Net {
    /// The cryptography, with a random source of its own (a `RefCell`): made on a worker's first https fetch, and never another thread's.
    crypto: Option<Box<dyn CryptoProvider>>,
    /// AETHERLIB (SR193): the answer cache — the model's state.
    seq: fetchseq::Seq,
}

/// A provider of the product's cryptography; `None` without entropy, or built without it (as the host's test is).
#[allow(unexpected_cfgs)] // the feature is this program's, which the host's test is not
fn crypto() -> Option<Box<dyn CryptoProvider>> {
    #[cfg(feature = "cryptocore")]
    return vein_ring3::provider::product().ok();
    #[cfg(not(feature = "cryptocore"))]
    None
}

/// The certificate store: read by all threads, written by none. AETHERLOAD (SR10737): there is one, because it may take 12 MiB (with
/// the staged intermediates) of the program's 64. Or the reader's errno when there is none.
type Trust = Result<Arc<TrustStore>, i64>;

/// A store once loaded, or that the volume has none (-ENOENT), holds until the program ends; after any other answer, a busy volume's say,
/// the next https fetch reads again. With `false` its intermediates could not be read: the store serves, and the next page reads again.
static TRUST: Lock<Option<(Trust, bool)>> = Lock::new(None);
/// What it takes of the heap, for the pictures' budget (parts.rs): what the heap grew by, because the blocks its files were read into serve
/// nothing but requests of their own size afterwards (heap.rs).
pub static TRUST_BYTES: AtomicU64 = AtomicU64::new(0);

/// The store: loaded once, by a worker when the program starts ([`Worker::warm`]); an https fetch before that waits for it here. The
/// window's thread never does.
/// `page`: it is for a page, and not for a part of one.
fn trust(p: &dyn CryptoProvider, page: bool) -> Trust {
    trust_by(page, || {
        use vein_ring3::trust::{self, INTERS_MAX, INTERS_PATH, ROOTS_MAX, ROOTS_PATH};
        // `vein_ring3::trust::load`'s files and rules, in less memory: with that one the heap grew by 41 MiB for the same store.
        let (mut s, _) = trust::parse(&whole(ROOTS_PATH, ROOTS_MAX)?).map_err(|f| f.errno())?;
        let all = match whole(INTERS_PATH, INTERS_MAX) {
            Ok(text) => {
                pool(&mut s, core::str::from_utf8(&text).unwrap_or(""));
                true
            }
            Err(una_abi::ENOENT) => true,
            Err(e) => {
                Line::new(b":: AETHER: trust inters=unread code=").dec(e).put(b" -> no intermediate pool until the next page ::").wire();
                false
            }
        };
        s.ct = trust::load_ct(p);
        Ok((s, all))
    })
}

/// The certificates of `text` into the store's untrusted pool, one after the other, so that their bytes are never all there twice.
fn pool(s: &mut TrustStore, text: &str) {
    let _ = s.intermediates.try_reserve_exact(text.matches("-----BEGIN CERTIFICATE-----").count());
    for one in text.split_inclusive("-----END CERTIFICATE-----") {
        s.add_intermediates_pem(one);
    }
}

/// The file whole, or the refusal, in one buffer of its size (`read_whole` takes a second one of twice that for the last piece, QUEUE
/// WHOLEREAD2).
fn whole(path: &str, max: usize) -> Result<Vec<u8>, i64> {
    use vein_ring3::files;
    let size = match files::stat(path.as_bytes()) {
        Ok(s) if s.kind == 0 && s.size <= max as u64 => s.size as usize,
        _ => return files::read_whole(path.as_bytes(), max),
    };
    let mut v = Vec::new();
    v.try_reserve_exact(size).map_err(|_| una_abi::ENOMEM)?;
    v.resize(size, 0);
    let n = files::read_whole_into(path.as_bytes(), &mut v)?;
    v.truncate(n);
    Ok(v)
}

fn trust_by(page: bool, load: impl FnOnce() -> Result<(TrustStore, bool), i64>) -> Trust {
    let mut at = TRUST.lock();
    if let Some((t, all)) = &*at {
        if *all || !page {
            return t.clone();
        }
    }
    let (t0, room) = (clock(), parts::alone());
    // (live, live and free)
    let heap = || {
        let live = crate::HEAP.usage().0;
        (live, live + crate::HEAP.spare())
    };
    let was = heap();
    let (t, all): (Trust, bool) = match load() {
        Ok((s, all)) => (Ok(Arc::new(s)), all),
        Err(e) => (Err(e), true),
    };
    // What another worker's fetch took meanwhile is counted too: a few MiB at most, on the safe side.
    let now = heap();
    let (live, grown) = (now.0.saturating_sub(was.0) as u64, now.1.saturating_sub(was.1) as u64);
    TRUST_BYTES.fetch_max(live.max(grown), Ordering::Relaxed);
    drop(room);
    let (roots, inters) = t.as_ref().map_or((0, 0), |s| (s.anchors.len(), s.intermediates.len()));
    let mut l = Line::new(b":: AETHER: trust roots=");
    l.dec(roots as i64).put(b" inters=").dec(inters as i64).put(b" kib=").dec(live as i64 / 1024).put(b" grown=").dec(grown as i64 / 1024).put(b" peak=").dec(crate::HEAP.usage().1 as i64 / 1024).put(b" ms=").dec(clock().saturating_sub(t0) as i64).put(b" code=").dec(*t.as_ref().err().unwrap_or(&0)).put(b" ::");
    l.wire();
    match (&t, &*at) {
        (Err(_), Some((old, _))) => return old.clone(), // the one without its intermediates still serves
        (Ok(_) | Err(una_abi::ENOENT), _) => *at = Some((t.clone(), all)),
        _ => {}
    }
    t
}

/// The code of a page that needs the certificate store when there is none to be had; no errno.
pub const NO_STORE: i64 = -10_001;

/// The code of a lookup that found no free place in the kernel for [`LOOKUP_MS`]; no errno (-EAGAIN is a page's that got no thread).
pub const NO_LOOKUP: i64 = -10_002;
const LOOKUP_MS: u64 = if cfg!(test) { 300 } else { 10_000 };

/// What the browser says of a page of the network that failed with `code`: the heading, the sentence, and what stands before the address on
/// the status line. Wording for the owner. Each is what is known and no more. The kernel tells a program that has all it may have ([`EMFILE`]) from
/// a machine that is full ([`ENFILE`]) and from no network; [`BUSY`] is this program's own count. `None`: only the code is known.
pub fn why(code: i64) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match code {
        ENFILE => ("No connection is free", "every network connection this computer has is taken. Closing Aether, or another program that uses the network, frees some.", "no connection is free: "),
        EMFILE | BUSY => ("No connection is free", "Aether's own connections are all in use by other pages. Close one of them, or wait until it is loaded, and try again.", "no connection is free: "),
        NO_LOOKUP => ("Not looked up", "its name could not be looked up just now, because too many names are being looked up. Try again in a moment.", "not looked up: "),
        una_abi::ENODEV => ("No network", "this computer is not connected to a network: the network cable is not connected, or there is no network adapter that works, or the network gave no address.", "no network: "),
        NO_STORE => ("Cannot check who this is", "the list of certificate authorities this computer trusts is missing or could not be read, and without it no https page is opened.", "no certificates: "),
        una_abi::ENOENT => ("Not found", "the lookup of its name failed. There is no such name, or the network gave no answer.", "not found: "),
        _ => return None,
    })
}

/// The cookies, for every thread: taken for the reading of a request's and for the storing of an answer's.
static JAR: Lock<Option<CookieJar>> = Lock::new(None);
/// The answer caches of the workers that left.
static SPARE: Lock<Vec<fetchseq::Seq>> = Lock::new(Vec::new());

/// When each worker's fetch ends, by its slot.
static ENDS: [AtomicU64; WORKERS] = [const { AtomicU64::new(0) }; WORKERS];

fn end() -> &'static AtomicU64 {
    &ENDS[thread::me().unwrap_or(0)]
}

/// Milliseconds since boot; on a host, where the program's clock stands still, the host's own.
#[cfg(not(test))]
pub use crate::sys::now_ms as clock;
#[cfg(test)]
pub fn clock() -> u64 {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}

/// vein_ring3's wait hook, one for all threads: false (→ ECANCELED) once this worker's fetch has passed its deadline, what it fetches is
/// no longer wanted, or the program ends. The window's thread waits for nothing.
fn tick() -> bool {
    has_time()
}

/// Whether the load this worker has under way may go on: its own time, and nobody else's (SR10656).
pub fn has_time() -> bool {
    !thread::ended() && clock() < end().load(Ordering::Relaxed) && thread::me().is_some_and(parts::may_wait)
}

// ---- failure ----------------------------------------------------------------------------------------------

/// http_core's error, named for the wire: the table is fetchseq's (HTTPFAIL SR212), the errnos the `Elf`'s.
fn http_fail(e: &http_core::Error) -> Fail {
    fetchseq::http_fail::<Elf<'static>>(e)
}

// ---- the byte stream http_core reads: any vein Transport (a Tcp, a TLS session) ------------------------------

struct Wire<'a, T: VeinTransport + ?Sized>(&'a mut T);

fn io_err(e: i64) -> http_core::Error {
    if e == ECANCELED {
        http_core::Error::Timeout
    } else {
        http_core::Error::Io(alloc::format!("errno {}", e))
    }
}

impl<T: VeinTransport + ?Sized> http_core::Transport for Wire<'_, T> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, http_core::Error> {
        self.0.recv(buf).map_err(io_err)
    }
    fn write_all(&mut self, data: &[u8]) -> Result<(), http_core::Error> {
        self.0.send_all(data).map_err(io_err)
    }
}

/// One answer, body still content-coded.
struct Resp {
    status: u16,
    headers: Headers,
    body: Vec<u8>,
    /// The connection may carry the next request (§9.3, nothing buffered past the message).
    keep: bool,
}

// ---- a PDF too long to hold (PDFRANGES, LEDGER SR10656) ---------------------------------------------------------

/// The longest PDF taken off the network, onto the disk, and the most that all of them there take together (`spool::Own`).
pub const SPOOL_MAX: u64 = 512 << 20;
/// All of its loading ends inside this; no byte for [`FETCH_MS`] ends it sooner. (What came is not
/// shown meanwhile: QUEUE PDFNETPROGRESS.)
const SPOOL_MS: u64 = if cfg!(test) { 5_000 } else { 120_000 };

/// What this navigation does with a PDF longer than [`BODY_MAX`], and what became of it.
#[derive(Default)]
struct Long {
    /// It may go to the disk: the caller opens it from there.
    may: bool,
    began: u64,
    file: Option<crate::pdf::Volume>,
    /// The answer is a PDF, and why it is not all here.
    why: Option<&'static str>,
}

/// An answer's body as it comes in: kept, or once it is too long for that and is a PDF, written to a file of its own.
struct Body<'a> {
    /// What is not on the disk (yet, when there is a file).
    kept: Vec<u8>,
    long: &'a mut Long,
    ctype: String,
    coded: bool,
    whole: bool,
    /// How long the answer says it is.
    said: Option<u64>,
    req: Vec<u8>,
}

impl<'a> Body<'a> {
    fn new(long: &'a mut Long, status: u16, h: &Headers) -> Body<'a> {
        (long.file, long.why) = (None, None);
        let ctype = h.get("content-type").map(String::from).unwrap_or_default();
        let said = h.get("content-length").and_then(|v| v.trim().parse().ok());
        Body { kept: Vec::new(), long, ctype, coded: !encoding::content_codings(h).is_empty(), whole: status == 200, said, req: Vec::new() }
    }

    fn is_pdf(&self) -> bool {
        self.long.file.is_some() || crate::pdf::is_pdf(&self.ctype, &self.kept)
    }

    fn add(&mut self, chunk: Vec<u8>) -> Result<(), Fail> {
        if self.long.may && self.whole && self.is_pdf() {
            // It is coming in: longer than a page may take, not for ever.
            end().store((clock() + FETCH_MS).min(self.long.began + SPOOL_MS), Ordering::Relaxed);
        }
        let len = self.kept.len() + chunk.len();
        if self.long.file.is_none() && len <= BODY_MAX {
            self.kept.try_reserve(chunk.len()).map_err(|_| fail("body-memory", una_abi::ENOMEM))?;
            self.kept.extend_from_slice(&chunk);
            return Ok(());
        }
        if self.long.file.is_none() {
            // Its first bytes say it is one, whatever its type says: no other answer goes to the disk.
            let head = &self.kept[..self.kept.len().min(1024)];
            if !self.long.may || !self.whole || self.coded || !head.windows(5).any(|w| w == b"%PDF-") {
                return Err(fail("body-too-large", BODY_MAX as i64));
            }
            let said = self.said.unwrap_or(0);
            if said > SPOOL_MAX {
                return Err(fail("pdf-too-large", una_abi::E2BIG));
            }
            self.long.file = Some(crate::pdf::Volume::spool(said).map_err(|why| fail(why, if why == "pdf-no-room" { una_abi::E2BIG } else { una_abi::EIO }))?);
            let mut kept = core::mem::take(&mut self.kept);
            self.write(&mut kept)?;
        }
        // Whole pieces only: a chunk is one packet's 1,446 bytes, and each write is a commit of the volume (some 80 ms in QEMU).
        self.kept.try_reserve(chunk.len()).map_err(|_| fail("body-memory", una_abi::ENOMEM))?;
        self.kept.extend_from_slice(&chunk);
        let whole = self.kept.len() / una_abi::PATH_IO_MAX * una_abi::PATH_IO_MAX;
        if whole == 0 {
            return Ok(());
        }
        let mut b = core::mem::take(&mut self.kept);
        self.write(&mut b[..whole])?;
        b.drain(..whole);
        self.kept = b;
        Ok(())
    }

    /// `b` is sealed where it stands, and written.
    fn write(&mut self, b: &mut [u8]) -> Result<(), Fail> {
        let Some(f) = &mut self.long.file else { return Ok(()) };
        // The network is asked for the time only while it waits; behind a slow disk there is always a packet ready.
        if !has_time() {
            return Err(fail("timeout", vein_ring3::net::ECANCELED));
        }
        let len = f.len + b.len() as u64;
        if len > SPOOL_MAX {
            return Err(fail("pdf-too-large", una_abi::E2BIG));
        }
        if !f.room(len) {
            return Err(fail("pdf-no-room", una_abi::E2BIG));
        }
        // Still busy when the load's time ends: that is slow, not full.
        f.append(b, &mut self.req).map_err(|e| {
            let why = match e {
                una_abi::EAGAIN => "timeout",
                una_abi::EACCES => "pdf-no-write", // a FAT root takes no person's files
                _ => "pdf-disk",
            };
            fail(why, e)
        })
    }

    /// The body, or its failure told to the page that stands in for a PDF.
    fn done(mut self, mut r: Result<(), Fail>) -> Result<Vec<u8>, Fail> {
        let pdf = self.is_pdf();
        if self.long.file.is_some() {
            let mut rest = core::mem::take(&mut self.kept);
            r = r.and_then(|()| self.write(&mut rest));
            if let (Ok(()), Some(f)) = (&r, &self.long.file) {
                f.whole();
            }
        }
        r.map(|()| self.kept).inspect_err(|f| {
            self.long.file = None;
            self.long.why = pdf.then_some(match f.why {
                "body-too-large" if self.coded => "net-compressed",
                "body-too-large" => "net-too-large",
                "body-memory" => "net-memory",
                "pdf-too-large" => "net-over-cap",
                "pdf-no-room" => "net-no-room",
                "pdf-no-home" => "net-no-home",
                "pdf-no-write" => "net-no-write",
                "pdf-disk" => "net-disk",
                "timeout" => "net-timeout",
                _ => "net-lost",
            });
        })
    }
}

/// Send `head` and read one whole response over `t`.
fn exchange<T: VeinTransport + ?Sized>(t: &mut T, head: &[u8], said_close: bool, long: &mut Long) -> Result<Resp, Fail> {
    let mut c = Conn::new(Wire(t));
    c.send(head, &[]).map_err(|e| http_fail(&e))?;
    let (rh, framing) = c.read_head("GET").map_err(|e| http_fail(&e))?;
    let mut dec = BodyDecoder::new(framing);
    let mut body = Body::new(long, rh.status, &rh.headers);
    let r = loop {
        match c.read_body(&mut dec).map_err(|e| http_fail(&e)) {
            Ok(Some(chunk)) => {
                if let Err(e) = body.add(chunk) {
                    break Err(e);
                }
            }
            Ok(None) => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    let body = body.done(r)?;
    let keep = h1::keep_alive(&rh, framing, said_close) && c.buffered() == 0;
    Ok(Resp { status: rh.status, headers: rh.headers, body, keep })
}

/// One GET over HTTP/2 (the server chose `h2` by ALPN): the preface and SETTINGS exchange, one stream, the whole
/// answer. A protocol failure (GOAWAY, RST_STREAM, a malformed frame) is `h2-protocol`; the transport's own errors
/// keep their names (`timeout`, `io`).
fn exchange_h2<T: VeinTransport + ?Sized>(t: &mut T, authority: &str, target: &str, h: &Headers, long: &mut Long) -> Result<Resp, Fail> {
    let h2_fail = |e: http_core::Error| match &e {
        http_core::Error::Io(s) if !s.starts_with("errno") => fail("h2-protocol", vein_ring3::tls::EPROTO),
        _ => http_fail(&e),
    };
    let mut c = H2Conn::handshake(Wire(t)).map_err(h2_fail)?;
    let id = c.send_request("GET", "https", authority, target, h, &[]).map_err(h2_fail)?;
    let (status, headers) = c.read_head(id).map_err(h2_fail)?;
    let mut body = Body::new(long, status, &headers);
    let r = loop {
        match c.read_data(id).map_err(h2_fail) {
            Ok(Some(chunk)) => {
                if let Err(e) = body.add(chunk) {
                    let _ = c.cancel(id);
                    break Err(e);
                }
            }
            Ok(None) => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    let body = body.done(r)?;
    c.close_stream(id);
    Ok(Resp { status, headers, body, keep: false })
}

// ---- the sequencer's I/O over this program's syscalls (AETHERLIB SR193) ----------------------------------------

/// One encoded GET: the HTTP/1.1 head, and the target and fields an h2 stream sends instead.
struct Req {
    head: Vec<u8>,
    target: String,
    h: Headers,
}

/// `fetchseq::Io` over vein_ring3 (sockets, SYS_RESOLVE, TLS) and http_core (framing, the jar, the redirect rule).
struct Elf<'a> {
    crypto: &'a mut Option<Box<dyn CryptoProvider>>,
    trust: Option<Arc<TrustStore>>,
    at: Contact,
    /// SR10656: what becomes of a PDF too long to hold; this load's own.
    long: Long,
}

/// The host a fetch speaks to, and for whom.
struct Contact {
    /// FONTSIZE (SR10610): set when what is fetched is a part of a page ([`Worker::fetch_sub`]).
    sub: Option<Sub>,
    /// The host and port asked, until an answer came.
    asking: Option<(String, u16)>,
    /// AETHERLOAD (SR10730): this is the page's first contact with it: the other workers wait for what it finds.
    trying: bool,
    /// It took the request: what goes wrong from here is not the host's silence.
    reached: bool,
}

/// FONTSIZE (SR10610): the page a picture or an icon is fetched for.
struct Sub {
    /// The page's number (parts.rs), which knows the hosts it asked.
    page: u64,
    /// The page came over `https`: no hop leaves it.
    secure: bool,
    /// The page's site, which decides what cookies go; a page of the volume has none.
    site: Option<String>,
}

impl Contact {
    /// A host that gave the page's parts no answer once is not asked again for that page; while one worker tries it, the others wait.
    fn refused(&mut self) -> Result<(), i64> {
        let (Some(sub), Some(at)) = (&self.sub, &self.asking) else { return Ok(()) };
        while !self.trying {
            match parts::host(sub.page, at) {
                None => self.trying = true,
                Some(Host::There) => break,
                Some(Host::Gone(code)) => return Err(code),
                Some(Host::Trying) if tick() => crate::sys::sleep_ms(10),
                Some(Host::Trying) => return Err(ECANCELED),
            }
        }
        Ok(())
    }

    /// The host took the connection (and, for TLS, the handshake).
    fn reached(&mut self) {
        self.reached = true;
        if core::mem::take(&mut self.trying) {
            self.found(Some(Host::There));
        }
    }

    fn found(&self, h: Option<Host>) {
        if let (Some(sub), Some(at)) = (&self.sub, &self.asking) {
            parts::host_is(sub.page, at, h);
        }
    }

    /// A socket's permit. A page's document goes before what other pages hold.
    fn permit(&self) -> Result<Permit, i64> {
        sockets::permit(parts::rank, tick)
    }

    /// `f` asks the kernel for a socket: one that this program may not have more of, or that the machine has none of, is waited for,
    /// [`sockets::WAIT_MS`] at most.
    fn patient<T>(&self, mut f: impl FnMut() -> Result<T, i64>) -> Result<T, i64> {
        let till = clock() + sockets::WAIT_MS;
        loop {
            match f() {
                Err(e @ (EMFILE | ENFILE)) => {
                    if clock() >= till || !tick() {
                        return Err(e);
                    }
                    crate::sys::sleep_ms(50);
                }
                r => return r,
            }
        }
    }

    /// `f` looks a name up, with a permit. The kernel gives one program 2 lookups at a time (SR10746) and says -EAGAIN when it waited
    /// about 2 s in vain for one; nothing was asked of the network. It is asked again for [`LOOKUP_MS`], within what the page may take; then the
    /// answer is [`NO_LOOKUP`]. No permit is held between. Parts of pages and the pages of tabs in the back have one of the two
    /// together, so that names nobody answers for never hold up the tab on view.
    fn lookup(&self, mut f: impl FnMut() -> Result<[u8; 4], i64>) -> Result<[u8; 4], i64> {
        let _turn = Turn::take()?;
        let till = clock() + LOOKUP_MS;
        loop {
            let r = {
                let _one = self.permit()?;
                f()
            };
            if r != Err(una_abi::EAGAIN) {
                return r;
            }
            if clock() >= till || !tick() {
                return Err(NO_LOOKUP);
            }
            crate::sys::sleep_ms(100);
            #[cfg(test)]
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// `f` connects: for a part of a page, in [`SUB_CONNECT_MS`] at most.
    fn connecting<T>(&self, f: impl FnOnce() -> T) -> T {
        let (at, whole) = (end(), end().load(Ordering::Relaxed));
        if self.sub.is_some() {
            at.store(whole.min(clock() + SUB_CONNECT_MS), Ordering::Relaxed);
        }
        let r = f();
        at.store(whole, Ordering::Relaxed);
        r
    }
}

/// The one lookup that everything has under way together which the tab on view does not wait for.
struct Turn(());
static TURN: AtomicBool = AtomicBool::new(false);

impl Turn {
    /// `None`: the tab on view waits for this one, which needs none. [`BUSY`]: what this worker does is over before it came.
    fn take() -> Result<Option<Turn>, i64> {
        loop {
            if parts::rank() == sockets::FRONT {
                return Ok(None);
            }
            if !TURN.swap(true, Ordering::Acquire) {
                return Ok(Some(Turn(())));
            }
            if !tick() {
                return Err(BUSY);
            }
            crate::sys::sleep_ms(10);
            #[cfg(test)]
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        TURN.store(false, Ordering::Release);
    }
}

impl fetchseq::Io for Elf<'_> {
    type Conn = Sock;
    type Req = Req;
    type Resp = Resp;
    type Ctx = CookieContext;
    type Issuer = vein_ring3::Verified;
    const CANCELED: i64 = ECANCELED;
    const EIO: i64 = una_abi::EIO;
    const EPROTO: i64 = vein_ring3::tls::EPROTO;
    const MAX_REDIRECTS: usize = redirect::MAX_REDIRECTS;
    const PER_ORIGIN: usize = MAX_PER_ORIGIN;

    fn now(&mut self) -> u64 {
        clock()
    }

    fn parked(&mut self, origin: &str) -> Option<Sock> {
        sockets::parked(origin)
    }

    fn park(&mut self, origin: String, s: Sock) {
        sockets::park(origin, s, MAX_PER_ORIGIN);
    }

    fn resolve(&mut self, host: &str) -> Result<[u8; 4], i64> {
        self.at.refused()?;
        self.at.lookup(|| vein_ring3::net::resolve(host))
    }

    fn connect(&mut self, ip: [u8; 4], port: u16) -> Result<Sock, i64> {
        self.at.reached = false; // a parked socket may have failed before
        self.at.refused()?;
        let permit = self.at.permit()?;
        let tcp = self.at.patient(|| self.at.connecting(|| Tcp::connect(ip, port)))?;
        Ok(Sock::new(Some(tcp), permit))
    }

    fn context(&mut self, cross_site: bool, partition: Option<String>) -> CookieContext {
        match &self.at.sub {
            None => CookieContext { cross_site, top_level_navigation: true, safe_method: true, partition },
            // FONTSIZE (SR10610): `partition` is the site of the address asked; a part of a page is no navigation.
            Some(s) => CookieContext { cross_site, top_level_navigation: false, safe_method: true, partition: s.site.clone() },
        }
    }

    fn request(&mut self, url: &Url, tls: bool, ctx: &CookieContext) -> Option<Req> {
        self.at.asking = Some((url.hostname(), url.port_or_default().unwrap_or(if tls { 443 } else { 80 })));
        self.at.reached = false;
        let mut target = url.pathname();
        if target.is_empty() {
            target.push('/');
        }
        target.push_str(&url.search());
        let mut h = Headers::new();
        let _ = h.set("User-Agent", UA);
        let _ = h.set("Accept", ACCEPT);
        let _ = h.set("Accept-Encoding", encoding::ACCEPT_ENCODING);
        let _ = h.set("Connection", if tls { "close" } else { "keep-alive" });
        let unix = vein_ring3::sys::unix_time().unwrap_or(0);
        if let Some(c) = JAR.lock().get_or_insert_with(CookieJar::new).cookie_header_in(url, unix, true, ctx) {
            let _ = h.set("Cookie", &c);
        }
        let head = h1::encode_request_head("GET", &target, &url.host_str(), &h, None).ok()?;
        Some(Req { head, target, h })
    }

    fn exchange(&mut self, c: &mut Sock, req: &Req) -> Result<(Resp, bool), Fail> {
        let c = c.tcp.as_mut().ok_or(fail("io", una_abi::EIO))?;
        self.at.reached();
        exchange(c, &req.head, false, &mut self.long).map(|r| {
            let keep = r.keep;
            (r, keep)
        })
    }

    fn tls_ready(&mut self) -> Result<(), Gate> {
        if self.crypto.is_none() {
            *self.crypto = crypto();
        }
        let p = self.crypto.as_deref().ok_or(Gate::NoProvider)?;
        // Loading the store is no wait for the network: neither the fetch's time nor the page's runs.
        let (t0, page) = (clock(), self.at.sub.as_ref().map(|s| s.page));
        page.inspect(|id| parts::waits(*id, false));
        let t = trust(p, self.at.sub.is_none()); // VEINTLS: /system/trust/roots.pem, the intermediates, the CT list
        page.inspect(|id| parts::waits(*id, true));
        end().fetch_add(clock().saturating_sub(t0), Ordering::Relaxed);
        // `vein_ring3::TlsSetup::verify`'s order: the provider, the store, the clock.
        self.trust = Some(t.map_err(Gate::NoTrustStore)?); // BUSYACCOUNTS (SR10241): the gate carries the reader's errno, so an unreadable store already says so
        if !vein_ring3::clock::is_set() {
            return Err(Gate::NoClock(una_abi::EAGAIN));
        }
        Ok(())
    }

    fn tls_exchange(&mut self, c: &mut Sock, url: &Url, req: &Req) -> Result<Session<Resp, vein_ring3::Verified>, (&'static str, i64)> {
        let none = ("tls-no-context", 0);
        let c = c.tcp.as_mut().ok_or(none)?;
        let store = self.trust.as_deref().ok_or(none)?;
        let ctx_tls = TlsContext { provider: self.crypto.as_deref().ok_or(none)?, store, clock: &vein_ring3::clock::SysClock };
        let long = &mut self.long;
        let host = url.hostname();
        let authority = url.host_str();
        // NETDEBT2 (SR113): offer h2 first; the server's choice picks the exchange.
        let at = &mut self.at;
        let done = vein_ring3::tls::with_session_alpn(c, &host, &ctx_tls, vein_ring3::tls::ALPN_H2_HTTP1, |s, v| {
            at.reached();
            let h2 = s.is_h2();
            let out = if h2 { exchange_h2(s, &authority, &req.target, &req.h, long) } else { exchange(s, &req.head, true, long) };
            Session { out, ver: s.version(), cipher: s.cipher(), h2, issuer: v, late: None }
        });
        match done {
            Err(f) => Err((f.why, f.errno)),
            Ok((mut s, tf)) => {
                s.late = tf.map(|f| (f.why, f.errno));
                Ok(s)
            }
        }
    }

    fn store_cookies(&mut self, url: &Url, r: &Resp, ctx: &CookieContext) {
        self.at.asking = None;
        let unix = vein_ring3::sys::unix_time().unwrap_or(0);
        let mut jar = JAR.lock();
        for v in r.headers.get_all("set-cookie") {
            // AETHERLOAD (SR10734): a page of the volume has no partition: a cookie for one would be kept as everyone's.
            if ctx.partition.is_none() && parse_set_cookie(v).is_some_and(|c| c.partitioned) {
                continue;
            }
            jar.get_or_insert_with(CookieJar::new).set_cookie_in(url, v, unix, true, ctx);
        }
    }

    fn status(&self, r: &Resp) -> u16 {
        r.status
    }

    fn next_hop(&mut self, r: &Resp, url: &Url) -> Option<Result<Url, ()>> {
        let next = redirect::next_hop(r.status, "GET", url, r.headers.get("location"))?.map(|h| h.url).map_err(|_| ());
        if !self.at.sub.as_ref().is_some_and(|s| s.secure) {
            return Some(next);
        }
        // An `https` address that sends to its own `http` twin would only be asked again. One that sends to itself, as with a cookie
        // it has just set, is asked again, up to `MAX_REDIRECTS`.
        Some(next.and_then(|n| {
            let twin = n.scheme() == "http";
            upgraded(n).and_then(|n| if twin && n.serialize(true) == url.serialize(true) { Err(()) } else { Ok(n) })
        }))
    }
}

// ---- the navigation ---------------------------------------------------------------------------------------

/// FONTSIZE (SR10610): `u` over `https`: the same host, path and query, and the same port when it names one.
fn upgraded(mut u: Url) -> Result<Url, ()> {
    if u.scheme() == "http" {
        u.set_protocol("https");
    }
    if u.scheme() == "https" { Ok(u) } else { Err(()) }
}

/// FONTSIZE (SR10610): how long a part of a page waits for a connection.
const SUB_CONNECT_MS: u64 = 4_000;

/// AETHERLOAD (SR10730): what a worker fetches with.
pub struct Worker(Net);

impl Worker {
    pub fn take() -> Worker {
        Worker(Net { crypto: None, seq: SPARE.lock().pop().unwrap_or(fetchseq::Seq::new()) })
    }
    /// Load the certificate store, and say on the wire what it takes.
    pub fn warm(&mut self) {
        self.0.crypto = crypto();
        if let Some(p) = &self.0.crypto {
            let _ = trust(p.as_ref(), true); // the next https fetch reads it again if it must
        }
    }
    pub fn give_back(self) {
        SPARE.lock().push(self.0.seq);
    }

    /// Fetch `url` (an absolute http/https URL) as a top-level navigation asked for by `by`: the final URL without its fragment is the
    /// page's path (its relative hrefs resolve against it). Writes the `:: AETHER: net` line, as every fetch does.
    pub fn fetch_page(&mut self, url: &str, by: &Asker) -> parts::Fetched {
        fetch_by(&mut self.0, url, by, None, true)
    }

    /// FONTSIZE (SR10610): [`Worker::fetch_page`] for a part of the page `id` at `page` (a URL, or a path of the volume). When the page came over
    /// `https`, an `http` address, the first or one it is sent on to, is asked for over `https`, and what does not answer there fails: no
    /// request is made over `http`. Its cookies are those of a part of that page, not of a navigation. A host and port that gave no
    /// answer are not asked again for that page. The page's allowance runs while it waits (parts.rs).
    pub fn fetch_sub(&mut self, id: u64, page: &str, url: &str) -> Result<(Vec<u8>, String), i64> {
        let base = Url::parse(page).ok();
        let secure = base.as_ref().is_some_and(|b| b.scheme() == "https");
        let site = base.as_ref().and_then(fetchseq::site_of);
        let by = Asker::Page(site.clone());
        let mut to = String::from(url);
        if secure {
            to = Url::parse(url).map_err(|_| ()).and_then(upgraded).map_err(|_| una_abi::EINVAL)?.serialize(false);
        }
        parts::waits(id, true);
        let r = fetch_by(&mut self.0, &to, &by, Some(Sub { page: id, secure, site }), false);
        parts::waits(id, false);
        match r.got? {
            (Got::Bytes(body), shown) => Ok((body, shown)),
            (Got::File(_), _) => Err(una_abi::EIO), // never: a part of a page is not put on the disk
        }
    }
}

/// AETHERLOAD (SR10733): the page at `path` asks, by one of its links.
pub fn asker(path: &str) -> Asker {
    Asker::Page(Url::parse(path).ok().as_ref().and_then(fetchseq::site_of))
}

/// `may`: a PDF longer than [`BODY_MAX`] comes as a file; for a page alone, never for a part of one.
fn fetch_by(n: &mut Net, url: &str, by: &Asker, sub: Option<Sub>, may: bool) -> parts::Fetched {
    let t0 = clock();
    end().store(t0 + FETCH_MS, Ordering::Relaxed);
    vein_ring3::net::set_tick(Some(tick)); // the one hook of all threads: it is never taken away
    let mut io = Elf {
        crypto: &mut n.crypto,
        trust: None,
        at: Contact { sub, asking: None, trying: false, reached: false },
        long: Long { may, began: t0, ..Long::default() },
    };
    // AETHERLIB (SR193): the model sequences the hops; the values below are the ones this line always read.
    let fetchseq::Nav { cur, out, hops, last } = {
        #[cfg(not(test))]
        let nav = fetchseq::navigate(&mut io, &mut n.seq, by, url);
        #[cfg(test)]
        let nav = stand::navigate(&mut io, by, url);
        nav
    };
    // AETHERLOAD (SR10734): a host is silent when its name, its connection or its handshake failed, or the time ran out. What went wrong
    // after that is that picture's alone: a connection cut in the answer, what the host said wrongly ("body-too-large", "http-framing",
    // "truncated", "h2-protocol", "bad-request"), and that there was no memory for it ("body-memory"). That no socket was free, or that the
    // picture made way for a page, says nothing of the host (SR10736).
    if let Err(f) = &out {
        if matches!(f.code, EMFILE | ENFILE | BUSY | NO_LOOKUP) || parts::yields() {
            if io.at.trying {
                io.at.found(None);
            }
        } else if io.at.trying || io.at.reached && f.why == "timeout" {
            io.at.found(Some(Host::Gone(f.code)));
        }
    }
    let Long { file, mut why, .. } = io.long;
    let ctype = out.as_ref().ok().and_then(|r| r.headers.get("content-type")).map(String::from); // PDF4KERNEL (B999)
    // Undo the content codings (gzip/deflate/br; any other is a named refusal).
    let mut coding: &[u8] = b"identity";
    let out = out.and_then(|r| {
        let codings = encoding::content_codings(&r.headers);
        coding = match codings.last() {
            None => b"identity",
            Some(Coding::Gzip) => b"gzip",
            Some(Coding::Deflate) => b"deflate",
            Some(Coding::Brotli) => b"br",
            Some(_) => b"other",
        };
        if codings.is_empty() {
            return Ok((r.status, r.body));
        }
        // SR10656: the one place a body is decoded in this program.
        encoding::decode_within(&codings, r.body, BODY_MAX).map(|b| (r.status, b)).map_err(|e| {
            let (said, f) = match e {
                encoding::DecodeError::TooLarge => ("net-compressed", fail("body-too-large", BODY_MAX as i64)),
                encoding::DecodeError::NoMemory => ("net-memory", fail("body-memory", una_abi::ENOMEM)),
                e => ("net-lost", http_fail(&http_core::Error::Decode(e))),
            };
            if crate::pdf::is_pdf(r.headers.get("content-type").unwrap_or(""), b"") {
                why = Some(said);
            }
            f
        })
    });
    let ms = clock().saturating_sub(t0);
    let shown = match &cur {
        Ok(u) => u.serialize(true),
        Err(_) => String::from(url),
    };

    let mut l = Line::new(b":: AETHER: net url=");
    l.put(crate::cut(shown.as_bytes(), 80));
    l.put(b" status=").dec(out.as_ref().map_or(0, |(s, _)| *s as i64));
    l.put(b" bytes=").dec(out.as_ref().map_or(0, |(_, b)| file.as_ref().map_or(b.len() as i64, |f| f.len as i64)));
    l.put(b" ms=").dec(ms as i64);
    l.put(b" tls=").put(match last.as_ref().map(|h| h.tls) {
        Some(0x0304) => b"1.3" as &[u8],
        Some(0x0303) => b"1.2",
        _ => b"off",
    });
    if let Some(h) = last.as_ref().filter(|h| h.tls != 0) {
        l.put(b" cipher=").put(h.cipher.as_bytes()); // AETHERNET2 (SR187)
    }
    // `h2`/`h1`, short: the line buffer is 240 bytes.
    l.put(b" proto=").put(if last.as_ref().is_some_and(|h| h.h2) { b"h2" as &[u8] } else { b"h1" });
    l.put(b" hops=").dec(hops as i64);
    l.put(b" conn=").put(if last.as_ref().is_some_and(|h| h.reused) { b"reused" as &[u8] } else { b"new" });
    l.put(b" coding=").put(coding);
    if let Some(v) = last.as_ref().and_then(|h| h.issuer) {
        l.put(b" issuer=").put(crate::cut(v.issuer().as_bytes(), 32));
    }
    match &out {
        Ok(_) => {
            l.put(b" -> PASS ::");
        }
        Err(f) => {
            l.put(b" -> FAIL reason=").put(f.why.as_bytes()).put(b" code=").dec(f.code).put(b" ::");
        }
    }
    l.wire();
    let got = match out {
        Ok((_, body)) => Ok((file.map_or(Got::Bytes(body), Got::File), shown)),
        Err(f) if f.why == "tls-no-trust-store" => Err(NO_STORE),
        Err(f) => Err(if f.code != 0 { f.code } else { una_abi::EIO }),
    };
    parts::Fetched { got, ctype, lost: why }
}
