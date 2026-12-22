//! CHARTER: Kernel — kernel-by-ruling (the fixtures of the desktop program's capability; `tests wmcap`, `tests elessar`)
//!
//! `tests wmcap` (S2, x86 `wc`): the pin judged on bytes, and a program that is not the holder. BIG.ELF's `shell` verb asks
//! for the powers; the spawn door's refusal is read from its own count, because -EACCES is also what an absent file answers.
//! On aarch64 the same asks are bits b20..b22 of the window-verb fixture.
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
