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
}

static ANSWERS: Mutex<Vec<Answer>> = Mutex::new(Vec::new());
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ONE: Mutex<()> = Mutex::new(());

/// The network is `answers` while the guard lives; the program's network state is one for the process, so one test has it at a time.
pub fn network(answers: Vec<Answer>) -> MutexGuard<'static, ()> {
    let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
    *ANSWERS.lock().unwrap() = answers;
    ASKED.lock().unwrap().clear();
    g
}

/// The addresses asked for since the last call, in order.
pub fn asked() -> Vec<String> {
    core::mem::take(&mut *ASKED.lock().unwrap())
}

struct Stand<'a, 'b> {
    elf: &'a mut Elf<'b>,
    url: String,
}

impl Stand<'_, '_> {
    fn answer(&self) -> Result<Resp, Fail> {
        let all = ANSWERS.lock().unwrap();
        let a = all.iter().find(|a| a.url == self.url).ok_or(fail("io", una_abi::EIO))?;
        let mut headers = Headers::new();
        if let Some(to) = &a.to {
            let _ = headers.set("Location", to);
        }
        Ok(Resp { status: if a.to.is_some() { 302 } else { 200 }, headers, body: a.body.clone(), keep: false })
    }
}

impl Io for Stand<'_, '_> {
    type Conn = ();
    type Req = ();
    type Resp = Resp;
    type Ctx = ();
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
        Ok([0; 4])
    }
    fn connect(&mut self, _: [u8; 4], _: u16) -> Result<(), i64> {
        Ok(())
    }
    fn context(&mut self, _: bool, _: Option<String>) {}
    fn request(&mut self, url: &Url, _: bool, _: &()) -> Option<()> {
        self.url = url.serialize(true);
        ASKED.lock().unwrap().push(self.url.clone());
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
    fn store_cookies(&mut self, _: &Url, _: &Resp, _: &()) {}
    fn status(&self, r: &Resp) -> u16 {
        r.status
    }
    fn next_hop(&mut self, r: &Resp, url: &Url) -> Option<Result<Url, ()>> {
        self.elf.next_hop(r, url)
    }
}

pub fn navigate(elf: &mut Elf<'_>, url: &str) -> Nav<Resp, vein_ring3::Verified> {
    let Nav { cur, out, hops, .. } = fetchseq::navigate(&mut Stand { elf, url: String::new() }, &mut Seq::new(), url);
    Nav { cur, out, hops, last: None }
}
