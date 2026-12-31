//! CHARTER: Kernel — fs-core
//!
//! DISKCIPHER: the native volume on the medium is ciphertext, and the first administrator's password is what opens it.
//! The format, the slot and the cipher are the `unafs` crate's (unafs-records.md §R2a, §R2b). This is what the kernel adds: its
//! generator for a new volume's key, the processor's AES instructions, the words for how the root stands, and the witness.

#![cfg(any(target_arch = "aarch64", feature = "unafs"))]

use ::unafs::fs::FileSystemError;
use ::unafs::superblock::VERSION;
use ::unafs::{BlockDevice, KdfParams, KeySlotError, MemDevice, RecoveryWords, UnaFS, Unlock, BLOCK_SIZE};
use core::sync::atomic::{AtomicU8, Ordering};

/// Once, at the start of the kernel, before any volume is made or opened.
pub fn ready() {
    ::unafs::entropy::set_entropy_hook(|b| {
        let _ = crate::rand::drbg_fill(b);
        true
    });
    crypto_core::aes_hw::enable(section);
}

/// The vector unit for the length of `f` (at most one 4 KiB block). The registers in it are a program's: the cipher saves the ones it
/// uses, and nothing else runs on this core meanwhile.
#[cfg(target_arch = "x86_64")]
fn section(f: &mut dyn FnMut()) {
    use x86_64::registers::control::Cr4;
    const OSFXSR: u64 = 1 << 9;
    crate::arch::without_interrupts(|| {
        let cr4 = Cr4::read_raw() as u64;
        // SAFETY: the bit admits SSE instructions and is put back before anything else runs on this core.
        if cr4 & OSFXSR == 0 {
            unsafe { Cr4::write_raw((cr4 | OSFXSR) as _) };
        }
        f();
        if cr4 & OSFXSR == 0 {
            unsafe { Cr4::write_raw(cr4 as _) };
        }
    })
}

/// The kernel of this processor uses the vector unit itself, and its interrupt entry keeps it.
#[cfg(target_arch = "aarch64")]
fn section(f: &mut dyn FnMut()) {
    f()
}

// ── how the root stands ──────────────────────────────────────────────────────────────────────────────────────────────

const PLAIN: u8 = 1;
const PLAIN_LOCKED: u8 = 2;
const OPEN: u8 = 3;
const LOCKED: u8 = 4;
/// 0: no native root.
static STATE: AtomicU8 = AtomicU8::new(0);

/// The root was just opened (`unafs::versions_armed`, which every bind of it passes).
pub fn note<D: BlockDevice>(fs: &UnaFS<D>) {
    set(match (fs.enciphered(), fs.key_slot()) {
        (true, Some(s)) if s.is_open() => OPEN,
        (true, _) => LOCKED,
        (false, Some(_)) => PLAIN_LOCKED,
        (false, None) => PLAIN,
    });
}

/// The first administrator's password is on it.
pub fn locked() {
    set(LOCKED);
}

fn set(s: u8) {
    if STATE.swap(s, Ordering::AcqRel) != s {
        serial_println!("[disk] root state={} aes={}", ["-", "not-enciphered", "locked-not-enciphered", "enciphered-not-locked", "enciphered-locked"][s as usize], aes());
    }
}

fn aes() -> &'static str {
    if crypto_core::aes_hw::enabled() { "instructions" } else { "software" }
}

/// For the person: Settings, Security, and `mount`.
pub fn words() -> &'static str {
    match STATE.load(Ordering::Acquire) {
        LOCKED => "Disk enciphered. The administrator's password or recovery words open it.",
        OPEN => "Disk enciphered, not locked yet: anyone who has it can read it.",
        PLAIN => "Disk not enciphered: made by an older UnaOS. A new install enciphers it.",
        PLAIN_LOCKED => "Disk locked, not enciphered: an older UnaOS. A new install enciphers it.",
        _ => "Accounts and files are on a FAT disk: not enciphered.",
    }
}

// ── tests diskcipher ─────────────────────────────────────────────────────────────────────────────────────────────────

/// A new volume, as every maker in this kernel makes one.
fn made(blocks: u64) -> Option<UnaFS<MemDevice>> {
    UnaFS::format(MemDevice::with_blocks(blocks), 0).ok()
}

/// The first administrator's password on a fixture's volume, as `users::keyboot_key_root` does.
pub fn first_password(fs: &mut UnaFS<MemDevice>, password: &[u8]) -> Option<RecoveryWords> {
    let (slot, words, key) = fs
        .key_slot()?
        .lock(fs.volume_key()?, password, KdfParams::FLOOR, &mut |b: &mut [u8]| {
            let _ = crate::rand::drbg_fill(b);
        })
        .ok()?;
    fs.replace_key_slot(slot, &key).ok()?;
    Some(words)
}

/// KiB/s of one file of `mb` MiB written and read back through a volume in memory (write, read).
fn speed(fs: Option<UnaFS<MemDevice>>, mb: u64) -> (u64, u64) {
    let rate = |t0: u64| (mb << 20) / crate::hidstall::now_us().saturating_sub(t0).max(1) * 1_000_000 / 1024;
    let Some(mut fs) = fs else { return (0, 0) };
    let data = alloc::vec![0x5Au8; (mb << 20) as usize];
    let root = fs.superblock().root_inode;
    let Ok(id) = fs.create_file(root, "speed".into()) else { return (0, 0) };
    let t0 = crate::hidstall::now_us();
    if fs.write_data(id, 0, &data).is_err() {
        return (0, 0);
    }
    let wrote = rate(t0);
    let t0 = crate::hidstall::now_us();
    let read = fs.read_data(id, 0, mb << 20).is_ok_and(|d| d == data);
    (wrote, if read { rate(t0) } else { 0 })
}

/// `tests diskcipher`: a volume is made and given a password; a known pattern is written before and after it. The RAW medium must
/// not hold the pattern. The password and the words read it back; a wrong password is refused; with the slot zeroed nothing opens.
/// `:: DISKCIPHER: raw_pattern=0 right=ok words=ok wrong=refused no_password=refused zeroed_slot=refused aes=<same|software-only> -> PASS ::`
/// `aes=same`: the processor's instructions and the software cipher write and read the same bytes.
/// Then what the cipher costs on this machine, on a volume in memory: `[diskcipher] KiB/s …` (in QEMU an emulator's numbers).
pub fn selftest() {
    const PW: &[u8] = b"diskcipher-fixture-pw";
    const WRONG: &[u8] = b"diskcipher-fixture-pX";
    const LINE: &[u8] = b"DISKCIPHER known pattern 0123456789\n";
    const LINES: usize = 1000;
    let fail = |why: &str| serial_println!(":: DISKCIPHER: -> FAIL ({}) ::", why);
    let pattern = LINE.repeat(LINES);
    let Some(mut fs) = made(1024) else { return fail("no volume could be made") };
    let root = fs.superblock().root_inode;
    let put = |fs: &mut UnaFS<MemDevice>, name: &str| fs.create_file(root, name.into()).and_then(|id| fs.write_data(id, 0, &pattern)).is_ok();
    let before = put(&mut fs, "before.txt");
    let Some(words) = first_password(&mut fs, PW) else { return fail("the password could not be set") };
    let after = put(&mut fs, "after.txt");
    if !(before && after) {
        return fail("the pattern could not be written");
    }
    let raw = fs.into_device().into_bytes();
    let count = |hay: &[u8]| hay.windows(LINE.len()).filter(|w| *w == LINE).count();
    let seen = count(&raw);
    let scan = count(&pattern) == LINES; // the search finds the pattern where it is
    let reads = |unlock: &Unlock<'_>| {
        UnaFS::mount_with(MemDevice::from_bytes(raw.clone()), unlock).is_ok_and(|mut m| {
            ["/before.txt", "/after.txt"].iter().all(|p| m.resolve_path(p).and_then(|id| m.read_data(id, 0, pattern.len() as u64)).is_ok_and(|d| d == pattern))
        })
    };
    let (right, by_words) = (reads(&Unlock::Password(PW)), reads(&Unlock::Recovery(words.as_str())));
    let wrong = matches!(UnaFS::mount_with(MemDevice::from_bytes(raw.clone()), &Unlock::Password(WRONG)), Err(FileSystemError::KeySlot(KeySlotError::KeyRefused)));
    let none = UnaFS::mount(MemDevice::from_bytes(raw.clone())).is_err();
    let mut erased = raw.clone();
    erased[512..BLOCK_SIZE as usize].fill(0);
    let zeroed = UnaFS::mount(MemDevice::from_bytes(erased.clone())).is_err() && UnaFS::mount_with(MemDevice::from_bytes(erased), &Unlock::Password(PW)).is_err();
    let aes = both_ways();
    let pass = scan && seen == 0 && right && by_words && wrong && none && zeroed && aes != "DIFFER";
    let w = |ok: bool, yes: &'static str, no: &'static str| if ok { yes } else { no };
    serial_println!(
        ":: DISKCIPHER: raw_pattern={} right={} words={} wrong={} no_password={} zeroed_slot={} aes={} -> {} ::",
        seen, w(right, "ok", "FAIL"), w(by_words, "ok", "FAIL"), w(wrong, "refused", "OPENS"), w(none, "refused", "OPENS"), w(zeroed, "refused", "OPENS"), aes, w(pass, "PASS", "FAIL")
    );
    const MB: u64 = 2;
    let plain = speed(UnaFS::format_with_version(MemDevice::with_blocks(2048), 0, VERSION).ok(), MB);
    let soft = in_software(|| speed(made(2048), MB));
    let hard = if crypto_core::aes_hw::enabled() { speed(made(2048), MB) } else { (0, 0) };
    serial_println!(
        "[diskcipher] KiB/s in memory, {} MiB: plain write={} read={} software write={} read={} instructions write={} read={} (0: not there)",
        MB, plain.0, plain.1, soft.0, soft.1, hard.0, hard.1
    );
}

/// `f` with the software cipher for every key it expands.
fn in_software<R>(f: impl FnOnce() -> R) -> R {
    crypto_core::aes_hw::disable();
    let r = f();
    crypto_core::aes_hw::enable(section);
    r
}

/// One block sealed and opened by the instructions and by the software, each the other's.
fn both_ways() -> &'static str {
    use crypto_core::xts::Xts;
    if !crypto_core::aes_hw::enabled() {
        return "software-only";
    }
    let key: [u8; 64] = core::array::from_fn(|i| i as u8);
    let clear: alloc::vec::Vec<u8> = (0..BLOCK_SIZE as usize).map(|i| (i * 7) as u8).collect();
    let (Ok(hard), Ok(soft)) = (Xts::new(&key), in_software(|| Xts::new(&key))) else { return "DIFFER" };
    let (mut a, mut b) = (clear.clone(), clear.clone());
    let sealed = hard.encrypt_unit(9, &mut a).is_ok() && soft.encrypt_unit(9, &mut b).is_ok() && a == b && a != clear;
    let opened = hard.decrypt_unit(9, &mut b).is_ok() && soft.decrypt_unit(9, &mut a).is_ok() && a == clear && b == clear;
    if sealed && opened { "same" } else { "DIFFER" }
}
