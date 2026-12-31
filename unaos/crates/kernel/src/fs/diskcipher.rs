//! CHARTER: Kernel — fs-core
//!
//! DISKCIPHER: the native volume on the medium is ciphertext, and the first administrator's password is what opens it.
//! The format, the slot and the cipher are the `unafs` crate's; this is the kernel's witness of them.

#![cfg(any(target_arch = "aarch64", feature = "unafs"))]

use ::unafs::fs::FileSystemError;
use ::unafs::{KeySlotError, MemDevice, RecoveryWords, UnaFS, Unlock, BLOCK_SIZE};

/// A new volume, as every maker in this kernel makes one.
fn made(blocks: u64) -> Option<UnaFS<MemDevice>> {
    UnaFS::format(MemDevice::with_blocks(blocks), 0).ok()
}

/// The first administrator's password on it, as `users::keyboot_key_root` does.
fn first_password(fs: &mut UnaFS<MemDevice>, password: &[u8]) -> Option<RecoveryWords> {
    let (slot, words) = ::unafs::KeySlot::seal(password, ::unafs::KdfParams::FLOOR, &mut |b: &mut [u8]| {
        let _ = crate::rand::drbg_fill(b);
    })
    .ok()?;
    fs.set_key_slot(slot).ok()?;
    Some(words)
}

/// `tests diskcipher`: a volume is made and given a password; a known pattern is written before and after it. The RAW medium must
/// not hold the pattern. The password and the words read it back; a wrong password is refused; with the slot zeroed nothing opens.
/// `:: DISKCIPHER: raw_pattern=0 right=ok words=ok wrong=refused no_password=refused zeroed_slot=refused -> PASS ::`
pub fn selftest() {
    const PW: &[u8] = b"diskcipher-fixture-pw";
    const WRONG: &[u8] = b"diskcipher-fixture-pX";
    const LINE: &[u8] = b"DISKCIPHER known pattern 0123456789\n";
    const LINES: usize = 1000;
    let fail = |why: &str| serial_println!(":: DISKCIPHER: -> FAIL ({}) ::", why);
    let pattern = LINE.repeat(LINES);
    let Some(mut fs) = made(1024) else { return fail("no volume could be made") };
    let root = fs.superblock().root_inode;
    let mut put = |fs: &mut UnaFS<MemDevice>, name: &str| fs.create_file(root, name.into()).and_then(|id| fs.write_data(id, 0, &pattern)).is_ok();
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
    let pass = scan && seen == 0 && right && by_words && wrong && none && zeroed;
    let w = |ok: bool, yes: &'static str, no: &'static str| if ok { yes } else { no };
    serial_println!(
        ":: DISKCIPHER: raw_pattern={} right={} words={} wrong={} no_password={} zeroed_slot={} -> {} ::",
        seen, w(right, "ok", "FAIL"), w(by_words, "ok", "FAIL"), w(wrong, "refused", "OPENS"), w(none, "refused", "OPENS"), w(zeroed, "refused", "OPENS"), w(pass, "PASS", "FAIL")
    );
}
