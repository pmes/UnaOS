//! CHARTER: Kernel — kernel-by-ruling (the fixtures of the desktop program's capability; `tests wmcap`, `tests elessar`)
//!
//! `tests wmcap` (S2, x86 `wc`): the pin judged on bytes, and a program that is not the holder. BIG.ELF's `shell` verb asks
//! for the powers; the spawn door's refusal is read from its own count, because -EACCES is also what an absent file answers.
//! On aarch64 the same asks are bits b20..b22 of the window-verb fixture.
//!
//! `tests postbox` (S3, both arches): the journal's bound. In a 64-entry journal one noisy app keeps its quarter, 16; the
//! other app's posts all stay; what the noisy app loses first is its own oldest READ post, then its own oldest.
#[cfg(all(target_arch = "x86_64", feature = "witness"))]
pub fn wmcap_selftest() {
    use crate::video::wmcap;
    let mt = crate::shell::vfs_mount_table();
    let full = crate::shell::vfs_path("/apps/BIG.ELF");
    let bytes = mt.stat(&full).ok().and_then(|s| mt.read(&full, 0, s.size as usize).ok().filter(|b| b.len() as u64 == s.size));
    let Some(bytes) = bytes else {
        serial_println!(":: WMCAP: reason=no-big-bin -> FAIL ::");
        return;
    };
    // The pin: a one-row table for these bytes takes them, refuses them with one bit moved, and no table refuses as unpinned.
    let row = {
        use core::fmt::Write;
        let mut s = alloc::string::String::from("elessar ");
        for b in crypto_core::sha2::sha256(&bytes) {
            let _ = write!(s, "{:02x}", b);
        }
        s
    };
    let word = |r: Result<[u8; 32], (&'static str, [u8; 32])>| r.map_or_else(|e| e.0, |_| "ok");
    let same = word(wmcap::judge_with(Some(&row), &bytes));
    let none = word(wmcap::judge_with(None, &bytes));
    let mut flipped = bytes.clone();
    let mid = flipped.len() / 2;
    flipped[mid] ^= 1;
    let flip = word(wmcap::judge_with(Some(&row), &flipped));
    drop(flipped);
    // The non-holder.
    let refused0 = wmcap::spawns_refused();
    let bits = crate::arch::syscall::run_to_exit(&bytes, &["/apps/BIG.ELF", "shell"], 10_000);
    let door = wmcap::spawns_refused().wrapping_sub(refused0);
    let b = bits.unwrap_or(0);
    let on = |m: i32| b & m == m;
    let pass = same == "ok" && flip == "pin-mismatch" && none == "unpinned" && bits == Some(0x3F) && door == 1;
    serial_println!(
        ":: WMCAP: pin={} flip={} nopin={} others={} spawn={} door={} verb30={} control={} bits={:#x} -> {} ::",
        same, flip, none,
        if on(0x07) { "eacces" } else { "fail" },
        if on(0x08) { "eacces" } else { "fail" },
        door,
        if on(0x10) { "einval" } else { "fail" },
        if on(0x20) { "ok" } else { "fail" },
        b,
        if pass { "PASS" } else { "FAIL" }
    );
}

#[cfg(feature = "witness")]
pub fn postbox_selftest() {
    use crate::video::postbox as pb;
    let (inq, live) = (pb::fixture_hold(), pb::journal_hold(64));
    let mut posted = pb::post_full(b"pbquiet", b"Quiet", b"one", b"", pb::ACT_NONE, b"") & pb::post_full(b"pbquiet", b"Quiet", b"two", b"", pb::ACT_NONE, b"");
    let file = |read_at: Option<usize>| {
        let mut j = pb::journal();
        for n in pb::drain() {
            j.file(n, 1);
        }
        if let Some(k) = read_at {
            j.v[k].read = true;
        }
    };
    file(None);
    let mut noisy = |k: u8| {
        posted &= pb::post_full(b"pbnoisy", b"Noisy", &[b'0' + k / 10, b'0' + k % 10], b"", pb::ACT_NONE, b"");
    };
    (0..16).for_each(|k| {
        noisy(k);
        file(None);
    });
    file(Some(2 + 5)); // the noisy app's sixth post was read
    noisy(16);
    file(None);
    let has = |l: &[u8]| pb::journal().v.iter().any(|n| n.app() == b"pbnoisy" && n.line() == l);
    let read_first = !has(b"05") && has(b"00");
    noisy(17);
    file(None);
    let then_oldest = !has(b"00") && has(b"01") && has(b"17");
    let count = |a: &[u8]| pb::journal().v.iter().filter(|n| n.app() == a).count();
    let (loud, quiet) = (count(b"pbnoisy"), count(b"pbquiet"));
    // An app named by its title's own words, and the queue's own bound.
    let named = pb::post(b"nobody knows this title", b"line\nsecond") && pb::drain().first().is_some_and(|n| n.app() == b"system" && n.line() == b"line");
    let d0 = pb::dropped();
    let held = (0..pb::IQ + 1).filter(|_| pb::post(b"q", b"q")).count();
    let queue = held == pb::IQ && pb::dropped() == d0 + 1;
    pb::journal_restore(live);
    pb::fixture_hold_restore(inq);
    let w = |b: bool| if b { "ok" } else { "fail" };
    let pass = posted && loud == 16 && quiet == 2 && read_first && then_oldest && named && queue;
    serial_println!(
        ":: POSTBOX: noisy={} quiet={} read_first={} then_oldest={} named={} queue={} -> {} ::",
        loud, quiet, w(read_first), w(then_oldest), w(named), w(queue), if pass { "PASS" } else { "FAIL" }
    );
}
