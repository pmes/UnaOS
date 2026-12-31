# UnaFS on-disk records: the byte-level specification (§R)

**Status:** normative. UNAFSCODEC (SR53) wrote this down and derived `unafs::codec` from it; before
SR53 the record bytes were whatever `bincode` (1.3.3, then 2.x `legacy()`) produced, so the format
the kernel, the installer, Amber Bytes and the host tools share was defined by a third-party crate's
rules. Now this page defines them and the crate implements this page. Every record below is held to
golden vectors (`unaos/libs/fs/unafs/tests/kat_vectors.rs`, `btree_kats.rs`), to a property oracle
whose digests were cut against bincode 2.0.1 (`tests/codec_oracle.rs`), and to whole-volume images
cut under bincode (`tests/codec_volume.rs`). `tools/unafs dump --records` prints a volume field by
field from this page (§R15).

Companion documents: the B+tree node (`btree.md`, referenced from §R11a), the paged maps
(`docs/dev/evidence/rmbp-1005/UNAFSMAP.md`), the grow flag (`docs/dev/evidence/rmbp-1005/UNAFSGROW.md`).

## §R0 Volume geometry

* Block size 4096 B, fixed (`Superblock.block_size` must be 4096). Block `n` lives at byte
  `n × 4096` of the volume (the partition, or the whole disk on a superfloppy; a partition adapter
  remaps, it never re-encodes).
* Block 0 — the superblock (§R2) at byte 0, zero padding to 4096; on a KEYED volume the key slot
  (§R2a) at byte 512 (sector 1). Zero bytes at 512 = unkeyed (every volume before VOLKEY).
* Block 1 — the two root slots: slot A = sector 0 (bytes 0..512), slot B = sector 1 (512..1024),
  each a root record (§R12) at the sector's head, zero padding (but the last time given, §R12a). Bytes 1024..4096 are zero.
* Every other block is reached from the active root: map leaves and index nodes (§R13), inode
  blocks (§R3), data/directory/system-object extents, indirect blocks (§R8), B+tree nodes (§R11a).
* Versions: 3 (K8 CoW), 4 (+extent spill §R8), 5 (+two-level legacy refmap), 6 (+B+tree catalog
  §R11, +inode meta trailer §R7), 7 (+paged maps §R13), 8 (= the v7 layout with every block but
  block 0 AES-256-XTS, §R2b; only beside a `cipher = 1` key slot). This build mounts 3..=8 and formats
  7 (a v8 volume is made by `encipher`, §R2b); v2 is read-only (§R14). A version outside the range is
  refused, never guessed at.

## §R1 Encoding rules (the "record codec")

Applied to the records in §R2–§R10 and §R14. All multi-byte integers are **little-endian**.
**No varints anywhere**; every length is a fixed `u64`.

| Type | Encoding | Size |
| :--- | :--- | :--- |
| `u32` | 4 bytes LE | 4 |
| `u64` | 8 bytes LE | 8 |
| `i64` | 8 bytes LE two's complement | 8 |
| `f32` | IEEE-754 binary32 bit pattern as `u32` LE (NaN payload and sign of zero preserved) | 4 |
| `f64` | IEEE-754 binary64 bit pattern as `u64` LE (same) | 8 |
| `[u8; N]` | the N bytes, no length | N |
| `len` | `u64` LE count | 8 |
| `String` | `len` = byte count, then that many bytes of UTF-8 (no terminator) | 8 + n |
| `Vec<T>` | `len` = element count, then each element | 8 + Σ |
| `Map<String, V>` | `len` = pair count, then `String` key ‖ `V` per pair, keys in ascending byte order | 8 + Σ |
| enum | discriminant `u32` LE (0-based, in the order this page lists), then the variant's payload | 4 + payload |
| struct | its fields in the order this page lists, nothing between them, no length, no tag | Σ |

Versioning: the record codec carries no per-record version; the **superblock version** (§R0)
decides which records and trailers a volume holds. A field is never added to a §R1 record in
place — new data rides a magic-discriminated hand-packed trailer (§R7, §R8) or a new object, and an
incompatible change bumps the volume version.

**Decoding.** A record is decoded from a PREFIX of its byte source: bytes after the record are not
part of it (records sit in zero-padded blocks; an inode is followed by its trailers). A decoder:

1. refuses a length prefix whose minimum payload (`len × min-encoded-size(T)`) exceeds the record
   budget (`LimitExceeded`) or the bytes the source still holds (`Truncated`) — **before any
   allocation**;
2. refuses an enum discriminant ≥ the variant count (`BadVariant`) and a `String` that is not
   UTF-8 (`BadUtf8`);
3. on a repeated map key keeps the LAST value (writers never repeat a key; this is the rule every
   existing volume was read under);
4. never panics; every refusal names the record, the field (`Type.field`) and its byte offset.

Budgets (total bytes one decode may consume): **8192 B** for block records (superblock, inode,
indirect trailer — a block record that claims more is corrupt by definition) and **4 MiB** for
extent-backed records (directory lists, flat catalog, spilled attribute values, overflow extent
list, snapshot index, reclaim queue), well under the kernel's free heap.

Minimum encoded sizes (used by rule 1): `FileKind` 4, `Extent` 24, `AttributeValue` 12, `Inode` 44,
`IndirectTrailer` 32, `DirEntry` 20, `CatalogEntry` 24, `SnapshotEntry` 48, `ReclaimEntry` 16,
`u64` 8, `f32` 4, `u8` 1, a map pair 8 + min(V).

## §R2 Superblock (block 0, 37 bytes)

| off | len | field | notes |
| ---: | ---: | :--- | :--- |
| 0 | 5 | `magic` `[u8;5]` | `"UNAFS"` |
| 5 | 4 | `version` `u32` | 3..=7; 8 on a ciphered volume (§R2b) |
| 9 | 4 | `block_size` `u32` | 4096 |
| 13 | 8 | `block_count` `u64` | volume span in blocks; ≥ 3; ≤ 2^31 on v7, ≤ 2^28 on v5/v6, ≤ 2^19 before v5 |
| 21 | 8 | `root_inode` `u64` | always 1 |
| 29 | 8 | `catalog_inode` `u64` | always 2 |

Static after format except: a GROW rewrites `block_count` (with root flag GROW, §R12), the v6 → v7
migration rewrites `version` (with root flag MIGRATE). The superblock is all fixed-width, so a decode
of any 37 bytes succeeds — validity is the magic + version + geometry check, never the decode.
KAT: `Superblock::new(4096)` v7 = `554e414653 07000000 00100000 0010000000000000 0100000000000000
0200000000000000`.

## §R2a Key slot (block 0, sector 1, 184 bytes; VOLKEY, rmbp-ledger B684)

Hand-packed (not a §R1 record), little-endian, magic-discriminated; written by
`UnaFS::set_key_slot` (`unafs::keyslot`), never by format. Its presence makes the volume KEYED:
`UnaFS::mount` refuses it (`KeyRequired`) after reading block 0 and before reading anything else;
`UnaFS::mount_with(Unlock::Password | Unlock::Recovery)` opens it only when the key unwraps the data
key. Keying (`set_key_slot`, `cipher = 0`) does NOT change the superblock version (a keyed volume is
still v7, BP-storage-6): an older reader ignores sector 1 and mounts the volume — harmless because the
data blocks are plaintext. A `cipher = 1` slot comes only with a CIPHERED volume, stamped v8 (§R2b).

| off | len | field | notes |
| ---: | ---: | :--- | :--- |
| 0 | 8 | magic | `"UNAFSKS1"` |
| 8 | 4 | version `u32` | 1; any other is refused (`Unsupported`) |
| 12 | 4 | cipher `u32` | 0 = none (M1: data blocks plaintext); 1 = AES-256-XTS (§R2b, XTS B689); any other is refused (`Unsupported`) |
| 16 | 4 | kdf `u32` | 2 = Argon2id v1.3 |
| 20 | 4 | m_kib `u32` | Argon2 memory, 19456..=65536 (SYS_KDF's bounds; a hostile slot cannot ask for more) |
| 24 | 4 | t `u32` | passes, 2..=10 |
| 28 | 4 | p `u32` | lanes, 1..=8, m ≥ 8p |
| 32 | 16 | salt | password KDF salt (random) |
| 48 | 12 | pw_nonce | ChaCha20-Poly1305 nonce (random) |
| 60 | 32 | pw_wrapped | data key under KEK_pw |
| 92 | 16 | pw_tag | Poly1305 tag |
| 108 | 16 | rc_salt | recovery HKDF salt (random) |
| 124 | 12 | rc_nonce | nonce (random) |
| 136 | 32 | rc_wrapped | data key under KEK_rc |
| 168 | 16 | rc_tag | Poly1305 tag |

* Data key: 32 random bytes per volume (the kernel's DRBG; the host's `/dev/urandom`). Never on disk,
  never on the wire; an unwrapped key (`VolumeKey`) is wiped on drop. On a `cipher = 1` volume the
  mount expands it by HKDF into XTS's two 256-bit keys (§R2b) and drops it.
* KEK_pw = Argon2id(password, salt, m_kib, t, p) → 32 B — the `crypto_core::argon2` call `SYS_KDF`'s
  body makes (`tests volkey` checks the two agree). AAD = `"UnaFS volkey password v1"` ‖ bytes 0..48.
* Recovery key: 24 words from `unafs::keyslot::WORDS` (256 words, one per byte; sorted; unique in
  the first four letters, so a word may be typed cut to four) = 22 random bytes ‖ the first 2 bytes of
  SHA-256(`"UnaFS volkey words v1"` ‖ those 22). KEK_rc = HKDF-SHA256(salt = rc_salt, ikm = the 22
  bytes, info = `"UnaFS volkey recovery v1"`). AAD = that info ‖ bytes 0..48 ‖ rc_salt. A checksum
  miss is refused before any key work (`BadRecovery`); a wrong key of either kind, and any edit of
  bytes 0..48 or of a wrap, fails the tag (`KeyRefused`, one answer).
* Writing: block 0 is rewritten whole with sector 0 byte-identical, then flushed; every later
  rewrite of block 0 (GROW, the v6→v7 migration) is built by the same `block0` and keeps the slot.
* What `cipher = 0` is NOT: the data blocks are plaintext, so a raw read of the medium sees them, and
  erasing sector 1 makes the volume mount unkeyed. The slot gates every reader that goes through the
  crate (the kernel, `tools/unafs`, the installer). `cipher = 1` (§R2b) closes both.
* The LIVE ROOT (KEYBOOT, rmbp-ledger B688). The kernel keys the volume it boots from at ONE moment: the
  first administrator's account (`users::installer_create_user`, R100) seals a slot with that password at
  `una_abi::RING_KDF_*` costs and writes it through the bound mount (`set_key_slot`) — only a native UnaFS root,
  only when it is unkeyed, only in an image that carries the unlock form. The 24 words are shown ONCE on the
  login screen (a Continue that needs a click) and dropped. On every later boot the root is keyed before anyone
  types, so the boot HOLDS before the root binds: `unafs::keyboot_probe` reads this sector (no mount), the login
  screen's unlock form takes the password or the words, and `unafs::unlock_root` opens the volume with
  `KeySlot::unwrap` then `UnaFS::mount_with_key` and binds it as the one mount; that key stays with the open
  root (RAM, wiped on drop) so a rebind re-opens it. A password change of the keying administrator RE-WRAPS the
  slot: `KeySlot::rewrap_password` keeps bytes 0..48 (the recovery wrap's AAD binds them) and re-seals the data
  key under Argon2id(new) with a fresh nonce; `UnaFS::replace_key_slot` writes it (sector 0 byte-identical). The
  recovery words and the data key do not change.

## §R2b Ciphered volume (version 8; XTS, rmbp-ledger B689 = VOLKEY M2)

A volume whose key slot (§R2a) says `cipher = 1`. Every block but block 0 is XTS-AES-256 (IEEE Std
1619-2007; `crypto_core::xts`, held to the standard's Annex B vectors 1-19 in
`unaos/libs/sys/crypto_core/tests/xts.rs`) — free blocks included.

* Keys: `Key1 ‖ Key2` = HKDF-SHA256(salt = empty, ikm = the 32-byte data key, info =
  `"UnaFS volume XTS-AES-256 v1"`) → 64 bytes. The data key is already uniform, so no salt is needed; the
  info string separates this use from every other. Equal halves are refused (SP 800-38E's guidance).
* Data unit = one 4096 B block; tweak = the volume's block number, `u64` little-endian zero-extended to
  128 bits (1619 §5.1's data-unit sequence number). A partition adapter's block 0 is the volume's block 0,
  so an image enciphers the same wherever it sits.
* Block 0 is plaintext (the superblock and the slot must be read before there is a key). Its sector 0 is
  the superblock byte-identical to the v7 it was made from EXCEPT `version` = 8.
* WHY 8: the cipher changes what every block past 0 means, so it is an INCOMPAT bump like every one before
  it (BP-storage-6). A reader built before XTS mounts 3..=7 and has never heard of sector 1: without the
  stamp it would take ciphertext for maps; with it, it refuses (`InvalidVersion(8)`). A VOLKEY-M1 reader
  refuses twice (the stamp, and `cipher = 1` in the slot). 8 says nothing about layout: under the cipher
  the layout is v7's; the mount reads the stamp as v7 once the slot is `cipher = 1`, and a v8 stamp
  without such a slot, or such a slot under 3..=7, is refused (`CorruptVolume`), never read. The cipher
  field is inside both wraps' AAD (bytes 0..48), so editing it fails the tag.
* Where the cipher runs: the `BlockDevice` seam (`unafs::storage::VolumeCipher`) — `MemDevice`,
  `FileDevice` and `BlockAdapter` carry it (`set_cipher`): decrypt on read, encrypt on write, so the CoW
  commit, the maps and the trees above never see ciphertext. `UnaFS::mount_with` installs it before it
  reads anything past block 0; a device that cannot carry it refuses (`NoCipher`). The root flip's single
  512 B sector write is enciphered alone at its offset (AES blocks `32s..32s+31` of the unit), byte-identical
  to that sector of the whole block, so the flip stays one sector write.
* How one is made: `unafs::fs::encipher(src, dst, slot, key)` — a block-for-block COPY of an unkeyed,
  committed v7 volume (`KeySlot::seal_ciphered` makes the slot and hands back the key), block 0 last,
  then a flush; never in place, so a cut leaves the source whole and the copy without a superblock.
  `tools/unafs key --cipher --password-stdin` copies to `<img>.xts-tmp` and renames it over the image.
  `UnaFS::set_key_slot` refuses a `cipher = 1` slot (it writes block 0 only). `tools/unafs dump` refuses
  a ciphered volume (its raw blocks are ciphertext); the mounted commands read it with the key.
* Not provided: integrity. XTS is length-preserving and unauthenticated; a flipped ciphertext bit
  scrambles its 16-byte block on read (the maps' checksums catch it there, data blocks do not).
* KAT: `unaos/libs/fs/unafs/tests/xts.rs` (raw image: stamp 8, no witness run, every block ≠ plaintext;
  the words and the password mount it; a write lands enciphered; `BlockAdapter`'s sector path and
  `MemDevice`'s block path agree); kernel `tests xts`.

## §R3 Inode block (one 4096 B block per inode)

```
 [ Inode record §R6 ][ meta trailer §R7 (v6+) ][ spill trailer §R8 (v4+, only if spilled) ][ versions trailer §R17 (only if any) ][ times trailer §R7a (v6+, only if any) ][ zeros ]
```

The inode map (§R13) names each inode's current block by its LOGICAL id. The trailers are
discriminated by their magic at the exact end of the previous part; zero padding can never spell a
magic. A v3–v5 block has no meta trailer; a block without a spill trailer is byte-identical to the
pre-v4 format.

**What was not read is not nothing** (FSCKFREE, SR10912). After the last part found, the rest of the block is 0.
*Stray bytes* are all bytes there that are not 0 (but a times trailer that a build does not know). An inode is
*not read whole* when a lost part can be among them: TWO or more bytes that are not 0 lie 24 or more bytes after the last part (what
names a block has a block number and a length; a remnant that ends sooner is of the name or the times), or its name goes on after a
NUL. A folder or a system inode whose meta trailer is right behind the record and whose contents go to `size` without a hole has lost
nothing, whatever follows. **Who may write over stray bytes:** every change of an inode that is read whole (its block is laid down fresh, and
that is the repair), and `fsck --repair`, also of one not read whole when every block in use has exactly the owners the reference map
counts. `fsck` names stray bytes, and they alone are no fault: the volume is clean. (No reader uses them; the installer goes by the
verdict, and one such bit in the source would come again with every copy.) *Torn* (`torn_inodes`, `torn_snapshots`) is a block in which bytes were changed that some
build reads, and no block can be missing for it: one flipped bit in the magic of the meta or the times trailer or in the latter's length (put right in RAM), a time past the second (read as 0), or two or
more bytes that are not 0 in the 24 behind the last part, where a times trailer can have been, whose nanoseconds are then lost, or a name that goes on after a NUL. The volume is
not clean; nothing is held; the next change or a repair lays the block down whole; in a snapshot it goes when that is dropped. An inode not read whole is read as far as it goes. No other write touches it; deleting it, or saving a
new file over its name, releases its own block only; a snapshot's list of blocks names only its own block.
On a volume with a ROCOMPAT bit the reader does not know such bytes are a later build's and no damage; it is read only there (SR10913).
The extents of a spill index, of a stored `una:versions` payload and of an attribute have no holes, and a ring's payload ends
with its last version; anything else is damage. So is a piece of length 0, at block 0, or that starts before the one before it ends:
a sector that reads as zeros parses as such pieces, and an inode with one is not read whole.

**A list ends where its contents end** (SR10912). The entries of a folder, of the snapshot index and of the reclaim queue fill the
contents to `size`; a sector of zeros, or a lower count, reads as a list of none or of fewer, and is damage of that inode. A
name that is not in what can be read of such a list is an error, not "no such name", and the list is not written back. While
the snapshot index is so, nothing is released: no repair, no drain at mount, no new snapshot. A damaged queue waits, and the volume mounts.
A folder of size 0 that has pieces has lost its size, and is damaged the same way. While a folder is damaged nothing is made, renamed, deleted or saved in it; a
name that can still be read in it is found, so that the file can be copied out, and that file itself is as writable as its own rows say.
No verb writes bytes into a folder (`write_data`, `truncate_data`, `replace_data`: `IsADirectory`).
**An entry's number is asked before anything is done through the entry** (ENTRYNUMBER, SR10912). It is wrong when it is 1 to 4 or the folder's own, and, from volume
version 6 on, when the inode says another folder or name and is named there (when it is not, its own words are the damaged ones, unless the folder has a second entry of the same name). Lookup, delete, rename and save answer
damage and change nothing. `fsck` names such entries (`wrong_names`), not clean, no block held; a repair takes the entry away and gives the inode that says this place its name back.
Two names of one inode before version 6, where nothing says which is right, and two like names in one folder are `double_names`, not clean: of the first a person takes one away
(`--forget`: the name alone goes), of the second a repair renames the later one. In a snapshot all of these are `torn_snapshots`.
**A queue that waits is no damage** (QUEUEWAITS, SR10912). A power cut inside the deletion of a snapshot leaves its blocks on the reclaim queue, each with one
reference, until the next mount gives them back. The walk counts those references (`waiting_blocks`); the volume is clean, and a repair leaves queue and counts
as they are.
**A queue is not believed** (QUEUECHECK, SR10912). Before a mount gives a queue's blocks back it looks through the live tree and every kept snapshot, and so
does the drop of a snapshot. If one of the blocks belongs to somebody else too and is not counted for all of them, or a record cannot be read whole, nothing is
freed and the queue stays: one log line, no error, the mount succeeds. What frees it: where nothing is damaged, the next mount. Where the number is wrong, `fsck`
calls the block counted too low and names the inode that has it, which may be sound (nothing says which of the two pointers is wrong, so the volume is not
clean): a person looks at that file, `--repair --accept` it, and the next mount frees the rest. The kernel looks for 1 s at most, and only at a mount outside the
volume lock; when that is over the queue waits for a later mount or the host tool. A drop in the kernel runs under the lock and does not look.
**An inode that names a parent which does not name it**, nor any other folder does, is named by `fsck` (`nameless_inodes`); the volume is
not clean, and a repair with nothing in doubt puts it back into that folder under its own name (`found-<id>` if that is taken, then `found-<id>-2` and so on; into the top
folder if its own is no more, and there it is the kernel's if it has no `owner`). An inode with parent 0 was given no folder and is not judged; before
version 6 no inode names its parent, so there only the end of the list is looked at. Children of a damaged folder are not named one by one.

**A repair lowers a count only when no record can have named what it counts.** It lowers none, and frees nothing, while (a) an inode, live
or of a kept snapshot, is damaged: it does not parse, it names a block that is not its own, its kind is not the one its folder gives,
or a folder names it and the inode map has no such inode; or (b) something is counted that no record names, and an inode can have lost
a piece: a hole or an end before `size`, a row stored apart that does not decode, no meta trailer, fewer versions than the ledger says.
(Where every
block still has an owner and is only counted too often, the missing one can only be a kept version or a snapshot, and a hole in the
contents says nothing.) Those of (b) are legal, so on a volume where every count fits they are no fault. `fsck` names the inodes and the snapshots. The name
of a damaged file can be deleted and a damaged snapshot dropped; neither releases a block on the word of such a record.
**What a person decides** (`UnaFS::repair_with`, `unafs fsck --repair`): `--accept` takes a file or folder as it reads now (its holes
are holes; a record not read whole is laid down fresh without the pieces no writer makes; if its access rows can have been lost and no
`owner` is left, the owner is `kernel` until someone sets it). A folder, or one of the inodes 1 to 4, that does not read whole is made anew
under the same id: a folder with the entries that still read (its children come back as above; `owner` is `kernel` if its record was lost), the
index from all inodes, the snapshot index with its entries if only their count was wrong and else empty, the queue and the version ledger empty (the
ledger is counted again). `--forget` takes a name and its inode away, `--forget-snapshot` a snapshot, and
neither releases anything. `--accept-inode` and `--forget-inode` do the same by number, for what has no name. What is not damaged cannot be forgotten. That is the way for two files that name one block: a plain delete of the wrong one would free the other's.
**Every hold has an act that ends it.** A damaged file: `--forget`, or `--accept` if it parses. Its row in the version ledger goes with it, also in a
plain delete. A file with a hole or a short end beside blocks without an owner: `--accept`. A block counted too low: `--accept` its owner; a repair does not raise
the count by itself while anything is in doubt, for the low count is the only sign that the owner's pointer may be the wrong one. A folder, inodes 1 to 4:
`--accept`. A name without an inode: `--forget`. A snapshot, also one whose map does not load (`damaged_snapshots`): `--forget-snapshot`. No act: an inode map or
reference map of the live volume that does not load; `fsck` ends with the error, which is logged, and writes nothing.
No snapshot is made over an inode not read whole, `get_attribute` of an access row there is an error, and a name holds no NUL.
**Not closed:** a piece that parses and points at a wrong block inside the volume is believed by every delete, write and truncate. That
needs a check over the record.

**`fsck --repair` is all or nothing.** It lowers a count only when every record of the volume says for certain what it owns.
An inode is damaged (`damaged_inodes`) when it does not parse or is not read whole, when it names a block past the volume or one
that another live inode or the maps name, when it names a block the map counts too low while another count would go down, or when
one of its lists stops short of what follows (a hole, the size) and the block right behind that piece is in use and nobody's.
Counts that are too high for a block that has an owner are `high_blocks`: room lost, no fault.
With one damaged inode the repair writes nothing at all (`repaired` false), the blocks without an owner are `held_blocks` and
stay in use, and the volume is not clean. The way on is to copy out what can be read, delete the file, and repair again. Not
seen: damage of a time, a size, an attribute's value or a name that leaves every list whole. It frees nothing.

## §R4 `FileKind` (enum, 4 bytes)

| discriminant | variant |
| ---: | :--- |
| 0 | `File` |
| 1 | `Directory` |
| 2 | `Symlink` |
| 3 | `System` (attribute catalog, snapshot index, reclaim queue) |

## §R5 `Extent` (24 bytes) and `AttributeValue` (enum)

`Extent`: `logical_offset u64` (byte offset in the object) ‖ `physical_block u64` ‖ `length u64`
(bytes). An extent list is `Vec<Extent>`.

`AttributeValue`:

| discriminant | variant | payload |
| ---: | :--- | :--- |
| 0 | `Int` | `i64` |
| 1 | `Float` | `f64` |
| 2 | `String` | `String` |
| 3 | `Blob` | `len` ‖ bytes |
| 4 | `Vector` | `len` (element count) ‖ `f32` × len |

KATs: `Int(-42)` = `00000000 d6ffffffffffffff`; `String("hello")` = `02000000 0500000000000000
68656c6c6f`; `Vector([0.1, 0.2, 0.9])` = `04000000 0300000000000000 cdcccc3d cdcc4c3e 6666663f`.

## §R6 `Inode` record

| # | field | type |
| ---: | :--- | :--- |
| 1 | `id` | `u64` logical inode id |
| 2 | `kind` | `FileKind` §R4 |
| 3 | `size` | `u64` logical byte size |
| 4 | `chunks` | `Vec<Extent>` (inline part only when spilled, §R8) |
| 5 | `attributes` | `Map<String, AttributeValue>` — small values |
| 6 | `large_attributes` | `Map<String, Vec<Extent>>` — the extents holding an encoded `AttributeValue` (§R10) |

`parent`, `name`, `ctime`, `mtime`, `atime` are NOT part of this record (they ride §R7). Small vs
large: a `Vector` over 64 elements, a `Blob` or `String` over 256 bytes goes to `large_attributes`.
An access row (`owner`, `grants:*`) is read in its place in `attributes`. One found in `large_attributes`, or missing from an inode
not read whole (§R3), is a DOUBT and refuses everyone but the kernel (ROWDOUBT, SR10913); only a row in neither map is "no row".
The top folder is never a set-aside home, so damage there puts no object below it in doubt: refused are changes directly in it, and objects
that have no owner row of their own or of a nearer folder. The mount logs it. The `name` row of a FAT file's access record (up to 765 bytes) is read apart, where it is stored. `fsck`
reads every value stored apart and names those that do not decode, and access rows stored apart, as `damaged_rows`. A value that does
not decode never stops the set or the removal of that attribute, or the delete of its file.
KAT: `Inode::new(101, File)` = `6500000000000000 00000000 0000000000000000 0000000000000000
0000000000000000 0000000000000000` (44 bytes).

## §R7 Inode meta trailer (v6+, hand-packed, 42 + n bytes)

| off | len | field |
| ---: | ---: | :--- |
| 0 | 8 | magic `"UNAFSMT1"` (`u64` LE `0x31544d5346414e55`) |
| 8 | 8 | `parent` `u64` (0 = none) |
| 16 | 8 | `ctime` `u64` unix seconds |
| 24 | 8 | `mtime` `u64` |
| 32 | 8 | `atime` `u64` (stamped at create and write only — noatime) |
| 40 | 2 | `name_len` `u16`; `0xFFFF` = name not stored |
| 42 | n | name, UTF-8, n ≤ 255 |

Refused: magic present but fewer than 42 bytes; `name_len` > 255 (and ≠ 0xFFFF) or past the block;
a name that is not UTF-8.

## §R7a Inode times trailer (v6+, hand-packed, 24 bytes; SR10806)

The nanoseconds inside the seconds of §R7. It is the LAST part of the block, straight after the versions trailer, or where that
would be.

| off | len | field |
| ---: | ---: | :--- |
| 0 | 8 | magic `"UNAFSNS1"` (bytes `55 4e 41 46 53 4e 53 31`) |
| 8 | 4 | `len` `u32`: the whole trailer's bytes, 24, and no other number |
| 12 | 4 | `ctime_ns` `u32` |
| 16 | 4 | `mtime_ns` `u32` |
| 20 | 4 | `atime_ns` `u32` |

All little-endian. Nothing is refused for it; the inode is torn (§R3, SR10912): one flipped bit in the magic or in `len` is put right; a value ≥
1,000,000,000 is read as 0 and the others are kept; anything more, all three are read as 0.
Absent = three times of whole seconds; it is not written when all three are 0, nor on v3 to v5 volumes.
The superblock version, ROCOMPAT and INCOMPAT words do not change: a reader built before it stops at the versions trailer, or
finds no magic it knows, and reads the same seconds. A writer built before it drops it.

**The order.** The times a build gives on one volume rise strictly, whatever the file and across restarts, but for the two
exceptions named in 3 and 4 (`UnaFS::stamp`). "The last time" is that of §R12a; only times the volume itself gives move it.

1. The clock is past the last time: the clock's time.
2. It is not: one nanosecond after the last. While the clock stands still or is behind, N changes move the volume N ns, no more.
3. The clock was set back, or lost. The times go on from the last one by rule 2: an edit is never missed for it. The volume is then
   ahead of the clock by what it was set back, until the clock has caught up. Once a mount the log says by how many seconds, at the first
   change that finds the clock 2 s or more behind (and 1 s more for each round-up of rule 4 in force).
   The volume's own round-ups (rule 4) are not the clock's doing: they are taken off before the day below is measured (SR10906). After a mount
   their number is not known; a last time less than 1,000,000 ns past a whole second is taken to hold both, any other one none.
   Exception: a clock that a person or a time server set lies 86,400 s or more behind the last time. Then the volume's times were wrong
   and not late: the clock's time is given, the last time goes back to it, and the log says so. Files stamped before that look newer
   than edits after it. A change that is given up does not take the volume back: the next one starts from the last time as it was (SR10916).
   A time that `set_stamps` hands back in the next change is in use and not given up.
   Nor does one take it forward by a day or more: when the clock then lies a day behind a last time that no commit holds, the last
   committed one stands again. A smaller step goes on, because a program can have read that time.
   A clock that runs from a battery only, or from nothing, never does this.
   Every bound here is measured in nanoseconds between the two times, never by their seconds alone.
   **No clock is set** (SR10905): the times go on from the last one by rule 2, and each mount says once that no clock is set. A volume without a last time begins
   at the day the system was made (its commit's day; at least 2026-01-01), or right after the highest time (below the year 2100) that the changed file, its folder and the root
   folder show, if that is later (SR10915); this is asked at each change until a clock is read. So no time given is 0 and the order holds; the dates are too early.
   When the clock comes it is past them, and rule 1 goes on. A clock that is there but could not be read at that moment is the
   same, and nothing is said.
4. (This rule goes when every inode has room, `docs/dev/evidence/finetimes/CURES.md`; until then three faults of it are known and stay: after a million
   changes in one mount with the clock behind, the round-ups of the mark are no longer seen, and each mount can add 2 s more; an edit after a restart with the clock behind may get no
   round-up, 19 of 20 on a machine that never has a clock; the kept versions a save by rename carries over can take the last room too.)
   The inode has no room for the 24 bytes: the next whole second, 0 ns, and
   the last time becomes that. **The cap** (SR10906): only up to the second 2 past the clock's; with the clock further behind than that, twice in
   all until it is past the last time again. It is reckoned from the last time and the clock, so it holds across mounts: after a mount a last time
   less than 1,000,000 ns past a whole second counts as rounded up twice already. Any
   further change of such a file gets the whole second the volume stands at, 0 ns, and moves the last time only by rule 2's
   nanosecond. With the clock in second S: the first such change gets S+1, the second S+2, all others S+2 again. So such files never put the volume
   more than 2 s ahead (beside rule 2's nanoseconds), however many they are and however long it goes on. After the cap the order AMONG such files,
   and between one of them and a file with nanoseconds in the same second, is lost, and each mount says so once.
   Only a time given by the change itself is rounded up (SR10902). When an attribute, a longer name or many pieces take the last room, the contents time
   (mtime) keeps its second and loses the part below it: it is never raised, so an output never becomes newer than an edit made after it, and
   no time a program set is raised. The change time (ctime) is rounded up, since the change gave it.
   What is left: a source edited in the second its output was made in, and given the last attribute BEFORE it is built, reads
   as made at that second's start, and that edit is missed. The record has no room to say more; the log names the file.
   **What that costs a build**, both ways (the cloud's lane, 2026-12-30, 12 rounds each): outputs AND source without room, 11 of 12 edits
   missed; dep-info without room beside a source with it, 12 of 12 builds with nothing changed compiled again. So the first such write of
   a mount is logged by the file's name with that consequence, and a Linux program that asks `statfs` of a folder is told, in its terminal,
   when any file below it was written without room in this mount (`UnaFS::no_room_under`).
   **When it happens.** Attributes take the room, and how many it takes depends on the file's pieces (SR10907). Extents and the ring of versions
   go to blocks of their own, but then 1,024 bytes of the record are kept free for the spill trailer. So a file keeps its room however many
   pieces it comes to have, as long as its record without the pieces and its meta trailer are together 3,048 bytes at most (2,992 with a ring of
   versions of up to 4,096 bytes): about 2.9 KB of attributes. Above that, up to about 3.9 KB, it has room only while its pieces fit in the record too, 24
   bytes each, and simply writing data can take it (test b06 of `time_faults.rs`, at the byte). A file made
   without attributes always starts with room, whatever its name, and keeps it with 400 extents, a ring of versions, an owner and eight
   grants (test `a_file_starts_with_room_and_only_attributes_take_it`). In a file of
   one piece it takes about 3.6 KB of attributes: 13 texts of 250 bytes, or as many vectors of 62 numbers. A file that is given such attributes as it is made (`create_files_batch`) can start without room.
   In a build's target folder on UnaOS 0 of 68 files had none.
5. A clock with whole seconds only (an embedder's `set_clock_hook`): its seconds as they are, in no order, nothing recorded.

What a volume ahead of the clock costs: a source brought in with its own date (`cp -p`, `tar`, `rsync`) after a build can be older than
the outputs, and is not built. The window is under 2 s by rule 4 and the whole set-back by rule 3.

**A truncate is a change** (SR10901): also one to the size the file already has, so `: > stamp` and `File::create` on an empty stamp file give
it new times (ctime, mtime, atime), as Linux does. It keeps no version: no byte was replaced. A file on a FAT volume gets its one last-write
time so too (SR10908), when a clock is set.

Times a program sets (`set_times`, `set_stamps`; `utimensat`, `futimens`) are stored exactly as given, never raised, earlier or later than
the clock; only where there is no room is the part below the second cut. That is the one place where a stored time is lower than the one
asked for, and the log names the file. They do not move the last time.
"Now" (`touch`, `UTIME_NOW`) is not such a time (SR10903): the volume gives it, by the rules above, and rule 4 rounds it up. `set_stamps`
knows it because it is the last time given, to the nanosecond.
A v3 to v5 volume keeps no times (§R7): every one reads 0, so there is no order to keep and none is claimed. A FAT volume keeps them to 2 s:
a file changed within two seconds of a build is not built again.

## §R8 Spill trailer `IndirectTrailer` (v4+, record codec)

| # | field | type |
| ---: | :--- | :--- |
| 1 | `magic` | `u64` = `0x554E414653585054` ("UNAFSXPT" read as a big-endian number; bytes on disk `54 50 58 53 46 41 4e 55`) |
| 2 | `total_extents` | `u64` — inline + overflow |
| 3 | `overflow_len` | `u64` — byte length of the overflow list |
| 4 | `index` | `Vec<Extent>` — the indirect blocks holding the overflow |

The overflow is a `Vec<Extent>` (§R1) stored across `index` (extent-backed budget); the reader
appends it to `chunks` and checks the total. A writer keeps as many leading extents inline as fit
`4096 − 1024 (trailer reserve) − |inode without chunks| − |meta trailer|`, 24 B each.

## §R9 Directory data: `Vec<DirEntry>`

A `Directory` inode's data (its extents) is one `Vec<DirEntry>`; an empty directory holds the
8-byte empty list. `DirEntry`: `name String` ‖ `inode_id u64` (logical) ‖ `kind FileKind`.

## §R10 Spilled attribute value, flat catalog

* A large attribute's extents hold one encoded `AttributeValue` (§R5).
* v3–v5 attribute catalog (inode 2's data): `Vec<CatalogEntry>`, `CatalogEntry` = `key_hash u64` ‖
  `val_hash u64` ‖ `inode_id u64` (FNV-1a 64 of the key bytes; the value hash per `catalog::hash_value`).

## §R11 v6+ catalog record (hand-packed, 40 bytes) and §R11a B+tree nodes

Inode 2's data on v6+: `"UNAFSCX1"` ‖ `eq_root u64` ‖ `ord_root u64` ‖ `entries u64` ‖ FNV-1a 64 of
bytes 0..32 (`u64` LE). The roots name `UNAFSBT1` B+tree nodes; the node layout and the key
encodings are specified in `btree.md` §2 and `index.rs` (equality key `key_hash ‖ val_hash ‖
inode_id`, ordered key `key_hash ‖ tag ‖ value ‖ inode_id`, all big-endian for byte order).

Snapshot index (inode 3's data): `Vec<SnapshotEntry>`, `SnapshotEntry` = `generation u64` ‖
`imap_block u64` ‖ `imap_leaves u64` ‖ `name String` ‖ `creator String` ‖ `timestamp u64`.
Reclaim queue (inode 4's data): `Vec<ReclaimEntry>`, `ReclaimEntry` = `generation u64` ‖
`blocks Vec<u64>`. Both exist (empty, 8 bytes) from format.

## §R12 Root record (hand-packed, 80 bytes, one per 512 B slot of block 1)

| off | len | field |
| ---: | ---: | :--- |
| 0 | 8 | magic `"UNAFSRT1"` |
| 8 | 8 | `generation` `u64` (0 = invalid slot) |
| 16 | 8 | `imap_block` — top node of the inode map |
| 24 | 8 | `imap_leaves` |
| 32 | 8 | `next_inode` |
| 40 | 8 | `refmap_block` — top node of the refcount map |
| 48 | 8 | `refmap_leaves` |
| 56 | 8 | `free_blocks` |
| 64 | 8 | `flags`: bit 0 `GROW` (superblock rewrite may lag a grow), bit 1 `MIGRATE` (maps paged though block 0 may still say v6); bits 2..31 the INCOMPAT word (none defined: a set bit refuses the mount); bits 32..63 the ROCOMPAT word: bit 32 `VERSIONS` (§R17), bits 33..63 0 |
| 72 | 8 | FNV-1a 64 of bytes 0..72 |

Mount takes the valid slot (magic, checksum, generation ≠ 0) with the higher generation; a commit
writes the other slot as ONE sector — the format's only in-place write.

**The ROCOMPAT word** (VERSIONSCOMPAT, SR154; `root::ROOT_ROCOMPAT_MASK`). A feature whose records a reader
can ignore while READING but not while WRITING or REPAIRING is not worth an INCOMPAT stamp (BP-storage-6:
an older reader would refuse the whole volume) and not safe as a bare additive record (an older repair
would undo it). It takes a bit here instead. The rule, from SR154 on: a reader that finds a ROCOMPAT bit it
does not know (`flags & ROOT_ROCOMPAT_MASK & !ROOT_ROCOMPAT_KNOWN ≠ 0`) MOUNTS the volume READ-ONLY
(`UnaFS::read_only`): reads, listings and the dry-run fsck work; every public mutation is refused before it
stages, every commit before the root flips (what was staged is discarded), and `fsck --repair` before it
walks — all as `FileSystemError::ReadOnly(<the unknown bits>)`; mount drains no reclaim queue. A reader
that KNOWS every set bit mounts read-write and carries the word on every commit. Bits are set by the first
write that needs them and never cleared. Every NEW ROCOMPAT feature follows this path: its bit, its
`ROOT_ROCOMPAT_KNOWN` entry, and the record that needs it. Honest edge: every reader built before SR154
ignores bits 32..63 (it tests bits 0 and 1 only) — the word protects a volume from readers built after
SR154 that predate a LATER bit, not from the builds before it. `tools/unafs fsck` prints
`rocompat=<versions|none|unknown:0x…> read_only=<0|1>`.

**The INCOMPAT word** (ROOTINCOMPAT, SR159; `root::ROOT_INCOMPAT_MASK`, bits 2..31). A feature a volume TURNS
ON whose records a reader must understand even to READ (not a whole-format change: that still bumps the
superblock stamp, BP-storage-6) takes a bit here. The rule, from SR159 on: a reader that finds an INCOMPAT bit
it does not know (`flags & ROOT_INCOMPAT_MASK & !ROOT_INCOMPAT_KNOWN ≠ 0`) REFUSES THE MOUNT — not read-only:
refused, before the maps are loaded — as `FileSystemError::Incompatible(<the unknown bits>)`; the kernel's
mount prints `[unafs] mount refused incompat=0x…` and `tools/unafs` refuses every mounted command with the same
words. This build knows no INCOMPAT bit (`ROOT_INCOMPAT_KNOWN = 0`) and writes none; the build that names the
first one carries it on every commit the way `UnaFS::rocompat` carries the ROCOMPAT word. Honest edge: readers
before SR159 test bits 0, 1 and (from SR154) the ROCOMPAT word only, so they ignore an INCOMPAT bit; a feature
that must lock THOSE readers out still needs the stamp. The dry-run fsck also names `versions-flag-missing`
(`FsckReport::versions_flag_missing`, counted by `is_clean`): rings hold versions under a root without the
`VERSIONS` bit (a B714 volume); `fsck --repair` sets the bit (SR154) and reports the finding it healed.

## §R12a The last time given (32 bytes after the root record, in the same sector; SR10806)

| off in the sector | len | field |
| ---: | ---: | :--- |
| 80 | 8 | magic `"UNAFSHS1"` |
| 88 | 8 | `secs` `u64` unix seconds |
| 96 | 4 | `ns` `u32` |
| 100 | 4 | 0 |
| 104 | 8 | FNV-1a 64 of bytes 80..104 |

The last time the volume itself gave (rules 1 to 5 of §R7a; never one a program set), at that commit; it goes to the disk in the commit's own sector write. A bad magic, checksum or
`ns` ≥ 1,000,000,000 reads as "none", as does a sector an older build wrote (zeros). With none, a changed file's own time stands for it if the clock is
less than 2 s behind that. An older reader reads bytes 0..80 only.

## §R13 Maps (hand-packed raw arrays)

* Refcount-map leaf: 1024 × `u32` LE — the reference count of blocks `leaf × 1024 + i`.
* Inode-map leaf: 512 × `u64` LE — slot `leaf × 512 + i` holds logical inode `i`'s current block,
  0 = unallocated.
* v7 paged index node: 255 × 16 B entries `(block u64, sum u32, used u32)` (`block` 0 = hole: an
  all-zero subtree with no block; `sum` = `h ^ (h >> 32)` truncated to `u32`, `h` = FNV-1a 64 of the
  child's 4096 B; `used` = non-zero entries under the child), then `"UNAFSMN1"` at 4080 and FNV-1a
  64 of bytes 0..4088 at 4088. Levels are a pure function of the leaf count (fan-out 255).
* v3–v6 legacy index: 512 × `u64` LE raw child pointers; one level up to 512 leaves, two past it
  (v5+ only). No sums, no holes.

## §R14 Version-2 superblock (read-only migration source, 77 bytes)

`magic [u8;5]` ‖ `version u32` (2) ‖ `block_size u32` ‖ `block_count`, `root_inode`, `free_blocks`,
`bitmap_start`, `bitmap_blocks`, `journal_start`, `journal_blocks`, `catalog_inode` (8 × `u64`).
v2 inode ids are physical block ids; `legacy::LegacyVolume` reads it, nothing writes it.

## §R15 Implementation map and proofs

* `unafs::codec` — §R1 (`Writer`, `Reader`, `Encode`, `Decode`, the budgets, `DecodeError {record,
  field, offset, kind}`); the per-record impls sit beside each type (`inode.rs` §R4–§R6/§R8, `fs.rs`
  §R9/§R11 lists, `catalog.rs` §R10, `superblock.rs` §R2, `legacy.rs` §R14). Hand-packed records:
  `root.rs` §R12, `inode.rs::meta_bytes/apply_meta` §R7, `index.rs` §R11, `btree.rs` §R11a,
  `maptree.rs`/`refmap.rs` §R13.
* Proofs: `tests/kat_vectors.rs` (golden bytes, unchanged by SR53), `tests/codec_oracle.rs`
  (2,000 drawn values per record type × 12 types; digests cut against bincode 2.0.1 at the M1
  commit), `tests/codec_volume.rs` (v3/v5/v6/v7 whole-volume images cut under bincode, byte-equal),
  `tests/codec_fuzz.rs` (mutated records: never a panic, every refusal typed and field-named).
* `tools/unafs dump --records <image>` prints every record of a volume, field by field, in this
  page's names and order.
* The `.geode` v1 archive (Geode, GEODEMETA SR148) carries these records whole in the §R1 codec: the host
  crate `handlers/geode` packs and unpacks it, its ONE encoder/decoder `unaos/libs/fs/geode_core` (GEODEMOD SR157) both rings link; the KERNEL's writer and reader is
  `unaos/crates/kernel/src/fs/geodew.rs` (GEODEBACKUP, rmbp-ledger B740: Settings > Storage backs the home up to a
  removable volume and restores it, streaming, a chunk per mount hold). Neither carries a file's previous
  versions (§R17 `una:versions`): v1 has no field for them.

## §R16 The kernel mount lock: what MOUNT guards, and the read that leaves it (HIDSTALL2, rmbp B670)

The kernel keeps ONE live mount of the volume, `MOUNT` (`unaos/crates/kernel/src/fs/unafs.rs:567`), taken
IRQ-masked by `with_unafs`; every transaction (the lazy bind, a write and its commit, K5B's fused ACL
persists) runs whole under it, because the in-RAM inode map, refcount map and allocator are one `&mut`
structure. A file's DATA read no longer does: flight 36 boot 3 measured `[vfs] tx what=read
path=/apps/AETHER.ELF list_ms=1092` — a 3.2 MB read held MOUNT masked for 1.1 s (LOCKREG `held_max_at=
unafs.rs:567`, HIDSTALL `masked_max_ms=1092`). `fs::unafs::splitread::read` plans under MOUNT (resolve,
inode, extents, the root `generation` of §R12, the bound mount's epoch and partition span), reads the
extents' blocks with MOUNT released through the same block-layer calls the mount's device makes, then
re-takes MOUNT and checks generation and epoch. The check is sufficient because of this page's format
rules: a committed block is never written in place, and the blocks of a committed file are re-used
only after a commit flips the root to a higher generation (§R12), so an unchanged generation means
the bytes read are the bytes the extents named. Any change, unaligned extent or device refusal runs
the read again in one hold (`fallbacks=`). `tests unafslock` holds it: `:: UNAFSLOCK: ops=<n>
held_max_ms=<n> io_under_lock=0 -> PASS ::` (every MOUNT hold of the read and of a concurrent metadata
loop ≤ 5 ms, bytes equal to a reference read). Built under `wc` on x86; the call site in
`NativeBackend::read` (`fs/vfs.rs`) is the seat's fold. Directory listings, and a write op's own blocks, still
hold MOUNT across their I/O.

**The commit's card writes leave MOUNT (UNAFSWRITE, rmbp B825).** The same K8a rule lets a COMMIT write
without the lock: the blocks a commit writes (the moved inode-map and refcount-map leaves and index nodes) are
allocated in the refcount map's current view and free in the committed one, so nothing on disk names them until
the root flips (§R12), and the blocks the transaction released stay unallocatable until the flip's `freeze`. The
crate cuts its commit at the pre-flip barrier: `UnaFS::stage` (steps 0-3 in RAM, the blocks' bytes captured),
`StagedCommit::write_staged` (the blocks and the barrier, through any device on the volume), `UnaFS::flip` (ONE
root sector, only if the mount instance, the unwind count, the generation, the refcount epoch and the inode-map
length are what the stage saw; else `Restage` — nothing written, a whole commit lands everything — or `Lost`);
`commit` is the three back to back with the identical I/O order. A cut during the write leaves the old tree,
the written blocks free in it. The kernel's `fs::unafs::with_unafs_write` (x86 `wc`; an alias of `with_unafs`
elsewhere) runs a write op and its stage in one MOUNT hold, the write with MOUNT released, the flip in a second
hold. **Two writers never overlap:** a commit TICKET (the holder's task id) is held from before the op to after
the flip; every `with_unafs` waits for it before an attempt, and one that took MOUNT after it was taken releases
MOUNT untouched and restarts — otherwise a commit from newer RAM could rewrite a staged block and the late staged
write put older bytes under the root that names it. The mount device's read-ahead windows are dropped after a
write phase (they never saw it). A ciphered root, a mount with no bound span and the v6 migration commit whole.
Host proof: `tests/commit_split.rs` (three phases = one commit; restage; carried; a cut after the write; another
instance).

## §R17 The `una:versions` trailer (FILEVERSIONS, rmbp-ledger B714)

An overwrite is never the only copy (BP-bar-14; research B §6): when a write replaces a file's data, the
OLD extent list is kept as a VERSION of the inode instead of reclaimed. ADDITIVE: a new record kind, the
§R6 record and the superblock stamp unchanged (a v7 volume with versions is still v7, BP-storage-6).

**Placement.** Hand-packed, LAST in the inode block (§R3): right after the spill trailer when the inode is
spilled (its length is `32 + 24 × |index|`), else right after the meta trailer (or the §R6 record on
v3–v5). A reader built before B714 checks for the spill magic right after the meta trailer and stops after
the spill trailer, so it never reads this trailer: it mounts, reads and writes the volume as before.
Zero padding can never spell the magic, so an inode without versions is byte-identical to before.

| off | len | field |
| ---: | ---: | :--- |
| 0 | 8 | magic `"UNAFSVR1"` (`u64` LE `0x3152565346414e55`) |
| 8 | 4 | `form` `u32`: 0 = inline, 1 = extent-backed; any other refused |
| 12 | 4 | reserved `u32`, must be 0 |
| 16 | 8 | `len` `u64`: payload bytes, ≤ 4 MiB (the extent-backed budget, §R1) |
| 24 | … | form 0: the payload (`len` bytes, inside the block). Form 1: `n u64` ‖ `n` × `Extent` (§R5) — the payload's storage blocks |

Form 1 storage belongs to the inode BLOCK, like the spill index (§R8): every inode write re-encodes the
trailer (inline when it fits beside the record, else fresh storage) and releases the old block's storage.

**Payload, file inode — the RING** (oldest first): `"RING"` ‖ `count u32` (≤ 8) ‖ per version: `seq u64` ‖
`mtime u64` ‖ `size u64` ‖ `kept u64` ‖ `n u64` ‖ `n` × `Extent`. `seq` is the volume-monotone capture
number; `mtime`/`size` are the replaced contents'; `kept` = the blocks the capturing write released from the
live file (what the version costs). A version holds ONE reference on every block its extent list covers, so
a block shared by the live file and N versions has refcount N + 1; fsck's walk (`fsck.rs`) and a snapshot's
pin (`snapshot_blocks`) count each version once, matching.

**Payload, reclaim-queue inode (id 4) — the LEDGER**: `"LDGR"` ‖ reserved `u32` ‖ `next_seq u64` ‖ `n u64` ‖
`n` × (`inode u64` ‖ `oldest_seq u64` ‖ `count u64` ‖ `kept u64`), ascending by inode — one row per file with
versions, the sum of `kept` the volume's version cost.

**Rules** (`unafs::fs::versions`, policy on via `UnaFS::set_versioning`; the kernel's bound mount and
`tools/unafs` set it):
* A version is made by `write_data` starting below the old size, by `truncate_data` shrinking, by
  `replace_data` with `keep_version` (of the whole replaced contents; whatever the versioning flag says), and by
  `restore_version` (of the current contents; their references MOVE to the version, the live file takes
  new references on the restored blocks — no data block is written). Appends make none. File inodes only.
* Per file at most 8 (the oldest is dropped, its references released). Per volume: past 10 % of the
  volume's blocks (the ledger's `kept` sum), the version with the lowest `seq` ANYWHERE is dropped, until
  the sum fits.
* `unlink` releases every version with the inode; a Trash move is a rename, so the versions travel.
* fsck reports `versions` / `version_blocks` off the rings and `version_ledger_stale` when the ledger
  disagrees; repair rewrites the ledger from the rings.

**What an older reader does to it** (honest edges of an additive record): a pre-B714 build that REWRITES a
versioned file's inode drops the trailer (the versions' blocks keep their references: a leak its own
`fsck --repair` reclaims — never a wrong read); one that rewrites the reclaim-queue inode drops the ledger
(this build's fsck reports it stale and repair rebuilds it). A pre-B714 `fsck --repair` frees the blocks of
versions whose trailer it cannot see — after that, a version read on this build would return reused blocks.
Run fsck with the build that wrote the versions.

**The flag** (VERSIONSCOMPAT, SR154): the first version kept (`version_keep`: a replacing write, a shrinking
truncate, a restore) sets the root record's ROCOMPAT bit `VERSIONS` (§R12, flags bit 32), carried by that
transaction's commit and never cleared; this build's `fsck --repair` sets it on a volume whose rings hold
versions under a root without it (one B714 wrote before SR154). This build's repair rebuilds every refcount
WITH the rings (`reachability_counts` bumps each version's extents once, the same reference `version_hold`
took) and clears nothing: the ring, the ledger and the bit survive it. A reader that does not know the bit
mounts read-only and refuses `fsck --repair` (§R12's rule) — the repair above that would free every block
only a ring names. The builds that predate the bit (B714's and everything before it, the tree's own older
`tools/unafs` included) do not read the word: for them the warning above still stands; the rule binds every
reader from SR154 on, and any later ROCOMPAT bit gets the same protection from this one.

Proofs: `unaos/libs/fs/unafs/tests/versions.rs` (ten writes keep eight with their bytes; the bound drops the
oldest anywhere; remount; restore round-trips; unlink releases all; a reproduction of the pre-B714 inode
decode opens every inode block of a versioned volume — inline and extent-backed-after-spill — stamped 7;
SR154: the first version sets `VERSIONS` and `fsck --repair` reclaims nothing and every version reads back
after the free space is refilled; a pre-flag versioned root gets the bit on repair; a root with an unknown
ROCOMPAT bit mounts read-only, reads, and refuses writes, the commit and the repair with the device
byte-identical; SR159: every unknown INCOMPAT bit 2..31 refuses the mount naming exactly that bit (with an
unknown ROCOMPAT bit beside it, still refused, not read-only); a known low bit (`MIGRATE` on v7) mounts
read-write; the dry run names `versions-flag-missing` on a pre-flag versioned root and writes nothing, repair
sets the bit and the next dry run, and the one after a remount, are clean);
kernel `tests fileversions` (`:: FILEVERSIONS: writes=10 kept=8 restore=ok bound=ok v7reader=ok -> PASS ::`).

## §R17 The metadata reserve and the failed-write unwind (DISKRESERVE, SR152)

No record changes; this is allocator policy over §R13. A copy-on-write volume needs FRESH blocks to
delete: an unlink, a truncate and a rename each rewrite a directory record, an inode and the dirty
leaves of both maps before the commit (§R12) frees the old blocks. So a volume that data filled to the
last block could refuse the delete that would empty it. The allocator keeps a RESERVE for that:

* `refmap::reserve_for(block_count)` = 2 % of the volume, at least 64 and at most 4096 blocks, and never
  more than an eighth of a toy volume (under 512 blocks).
* A DATA block (the bytes of a file: `write_data`, and the contents `replace_data` / `replace_fresh` write — the
  callers of `RefMap::allocate_data`) is refused
  while the current view's free count is at or below the reserve. Every other allocation (inodes,
  directory records, the catalog and its B+trees, spill blocks, the reclaim queue, the snapshot index,
  the maps, a truncate's tail CoW) may spend the reserve to zero.
* The refusal is `FileSystemError::NoSpace` (the one variant every caller already maps to `ENOSPC`);
  `UnaFS::no_space_kind()` says which: `Reserve` (data at the reserve; deletes still work) or `Full`
  (no allocatable block at all). The kind survives the unwind below.
* `UnaFS::free_blocks()` is the USABLE count, the reserve excluded: the number the kernel prints
  (`[fs] full … free_kb=`) and the bar shows. The root record's `free_blocks` (§R12) keeps the map's
  own count. `tools/unafs stat` prints `volume blocks= free= reserve=`.

A failed public mutation (`write_data`, `truncate_data`, `create_inode`, `mkdir`, `create_file`,
`set_attribute`, `remove_attribute`, `set_times`, `unlink`, `rmdir`, `rename`, `replace_data`, `replace_fresh`)
that changed a count or
took an inode id is unwound to the committed root (`txn_unwind`, the reload `create_files_batch`,
`snapshot_create` and the commit already used), so no later commit persists half of it. A refusal that
staged nothing (a missing name, a taken name) unwinds nothing. As with `create_files_batch`, with
auto-commit off the unwind discards everything staged since the last commit. UNAFSCONTRACT (LEDGER SR10245): the
unwind also restores the ROCOMPAT word of the root the instance holds as committed (a version kept by the failed
transaction no longer leaves its `versions` bit for the next unrelated commit); an unwind whose reload fails leaves the
instance `Poisoned` (`UnaFS::standing`), and every public mutating entry point on it answers
`FileSystemError::MustRemount` until a new mount (before SR10245 it answered `NoSpace` and a later unwind that read could
clear it; SR10245 still left eight entry points answering `NoSpace` and `reclaim_drain` answering Ok, closed by
UNAFSCONTRACT2, LEDGER SR10246, with `tests/contract_api.rs` deriving the public API from the source). A non-Settled
instance's fallible reads first install a read view (a flush that answers Ok, then the committed root reloaded from the
medium) or answer `MustRemount`. Proofs:
`tests/reserve_logic.rs` (`failed_write_unwinds_to_committed_maps`,
`full_volume_still_deletes_renames_truncates`).

## The whole-file replace (UNAFSREPLACE, LEDGER SR10243; SAFE-SAVE-PLAN step S2)

No record changes: the two verbs write only through the encoders above (§R6 inode, §R9 directory list, §R11 catalog,
§R17 versions), so a volume they wrote reads on every build that reads v7 (`tools/unafs` built before them reads
and fsck's such an image clean: `docs/dev/evidence/wave36-local/unafsreplace/`).

* `UnaFS::replace_data(inode, data, keep_version)`: ONE transaction — the new contents written to fresh DATA blocks,
  the old ones released in RAM, the inode rewritten (same id, same attributes, same names); never through
  `write_data`'s chunking entry. `keep_version` keeps the replaced contents as one version (an empty file keeps none).
* `UnaFS::replace_fresh(parent, name, attributes, data)`: ONE transaction — a new file inode with the attributes in
  its first write, its contents, the index facts, the ONE directory record naming `name` rewritten to the new id, then
  the old inode (if any) released exactly as `unlink` releases one (`release_inode`, shared with `unlink`).
* The commit is the one root-slot write (§R12): a cut before it leaves the old tree, at or after it the new one (a
  torn slot falls back to the old), under the device contract and S below. A failed write is answered, not assumed: a
  failed write before the slot write is NotLanded (the old tree); a failed slot write is NotLanded (N2) or Unknown
  (UNAFSCONTRACT3, LEDGER SR10250). Room: the old contents keep their blocks until the flip, so the
  whole new contents need free data blocks; a full volume answers `NoSpace` with the committed tree unchanged (with
  versioning on, after the oldest versions were dropped when they could make the room, each drop its own commit).
* The answer (UNAFSCONTRACT, LEDGER SR10245) is `unafs::fs::Replaced<T>`, not a `Result` (`T` is `()` for
  `replace_data`, the new inode id for `replace_fresh`):
  * `Landed(T)`: autocommit on, the new tree is the committed root on the medium, durably — the root-slot write and the
    flush after it returned Ok, or after a failed slot write (or a failed flush) a later flush returned Ok and the
    read-back holds exactly this commit's tree: the active record and every block of the commit's identity (SR10246).
  * `Staged(T)`: autocommit off — the replace is in the instance's open transaction (the caller's, or a split driver's);
    nothing of it is on the medium until that transaction's commit lands (that commit call's own answer tells:
    `commit_answer` / `stage_answer` / `flip_answer`; `last_commit` is removed by SR10246).
  * `RunAgain`: split op on a full versioned volume — the OLDEST version on the volume was dropped instead and that drop
    is what is staged; nothing of the replace; the driver lands the drop and runs the replace again. Never an id 0.
  * `NotLanded { cause, unwound }`: the replace is not on the medium — no root-slot write was issued for it (N1), or
    after a failed one a flush returned Ok and the slots hold the root before it (N2). `unwound = true`: the instance's open transaction was discarded to the committed
    root; inside a caller's open transaction that is the caller's whole transaction. `unwound = false`: a refusal that
    staged nothing.
  * `Unknown { cause, doubt }`: the replace's root-slot write was issued and failed (or its flush did) and the medium
    could not be settled; it holds the old tree or the new. The instance is `Unknown` (`UnaFS::standing`) and refuses
    every change (`MustRemount`); `Doubt::resolve(device)` (or `UnaFS::resolve_doubt(&doubt)`, through the instance's
    device) flushes, reads the root slots (`root::read_active`) and the commit's identity, and answers `Landed`,
    `NotLanded`, or `Unknown`. UNAFSCONTRACT3 (SR10250): the identity is the SHA-256 of every written tree block (RAM
    only); under the device contract, and with nothing writing the volume outside the crate's commits, a resolve
    (early or late) answers `Unknown` or the truth, and a false `Landed` would need a SHA-256 collision.
  * Whose doubt (UNAFSCONTRACT3, SR10250): a `Doubt` reaches a caller only inside the answer that carried it
    (`Replaced::Unknown`, `CommitFate::Unknown`); `UnaFS::doubt()` and `UnaFS::resolve()` are removed, because the
    instance's pending doubt can belong to a commit that was not the caller's (the v6 -> v7 migration's second commit,
    a version drop, `snapshot_drop`'s drain). The answer is final; resolve only the doubt the answer carried;
    `UnaFS::standing` decides only whether the instance may be used again.
* THE DEVICE CONTRACT (UNAFSCONTRACT3, LEDGER SR10250, replacing SR10246's W, F, E, R; stated on `BlockDevice` and
  `Doubt`): W a write that returned Ok is what later reads of that block return until it is written again, durable
  only after a flush that returned Ok; F a flush returns Ok only when every earlier write is settled on the medium
  (each Ok write on it, each errored write on it in some form or never); R a read returns the medium or the bytes of a
  not-yet-flushed Ok write, an error never other bytes. Every answer about the medium holds only under it. E is dropped:
  every answer is decided after a flush that returned Ok, so F carries it, and E forbade a write that errored after
  reaching the medium with the device up, which the crate answers correctly. Crash consistency also assumes S: each
  512 B sector a write covers lands whole or not at all.
  UNAFSCONTRACT4 (LEDGER SR10258): S binds only a POWER CUT (no call returns an error for it); a write that returns an
  error may leave any bytes. After a failed root-slot write or block-0 rewrite the crate reads the block back and puts
  the old bytes back; when it cannot show the old or the new bytes the answer carries `FileSystemError::VolumeAtRisk`
  (the volume may not mount until repaired; `Doubt::at_risk`), never Landed. A doubt is bound to the medium: block 0
  as a mount reads it, and NotLanded (like Landed) needs the commit's own blocks to read back; else Unknown with
  `Doubt::why`. A refcount-map read fault belongs to the call that met it (`Storage(Io)`, never `NoSpace`). No on-disk
  change.
* The Result ops (corrected by UNAFSCONTRACT3, LEDGER SR10250; SR10246's "any other Err = no commit carrying them
  landed" was false for `snapshot_drop`), read with `CommitStats::commits` taken before the call:
  * Single-commit ops (all but the four below): `Ok` = the commit carrying the change landed; `Err` with cause
    `MustRemount`, or with standing Settled or Poisoned = it did not land; `Err` with standing Unknown and a cause that
    is not `MustRemount` = that commit is in doubt and no answer carries its doubt ("may or may not"); `commits` moved
    across an `Err` = only version-drop commits landed. For an answer with a resolvable doubt: autocommit off, then
    `commit_answer` (valid for the ops that defer their one commit; the list is on `UnaFS::commit_answer`).
  * `snapshot_drop` (enqueue commit carrying the drop, then drain commit): `Ok` = both landed; `Err` with `commits`
    moved = the drop is on the medium; `Err`, unmoved, standing Unknown, cause not `MustRemount` = the enqueue commit is
    in doubt; any other `Err` = the snapshot is still on the medium.
  * `grow`, `fsck(true)`, `recover`: `Err` with `commits` moved = a commit of theirs landed (a new mount and the op
    again finish it); `Err`, unmoved, standing Unknown, cause not `MustRemount` = their first commit is in doubt; any
    other `Err` = none landed.
  * `reclaim_enqueue` is one commit (measured). On v6 every commit is the migration's two, the first carrying
    everything. `CommitStats::slot_writes_issued` counts every root-slot write before it is called.
* `keep_version` on `replace_data`: one version of the replaced contents, subject to the volume bound below — the bound
  drops the oldest versions ANYWHERE first, so a save can drop other files' oldest versions, and a kept version larger
  than the bound by itself is dropped at once. On a full volume with versioning on, `nospace_room` drops the oldest
  versions anywhere (each its own commit under autocommit, landed and kept whatever the replace answers).
* `replace_fresh`: needs room for one block more than `replace_data` at the threshold (the new inode block); large
  attributes are metadata and may spend the metadata reserve; the file gets a new creation time and exactly the
  attributes passed (none of the old inode's rows); the old id is invalidated (`NotFound`). Events (std builds) only
  on `Landed`: `Unlinked:<name>` on the old id, then `Replaced:<name>` on the new.
* A refcount-map leaf that cannot be READ inside `nospace_room` is an I/O error, never `NoSpace` (SR10245 D6): a failed
  read no longer drops a version.

Proof: `unaos/libs/fs/unafs/tests/replace_logic.rs` — for each verb and a spread of sizes (empty, one block, several,
over the 4 MiB chunk threshold; growing, shrinking, equal), under autocommit and the kernel's split path, every write
k of the op failed five ways (refused, landed-then-error, cut before, cut after, torn), each remounted and checked.
