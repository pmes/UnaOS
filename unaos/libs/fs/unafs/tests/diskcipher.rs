// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DISKCIPHER: a volume is ciphertext from its first write, the first password locks it without writing it again, and the
//! volumes of before still open.

use std::sync::{Arc, Mutex};
use unafs::fs::{FileSystemError, block0_for_copy};
use unafs::storage::{Error as StorageError, VolumeCipher};
use unafs::superblock::{Superblock, SuperblockError, VERSION};
use unafs::{BLOCK_SIZE, BlockDevice, FormatParams, KdfParams, KeySlot, KeySlotError, MemDevice, UnaFS, Unlock};

const PW: &[u8] = b"first password";
const LINE: &[u8] = b"a line that must not be on the medium\n";
const BS: usize = BLOCK_SIZE as usize;

/// Slots written by the code before slot version 2: password `old-disk-pw`, the floor's costs.
const V1_PLAIN: &str = "554e4146534b5331010000000000000002000000004c00000200000001000000024b90610ea7fc9ddac32899669f1455b23bc0d1be972c0d8ab358094a4e1f8c2a17add81f70ec4d7871280c15991f3409e0012710654a00c9eb7ef9c2c1905a8a23c6712ea1089aea955359168f44c5622bf0416e875c7d3aa38879c67f7435121b20b11e778ceda0a3fccf58b2e010426c68b46f315ea40d1512168193d701142096a60ddd9e4177d2a5ba75689aee5f3f10eaa65b2920";
const V1_PLAIN_WORDS: &str = "raft paper adobe polar orbit frost delta easel ember visit elbow owl rice bison bench sand xenon beard oven ocean table tango solar cargo";
const V1_PLAIN_KEY: &str = "68d9a6df5495f27b0011fed76c4dcaf3984956cf8405a26b3081aec79cbd7ae3";
const V1_CIPHERED: &str = "554e4146534b5331010000000100000002000000004c0000020000000100000080917e57eccd4a7318c9d64f048522ebb0012e471c3dfa634839863f6ffe43a715f238716f4ca08565d247d0b01f7293cd721290b3ad48917b336d87e8ce4b8ef65b5fe34d4969a3bf1e328734f5d2dbe071de374cadaa5378a9362f646582cb10e18e277c1d5a43a8a6ed0b1514d6c393ec21a28d44a61c0512ccb9d9f794934c37a7dd428773db7ecabecc84effdf80a5b5684dde547b1";
const V1_CIPHERED_KEY: &str = "168f44c5622bf0416e875c7d3aa38879c67f7435121b20b11e778cedea93b8e9";
const V1_PW: &[u8] = b"old-disk-pw";

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn rng(b: &mut [u8]) {
    use std::io::Read;
    std::fs::File::open("/dev/urandom").unwrap().read_exact(b).unwrap();
}

fn count(hay: &[u8]) -> usize {
    hay.windows(LINE.len()).filter(|w| *w == LINE).count()
}

fn put<D: BlockDevice>(fs: &mut UnaFS<D>, name: &str) {
    let root = fs.superblock().root_inode;
    let id = fs.create_file(root, name.into()).unwrap();
    fs.write_data(id, 0, &LINE.repeat(500)).unwrap();
}

fn reads(raw: &[u8], unlock: Option<&Unlock<'_>>, names: &[&str]) -> bool {
    let dev = MemDevice::from_bytes(raw.to_vec());
    let Ok(mut m) = (match unlock {
        Some(u) => UnaFS::mount_with(dev, u),
        None => UnaFS::mount(dev),
    }) else {
        return false;
    };
    names.iter().all(|n| {
        let id = m.resolve_path(n).unwrap();
        m.read_data(id, 0, 1 << 20).unwrap() == LINE.repeat(500)
    }) && m.fsck(false).unwrap().is_clean()
}

/// Every write a volume's device was given, from the first.
#[derive(Clone)]
struct Recorder(MemDevice, Arc<Mutex<Vec<(u64, Vec<u8>)>>>, Option<VolumeCipher>);
impl BlockDevice for Recorder {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), StorageError> {
        self.0.read_block(id, buf)?;
        self.2.as_ref().map_or(Ok(()), |c| c.open(id, 0, buf))
    }
    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), StorageError> {
        let raw = match self.2.as_mut() {
            Some(c) => c.seal(id, 0, buf)?.to_vec(),
            None => buf.to_vec(),
        };
        self.1.lock().unwrap().push((id, raw.clone()));
        self.0.write_block(id, &raw)
    }
    fn block_count(&self) -> u64 {
        self.0.block_count()
    }
    fn flush(&mut self) -> Result<(), StorageError> {
        Ok(())
    }
    fn set_cipher(&mut self, c: Option<VolumeCipher>) -> Result<(), StorageError> {
        self.2 = c;
        Ok(())
    }
}

#[test]
fn a_new_volume_is_enciphered_from_its_first_write_and_the_first_password_writes_one_block() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut fs = UnaFS::format(Recorder(MemDevice::with_blocks(1024), log.clone(), None), 0).unwrap();
    assert!(fs.enciphered() && fs.key_slot().unwrap().is_open());
    put(&mut fs, "/before".trim_start_matches('/'));
    let open = fs.device().0.as_bytes().to_vec();
    assert!(reads(&open, None, &["/before"]), "without a password anyone opens it");
    assert_eq!(&open[5..9], &8u32.to_le_bytes(), "stamped v8");
    assert_eq!(Superblock::from_block0(&open[..BS]).unwrap().block_count, 1024);

    // The first password: one block is written, block 0, and its first sector does not change.
    let writes = log.lock().unwrap().len();
    let (slot, words, held) = fs.key_slot().unwrap().lock(fs.volume_key().unwrap(), PW, KdfParams::FLOOR, &mut rng).unwrap();
    fs.replace_key_slot(slot, &held).unwrap();
    let new: Vec<_> = log.lock().unwrap()[writes..].iter().map(|w| w.0).collect();
    assert_eq!(new, [0]);
    let locked = fs.device().0.as_bytes().to_vec();
    assert_eq!(locked[..512], open[..512]);
    assert_eq!(locked[BS..], open[BS..]);
    put(&mut fs, "after");
    let raw = fs.device().0.as_bytes().to_vec();
    assert!(log.lock().unwrap().iter().all(|(_, b)| count(b) == 0), "no write ever carried the text");

    let names = ["/before", "/after"];
    assert!(reads(&raw, Some(&Unlock::Password(PW)), &names));
    assert!(reads(&raw, Some(&Unlock::Recovery(words.as_str())), &names));
    let mount = |raw: &[u8], u: &Unlock<'_>| UnaFS::mount_with(MemDevice::from_bytes(raw.to_vec()), u).err();
    assert!(matches!(UnaFS::mount(MemDevice::from_bytes(raw.clone())).err(), Some(FileSystemError::KeyRequired)));
    assert!(matches!(mount(&raw, &Unlock::Password(b"first passwore")), Some(FileSystemError::KeySlot(KeySlotError::KeyRefused))));

    // The slot zeroed: nothing opens it. The open slot of before is what would, which is why the docs say so.
    let mut zeroed = raw.clone();
    zeroed[512..1024].fill(0);
    assert!(matches!(UnaFS::mount(MemDevice::from_bytes(zeroed.clone())).err(), Some(FileSystemError::Superblock(SuperblockError::InvalidVersion(8)))));
    assert!(mount(&zeroed, &Unlock::Password(PW)).is_some());
    // The locked slot relabelled as an open one is refused by its tag.
    let mut relabelled = raw.clone();
    relabelled[512 + 16..512 + 32].fill(0);
    assert!(UnaFS::mount(MemDevice::from_bytes(relabelled)).is_err());
}

#[test]
fn a_new_password_keeps_the_words_and_no_slot_can_shut_the_volume() {
    let mut fs = UnaFS::format(MemDevice::with_blocks(1024), 0).unwrap();
    put(&mut fs, "f");
    let (slot, words, held) = fs.key_slot().unwrap().lock(fs.volume_key().unwrap(), PW, KdfParams::FLOOR, &mut rng).unwrap();
    // A slot of another volume, or keys that are not this slot's, are refused.
    let other = KeySlot::seal_ciphered(PW, KdfParams::FLOOR, &mut rng).unwrap();
    assert!(fs.replace_key_slot(other.0.clone(), &other.2).is_err());
    assert!(fs.replace_key_slot(slot.clone(), &other.2).is_err());
    assert!(fs.key_slot().unwrap().is_open());
    fs.replace_key_slot(slot.clone(), &held).unwrap();
    assert_eq!(slot.lock(&held, b"again", KdfParams::FLOOR, &mut rng).err(), Some(KeySlotError::AlreadyKeyed));

    let next = slot.rewrap_password(&Unlock::Password(PW), b"second password", &mut rng).unwrap();
    assert_eq!(slot.rewrap_password(&Unlock::Password(b"no"), b"x", &mut rng).err(), Some(KeySlotError::KeyRefused));
    let key = fs.volume_key().unwrap().clone();
    fs.replace_key_slot(next, &key).unwrap();
    let raw = fs.device().as_bytes().to_vec();
    assert!(!reads(&raw, Some(&Unlock::Password(PW)), &["/f"]));
    assert!(reads(&raw, Some(&Unlock::Password(b"second password")), &["/f"]));
    assert!(reads(&raw, Some(&Unlock::Recovery(words.as_str())), &["/f"]));
}

/// What an install does: the blocks through the source's cipher and under the target's own.
fn copied(src: &[u8], from: Option<&VolumeCipher>, slot: &KeySlot, to: &mut VolumeCipher) -> Vec<u8> {
    let mut out = block0_for_copy(&src[..BS], slot).unwrap();
    for (i, b) in src.chunks(BS).enumerate().skip(1) {
        let mut b = b.to_vec();
        if let Some(c) = from {
            c.open(i as u64, 0, &mut b).unwrap();
        }
        out.extend_from_slice(to.seal(i as u64, 0, &b).unwrap());
    }
    out
}

#[test]
fn an_installed_copy_has_a_key_of_its_own_and_opens_with_the_same_password_and_words() {
    let mut fs = UnaFS::format(MemDevice::with_blocks(1024), 0).unwrap();
    put(&mut fs, "f");
    let (slot, words, held) = fs.key_slot().unwrap().lock(fs.volume_key().unwrap(), PW, KdfParams::FLOOR, &mut rng).unwrap();
    fs.replace_key_slot(slot, &held).unwrap();
    let raw = fs.device().as_bytes().to_vec();
    let (new_slot, new_key) = fs.key_slot().unwrap().for_new_volume(fs.volume_key().unwrap(), None, &mut rng).unwrap();
    assert!(!new_slot.is_open());
    assert_ne!(new_key.bytes(), held.bytes());
    let copy = copied(&raw, fs.cipher().as_ref(), &new_slot, &mut VolumeCipher::new(&new_key).unwrap());
    assert!(copy.chunks(BS).zip(raw.chunks(BS)).skip(1).all(|(a, b)| a != b), "no block has the source's bytes");
    assert!(reads(&copy, Some(&Unlock::Password(PW)), &["/f"]));
    assert!(reads(&copy, Some(&Unlock::Recovery(words.as_str())), &["/f"]));
    assert!(UnaFS::mount(MemDevice::from_bytes(copy.clone())).is_err());
    assert!(UnaFS::mount_with_key(MemDevice::from_bytes(copy), &held).is_err(), "the source's key does not open it");
}

#[test]
fn volumes_of_before_still_open_are_said_to_be_plain_and_install_enciphered() {
    // No slot at all.
    let mut fs = UnaFS::format_with_version(MemDevice::with_blocks(1024), 0, VERSION).unwrap();
    put(&mut fs, "f");
    assert!(!fs.enciphered() && fs.key_slot().is_none());
    let (slot, _words, held) = KeySlot::seal_ciphered(PW, KdfParams::FLOOR, &mut rng).unwrap();
    assert!(matches!(fs.replace_key_slot(slot, &held), Err(FileSystemError::KeySlot(KeySlotError::NotEnciphered))));
    let plain = fs.device().as_bytes().to_vec();
    assert!(count(&plain) >= 400 && reads(&plain, None, &["/f"]));
    // Installed: enciphered, no password yet.
    let (slot, key) = KeySlot::open(&mut rng).unwrap();
    let copy = copied(&plain, None, &slot, &mut VolumeCipher::new(&key).unwrap());
    assert!(count(&copy) == 0 && reads(&copy, None, &["/f"]));

    // Locked by a version 1 slot, not enciphered.
    let v1 = unhex(V1_PLAIN);
    let mut locked = plain.clone();
    locked[512..512 + v1.len()].copy_from_slice(&v1);
    let mut old = UnaFS::mount_with(MemDevice::from_bytes(locked.clone()), &Unlock::Password(V1_PW)).unwrap();
    assert!(!old.enciphered() && !old.key_slot().unwrap().is_open());
    assert_eq!(old.volume_key().unwrap().bytes()[..], unhex(V1_PLAIN_KEY));
    assert!(matches!(UnaFS::mount(MemDevice::from_bytes(locked.clone())).err(), Some(FileSystemError::KeyRequired)));
    assert!(reads(&locked, Some(&Unlock::Recovery(V1_PLAIN_WORDS)), &["/f"]));
    // Its password still changes.
    let (slot, key) = (old.key_slot().unwrap().clone(), old.volume_key().unwrap().clone());
    old.replace_key_slot(slot.rewrap_password(&Unlock::Password(V1_PW), b"newer", &mut rng).unwrap(), &key).unwrap();
    let changed = old.device().as_bytes().to_vec();
    assert!(reads(&changed, Some(&Unlock::Password(b"newer")), &["/f"]));
    assert!(reads(&changed, Some(&Unlock::Recovery(V1_PLAIN_WORDS)), &["/f"]));
    // Installed: enciphered under a key of its own, and the same password and words open it.
    let (slot, new) = slot.for_new_volume(&key, None, &mut rng).unwrap();
    let copy = copied(&locked, None, &slot, &mut VolumeCipher::new(&new).unwrap());
    assert_eq!(count(&copy), 0);
    assert!(reads(&copy, Some(&Unlock::Password(V1_PW)), &["/f"]));
    assert!(reads(&copy, Some(&Unlock::Recovery(V1_PLAIN_WORDS)), &["/f"]));

    // Enciphered under a version 1 slot.
    let b0 = { let mut b = vec![0u8; BS]; b[512..512 + 184].copy_from_slice(&unhex(V1_CIPHERED)); b };
    let slot = KeySlot::parse(&b0).unwrap().unwrap();
    let key = slot.unwrap(&Unlock::Password(V1_PW)).unwrap();
    assert_eq!(key.bytes()[..], unhex(V1_CIPHERED_KEY));
    let mut old = copied(&plain, None, &slot, &mut VolumeCipher::new(&key).unwrap());
    assert!(reads(&old, Some(&Unlock::Password(V1_PW)), &["/f"]));
    old[512..1024].fill(0);
    assert!(UnaFS::mount(MemDevice::from_bytes(old)).is_err());
}

#[test]
fn the_format_entry_makes_an_enciphered_volume_and_gives_the_device_back_raw() {
    let mut dev = MemDevice::with_blocks(1024);
    unafs::format(&mut dev, &FormatParams::default()).unwrap();
    let mut b = vec![0u8; BS];
    dev.read_block(1, &mut b).unwrap();
    assert_eq!(b, dev.as_bytes()[BS..2 * BS], "the device reads the medium");
    let fs = UnaFS::mount(dev).unwrap();
    assert!(fs.enciphered() && fs.key_slot().unwrap().is_open());
}

/// The cipher sits below the commit: a cut after any one write leaves the volume of before or the volume of after.
#[test]
fn a_cut_after_any_write_leaves_a_whole_volume() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut fs = UnaFS::format(Recorder(MemDevice::with_blocks(1024), log.clone(), None), 0).unwrap();
    put(&mut fs, "f");
    let (slot, _, held) = fs.key_slot().unwrap().lock(fs.volume_key().unwrap(), PW, KdfParams::FLOOR, &mut rng).unwrap();
    fs.replace_key_slot(slot, &held).unwrap();
    let mut image = fs.device().0.as_bytes().to_vec();
    let from = log.lock().unwrap().len();
    let id = fs.resolve_path("/f").unwrap();
    let new: Vec<u8> = LINE.iter().rev().copied().collect::<Vec<u8>>().repeat(500);
    assert!(matches!(fs.replace_data(id, &new, false), unafs::fs::Replaced::Landed(_)));
    let writes = log.lock().unwrap()[from..].to_vec();
    assert!(writes.len() > 2);
    let (mut before, mut after) = (0, 0);
    for cut in 0..=writes.len() {
        if cut > 0 {
            let (b, data) = &writes[cut - 1];
            image[*b as usize * BS..][..BS].copy_from_slice(data);
        }
        let mut m = UnaFS::mount_with(MemDevice::from_bytes(image.clone()), &Unlock::Password(PW)).unwrap();
        let id = m.resolve_path("/f").unwrap();
        let got = m.read_data(id, 0, 1 << 20).unwrap();
        if got == new {
            after += 1;
        } else {
            assert!(got == LINE.repeat(500) && after == 0, "cut {cut}: neither volume, or the old one after the new");
            before += 1;
        }
        assert!(m.fsck(false).unwrap().is_clean(), "cut {cut}");
    }
    assert!(before > 0 && after > 0);
}

/// Number 2 is reserved, not built: a slot that names it, of either version, is refused as unsupported.
#[test]
fn the_reserved_cipher_number_is_refused() {
    use unafs::keyslot::{CIPHER_WHOLE_UNIT, SLOT_OFFSET};
    let mut old = vec![0u8; BS];
    old[SLOT_OFFSET..][..V1_CIPHERED.len() / 2].copy_from_slice(&unhex(V1_CIPHERED));
    let mut new = vec![0u8; BS];
    KeySlot::open(&mut rng).unwrap().0.encode_into(&mut new);
    for mut raw in [old, new] {
        assert!(KeySlot::parse(&raw).unwrap().is_some());
        raw[SLOT_OFFSET + 12] = CIPHER_WHOLE_UNIT as u8;
        assert!(matches!(KeySlot::parse(&raw), Err(KeySlotError::Unsupported)));
    }
}
