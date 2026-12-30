// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): the network of AETHER.ELF's host test: a list of answers. What decides where a fetch goes is the program's
//! own (`net.rs`, `fetchseq.rs`, `http_core`'s redirect rule); the sockets and the sessions are stood in for.
use super::fetchseq::{self, fail, Asker, Fail, Gate, Io, Nav, Seq, Session};
use super::*;
use std::sync::{Mutex, MutexGuard};

pub struct Answer {
    pub url: String,
    /// Where it sends the reader on to.
    pub to: Option<String>,
    pub body: Vec<u8>,
    pub cookie: Option<String>,
}

static ANSWERS: Mutex<Vec<Answer>> = Mutex::new(Vec::new());
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Each request that reached a host: the address, its cookies, and how long it may wait to connect.
static SENT: Mutex<Vec<(String, String, u64)>> = Mutex::new(Vec::new());
/// The volume's files that are asked for while a network stands, whether or not one is there.
static READ: Mutex<Vec<String>> = Mutex::new(Vec::new());
static FILES: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());
/// Other programs have every place for a lookup; and they hold every socket.
pub static NO_PLACE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
pub static NO_SOCKET: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// The lookups under way, and the most there were.
static LOOKS: Mutex<(usize, usize)> = Mutex::new((0, 0));
static ONE: Mutex<()> = Mutex::new(());

/// The most lookups at one time.
pub fn looked() -> usize {
    LOOKS.lock().unwrap().1
}

/// The network is `answers` while the guard lives; the program's network state is one for the process, so one test has it at a time, and
/// nothing of the last one's pages is still on its way.
pub fn network(answers: Vec<Answer>) -> MutexGuard<'static, ()> {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    crate::parts::rest();
    crate::sockets::tidy(false);
    crate::spool::disk::format();
    crate::spool::reset();
    *ANSWERS.lock().unwrap() = answers;
    ASKED.lock().unwrap().clear();
    SENT.lock().unwrap().clear();
    READ.lock().unwrap().clear();
    FILES.lock().unwrap().clear();
    *LOOKS.lock().unwrap() = (0, 0);
    g
}

/// The volume holds `bytes` at `path`, until the next [`network`].
pub fn file(path: &str, bytes: Vec<u8>) {
    FILES.lock().unwrap().push((String::from(path), bytes));
}

/// What stands on the volume at `path`.
pub fn read_volume(path: &str) -> Option<Vec<u8>> {
    READ.lock().unwrap().push(String::from(path));
    FILES.lock().unwrap().iter().find(|f| f.0 == path).map(|f| f.1.clone())
}

/// The files of the volume asked for since the last call, in order.
pub fn volume_read() -> Vec<String> {
    core::mem::take(&mut *READ.lock().unwrap())
}

/// The addresses asked for since the last call, in order.
pub fn asked() -> Vec<String> {
    core::mem::take(&mut *ASKED.lock().unwrap())
}

pub fn sent() -> Vec<(String, String, u64)> {
    core::mem::take(&mut *SENT.lock().unwrap())
}

/// The machine has no network adapter; and it has no certificate store.
pub static NO_ADAPTER: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
pub static NO_ROOTS: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// What `n` threads at once are told of the certificate store when reading it answers `code` (0: there is one), and how often it was read.
/// `anew`: the program has just started.
pub fn stores(n: usize, code: i64, anew: bool) -> (Vec<Result<usize, i64>>, usize) {
    stores_by(n, code, anew, true, true)
}

/// [`stores`]; `all`: its intermediates can be read too; `page`: a page asks.
pub fn stores_by(n: usize, code: i64, anew: bool, all: bool, page: bool) -> (Vec<Result<usize, i64>>, usize) {
    if anew {
        *TRUST.lock() = None;
    }
    let reads = core::sync::atomic::AtomicUsize::new(0);
    let one = || {
        trust_by(page, || {
            reads.fetch_add(1, Ordering::Relaxed);
            if code == 0 { Ok((TrustStore::from_pem("").0, all)) } else { Err(code) }
        })
        .map(|s| Arc::as_ptr(&s) as usize)
    };
    let all = std::thread::scope(|s| (0..n).map(|_| s.spawn(one)).collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap()).collect());
    (all, reads.into_inner())
}

/// A lookup of a name there is not, as the kernel answers it.
pub static NO_NAME: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

struct Stand<'a, 'b> {
    elf: &'a mut Elf<'b>,
    url: String,
    cookies: String,
}

impl Stand<'_, '_> {
    /// Whether the host answers at all: it has an answer for some address of it over this scheme.
    fn there(&self) -> bool {
        let of = |u: &str| u.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
        ANSWERS.lock().unwrap().iter().any(|a| of(&a.url) == of(&self.url))
    }
    /// The answer; a host that has none for this address cuts the connection. One that begins `stalls.` says nothing, until the program's
    /// own wait hook ends the wait; one that begins `slow.` takes 60 ms.
    /// Its body comes in pieces, by the program's own `Body`; one from `late.` stops half way until this load's time is over.
    fn answer(&mut self) -> Result<Resp, Fail> {
        // An answer that comes in and is longer than the memory there is.
        if self.url.contains("//long.") {
            return Err(fail("body-memory", una_abi::ENOMEM));
        }
        if self.url.contains("//stalls.") {
            while tick() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            return Err(fail("timeout", ECANCELED));
        }
        if self.url.contains("//slow.") {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        let all = ANSWERS.lock().unwrap();
        let a = all.iter().find(|a| a.url == self.url).ok_or(fail("io", una_abi::EIO))?;
        let whole = a.body.clone();
        let mut headers = Headers::new();
        if let Some(to) = &a.to {
            let _ = headers.set("Location", to);
        }
        if let Some(c) = &a.cookie {
            let _ = headers.set("Set-Cookie", c);
        }
        // One that says it is 300 MB long.
        if self.url.contains("//huge.") {
            let _ = headers.set("Content-Length", "314572800");
        }
        let status = if a.to.is_some() { 302 } else { 200 };
        drop(all); // other hosts answer meanwhile
        let mut body = Body::new(&mut self.elf.long, status, &headers);
        let late = self.url.contains("//late.");
        let (mut r, mut came) = (Ok(()), 0);
        for piece in whole.chunks(30_000) {
            if late && came > whole.len() / 2 {
                while tick() {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            came += piece.len();
            r = body.add(piece.to_vec());
            if r.is_err() {
                break;
            }
        }
        let body = body.done(r)?;
        Ok(Resp { status, headers, body, keep: false })
    }
}

impl Io for Stand<'_, '_> {
    type Conn = Sock;
    type Req = ();
    type Resp = Resp;
    type Ctx = CookieContext;
    type Issuer = ();
    const CANCELED: i64 = ECANCELED;
    const EIO: i64 = una_abi::EIO;
    const EPROTO: i64 = vein_ring3::tls::EPROTO;
    const MAX_REDIRECTS: usize = redirect::MAX_REDIRECTS;
    const PER_ORIGIN: usize = MAX_PER_ORIGIN;
    fn now(&mut self) -> u64 {
        0
    }
    fn parked(&mut self, origin: &str) -> Option<Sock> {
        self.elf.parked(origin)
    }
    fn park(&mut self, origin: String, s: Sock) {
        self.elf.park(origin, s);
    }
    fn resolve(&mut self, _: &str) -> Result<[u8; 4], i64> {
        self.elf.at.refused()?;
        self.elf.at.lookup(|| {
            {
                let mut l = LOOKS.lock().unwrap();
                *l = (l.0 + 1, l.1.max(l.0 + 1));
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            LOOKS.lock().unwrap().0 -= 1;
            match () {
                _ if NO_NAME.load(Ordering::Relaxed) => Err(una_abi::ENOENT),
                _ if NO_PLACE.load(Ordering::Relaxed) => Err(una_abi::EAGAIN),
                _ if NO_ADAPTER.load(Ordering::Relaxed) => Err(una_abi::ENODEV),
                _ => Ok([0; 4]),
            }
        })
    }
    fn connect(&mut self, _: [u8; 4], _: u16) -> Result<Sock, i64> {
        self.elf.at.reached = false;
        self.elf.at.refused()?;
        let permit = self.elf.at.permit()?;
        self.elf.at.patient(|| if NO_SOCKET.load(Ordering::Relaxed) { Err(ENFILE) } else { Ok(()) })?;
        ASKED.lock().unwrap().push(self.url.clone());
        let wait = self.elf.at.connecting(|| end().load(Ordering::Relaxed).saturating_sub(clock()));
        SENT.lock().unwrap().push((self.url.clone(), self.cookies.clone(), wait));
        // A port that drops what is sent to it: the wait runs out.
        if self.url.contains("//drops.") { Err(ECANCELED) } else { Ok(Sock::new(None, permit)) }
    }
    fn context(&mut self, cross_site: bool, partition: Option<String>) -> CookieContext {
        self.elf.context(cross_site, partition)
    }
    fn request(&mut self, url: &Url, tls: bool, ctx: &CookieContext) -> Option<()> {
        self.url = url.serialize(true);
        self.cookies = self.elf.request(url, tls, ctx)?.h.get("Cookie").map(String::from).unwrap_or_default();
        Some(())
    }
    fn exchange(&mut self, _: &mut Sock, _: &()) -> Result<(Resp, bool), Fail> {
        self.elf.at.reached();
        self.answer().map(|r| (r, self.url.contains("//keeps.")))
    }
    fn tls_ready(&mut self) -> Result<(), Gate> {
        if NO_ROOTS.load(Ordering::Relaxed) { Err(Gate::NoTrustStore(una_abi::ENOENT)) } else { Ok(()) }
    }
    fn tls_exchange(&mut self, _: &mut Sock, _: &Url, _: &()) -> Result<Session<Resp, ()>, (&'static str, i64)> {
        // A host that does not speak TLS: the handshake fails.
        if !self.there() && !self.url.contains("//stalls.") {
            return Err(("transport", una_abi::EIO));
        }
        self.elf.at.reached();
        Ok(Session { out: self.answer(), ver: 0x0304, cipher: "", h2: false, issuer: (), late: None })
    }
    fn store_cookies(&mut self, url: &Url, r: &Resp, ctx: &CookieContext) {
        self.elf.store_cookies(url, r, ctx);
    }
    fn status(&self, r: &Resp) -> u16 {
        r.status
    }
    fn next_hop(&mut self, r: &Resp, url: &Url) -> Option<Result<Url, ()>> {
        self.elf.next_hop(r, url)
    }
}

pub fn navigate(elf: &mut Elf<'_>, by: &Asker, url: &str) -> Nav<Resp, vein_ring3::Verified> {
    let Nav { cur, out, hops, .. } = fetchseq::navigate(&mut Stand { elf, url: String::new(), cookies: String::new() }, &mut Seq::new(), by, url);
    Nav { cur, out, hops, last: None }
}
