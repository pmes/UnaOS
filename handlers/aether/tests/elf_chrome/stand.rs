// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): the network of AETHER.ELF's host test: a list of answers. What decides where a fetch goes is the program's
//! own (`net.rs`, `fetchseq.rs`, `http_core`'s redirect rule); the sockets and the sessions are stood in for.
use super::fetchseq::{self, fail, Fail, Gate, Io, Nav, Seq, Session};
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
static ONE: Mutex<()> = Mutex::new(());

/// The network is `answers` while the guard lives; the program's network state is one for the process, so one test has it at a time.
pub fn network(answers: Vec<Answer>) -> MutexGuard<'static, ()> {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    *ANSWERS.lock().unwrap() = answers;
    ASKED.lock().unwrap().clear();
    SENT.lock().unwrap().clear();
    READ.lock().unwrap().clear();
    FILES.lock().unwrap().clear();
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

struct Stand<'a, 'b> {
    elf: &'a mut Elf<'b>,
    url: String,
    cookies: String,
}

impl Stand<'_, '_> {
    fn answer(&self) -> Result<Resp, Fail> {
        // An answer that comes in and is longer than the memory there is.
        if self.url.contains("//long.") {
            return Err(fail("body-memory", una_abi::ENOMEM));
        }
        let all = ANSWERS.lock().unwrap();
        let a = all.iter().find(|a| a.url == self.url).ok_or(fail("io", una_abi::EIO))?;
        let mut headers = Headers::new();
        if let Some(to) = &a.to {
            let _ = headers.set("Location", to);
        }
        if let Some(c) = &a.cookie {
            let _ = headers.set("Set-Cookie", c);
        }
        Ok(Resp { status: if a.to.is_some() { 302 } else { 200 }, headers, body: a.body.clone(), keep: false })
    }
}

impl Io for Stand<'_, '_> {
    type Conn = ();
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
    fn resolve(&mut self, _: &str) -> Result<[u8; 4], i64> {
        self.elf.refused().map(|_| [0; 4])
    }
    fn connect(&mut self, _: [u8; 4], _: u16) -> Result<(), i64> {
        self.elf.refused()?;
        ASKED.lock().unwrap().push(self.url.clone());
        let wait = self.elf.connecting(|| DEADLINE.load(Ordering::Relaxed));
        SENT.lock().unwrap().push((self.url.clone(), self.cookies.clone(), wait));
        // A port that drops what is sent to it: the wait runs out.
        if self.url.contains("//drops.") { Err(ECANCELED) } else { Ok(()) }
    }
    fn context(&mut self, cross_site: bool, partition: Option<String>) -> CookieContext {
        self.elf.context(cross_site, partition)
    }
    fn request(&mut self, url: &Url, tls: bool, ctx: &CookieContext) -> Option<()> {
        self.url = url.serialize(true);
        self.cookies = self.elf.request(url, tls, ctx)?.h.get("Cookie").map(String::from).unwrap_or_default();
        Some(())
    }
    fn exchange(&mut self, _: &mut (), _: &()) -> Result<(Resp, bool), Fail> {
        self.answer().map(|r| (r, false))
    }
    fn tls_ready(&mut self) -> Result<(), Gate> {
        Ok(())
    }
    fn tls_exchange(&mut self, _: &mut (), _: &Url, _: &()) -> Result<Session<Resp, ()>, (&'static str, i64)> {
        // A host that does not speak TLS: the handshake fails.
        let r = self.answer().map_err(|f| ("transport", f.code))?;
        Ok(Session { out: Ok(r), ver: 0x0304, cipher: "", h2: false, issuer: (), late: None })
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

pub fn navigate(elf: &mut Elf<'_>, site: &mut Option<String>, url: &str) -> Nav<Resp, vein_ring3::Verified> {
    let Nav { cur, out, hops, .. } = {
        let mut seq = Seq::new();
        seq.site = site.take();
        let nav = fetchseq::navigate(&mut Stand { elf, url: String::new(), cookies: String::new() }, &mut seq, url);
        *site = seq.site;
        nav
    };
    Nav { cur, out, hops, last: None }
}
