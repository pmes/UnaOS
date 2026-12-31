// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFNAMES (LEDGER SR2184): the caller's three limits hold, and no name makes the core panic or work without end.
use demangle_core::{Limits, demangle};

const ROOM: Limits = Limits { depth: 500, steps: 1 << 20 };

fn names() -> impl Iterator<Item = &'static str> {
    [include_str!("edge.tsv"), include_str!("archives.tsv")].into_iter().flat_map(str::lines).filter(|l| !l.starts_with("# ")).map(|l| l.split('\t').next().unwrap())
}

#[test]
fn a_name_that_fits_exactly_is_given_and_one_short_of_anything_is_none() {
    let mut buf = vec![0u8; 1 << 16];
    let mut n = 0;
    for name in names() {
        let name = name.as_bytes();
        let Some(whole) = demangle(name, ROOM, &mut buf) else { continue };
        let (text, depth, steps) = (whole.text.to_string(), whole.depth, whole.steps);
        let tight = Limits { depth, steps };
        let mut exact = vec![0u8; text.len()];
        assert_eq!(demangle(name, tight, &mut exact).map(|n| n.text), Some(&*text));
        if let Some(short) = text.len().checked_sub(1) {
            assert_eq!(demangle(name, tight, &mut exact[..short]), None, "{text}: a byte short");
        }
        assert_eq!(demangle(name, Limits { steps: steps - 1, ..tight }, &mut exact), None, "{text}: a step short");
        if depth > 0 {
            assert_eq!(demangle(name, Limits { depth: depth - 1, ..tight }, &mut exact), None, "{text}: a level short");
        }
        n += 1;
    }
    assert!(n > 500, "{n}");
}

/// Each tuple names the one before it twice: 2^k members from some 8k letters.
fn doubling(k: usize) -> String {
    // A place in the name: `_` is 0, `0_` is 1.
    let base62 = |n: usize| {
        const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let (mut n, mut s) = (n - 1, String::from("_"));
        loop {
            s.insert(0, D[n % 62] as char);
            n /= 62;
            if n == 0 {
                return s;
            }
        }
    };
    let (mut body, mut last) = (String::from("ThhE"), 8);
    for _ in 0..k {
        let at = 8 + body.len();
        body += &format!("TB{0}B{0}E", base62(last));
        last = at;
    }
    format!("_RINvC1a1f{body}E")
}

#[test]
fn a_name_that_doubles_itself_stops_at_a_limit() {
    let mut buf = vec![0u8; 1 << 16];
    let three = demangle(doubling(3).as_bytes(), ROOM, &mut buf).expect("a small one is whole").text.to_string();
    assert_eq!(three.matches("(u8, u8)").count(), 1 + 2 + 4 + 8);
    let t = std::time::Instant::now();
    assert_eq!(demangle(doubling(200).as_bytes(), ROOM, &mut buf), None, "the buffer is full");
    let mut huge = vec![0u8; 64 << 20];
    assert_eq!(demangle(doubling(200).as_bytes(), ROOM, &mut huge), None, "the steps are spent");
    println!("two hostile names in {:?}", t.elapsed());
}

/// With overflow checks: every name cut at every byte, and every byte changed.
#[test]
fn no_name_panics() {
    assert!(cfg!(debug_assertions), "this pass is worth nothing without overflow checks");
    let mut buf = vec![0u8; 1 << 14];
    let small = Limits { depth: 64, steps: 1 << 12 };
    let (mut asked, mut read) = (0u64, 0u64);
    let mut ask = |n: &[u8]| {
        asked += 1;
        if let Some(n) = demangle(n, small, &mut buf) {
            assert!(n.depth <= small.depth && n.steps <= small.steps);
            read += 1;
        }
    };
    for name in names().map(str::as_bytes).filter(|n| n.len() < 300) {
        for i in 0..=name.len() {
            ask(&name[..i]);
        }
        for i in 0..name.len() {
            for c in *b"\0_019azAEKBLGupsRTFDC.\x7f\x80\xff" {
                let mut n = name.to_vec();
                n[i] = c;
                ask(&n);
            }
        }
    }
    // Numbers at the end of every range a number is read into.
    for d in ["99999999999999999999", "18446744073709551615", "4294967296", "ZZZZZZZZZZZZZZZZ_", "FFFFFFFFFFF_", "ffffffffffffffffffffffff_"] {
        for before in ["_RNvC1a", "_RNvCs", "_RB", "_RNvB", "_RINvC1a1fL", "_RINvC1a1fFG", "_RINvC1a1fKj", "_RINvC1a1fKc", "_RNvC1au", "_ZN"] {
            for after in ["", "b", "1b", "E", "_E", "RL0_hEuE"] {
                ask(format!("{before}{d}{after}").as_bytes());
            }
        }
    }
    println!("{asked} names, {read} read");
    assert!(asked > 1_000_000 && read > 10_000);
}
