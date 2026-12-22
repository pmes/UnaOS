# THUMB-STORED (SR1612): a small picture kept with its file on UnaFS

A design for the seat. No code was written. The bench's API was read at `origin/exec-unafsreplace` 1272959a1, which will move; what this depends on is named, by function, at the end.

## The answer in short

Keep the small picture as part of the file's **contents**, not as an attribute beside them. UnaFS already has one place through which every replaced content passes when it becomes a kept version (`versions::Held`). If the small picture travels in it, an old picture can never stand beside new contents, because the change that replaces the contents takes the picture away with them. Nothing has to remember to check.

## Why not an attribute

`set_attribute(inode, key, Blob)` would hold one today, and it is the wrong place:

| what happens | with an attribute |
|---|---|
| `replace_data` saves the file | every attribute stays: the old picture stands beside the new contents |
| `replace_fresh` saves the file | attributes are exactly what the caller passes: the picture is lost at every save |
| a file is put back to an old version | the picture stays that of the version just left |
| telling whether it is stale | by `mtime`, which is whole seconds: two saves in one second with one length look the same |
| each write | goes through the attribute index (`index_apply`) and moves the file's change time (`stamp_meta`), so a backup tool sees the file as changed |

## The shape

One optional slot on the inode's contents: `derived { made_by: u16, len: u32, extents }`.

- **It belongs to the contents.** A file's contents change in four places, each of which calls `stamp_data`: a write (fs.rs:3265), a truncate (3654), `replace_data` (3790) and `restore_version`. (The fifth call, 5551, is `rewrite_data_inner`, a directory's and the catalog's.) `replace_fresh` makes a new inode and carries the old one's versions to it. Each drops the slot, or, when the old contents become a version, moves it into `Held` and so into that `VersionEntry`. Putting a version back brings its picture back.
- **Versions get pictures too,** at no extra write: the entry carries the same extents. The version list could show a picture for each.
- **`made_by`** is the version of the rule that made it (thumb_core's box and road). A newer rule reads an older one as absent.
- **What is stored:** the 160 x 120 picture as a PNG, which pixel_core writes and reads today. It is exact, so the card and the cells look the same as now.
- **On the disk:** a small trailer after the versions one, in the way §R17's is, so an older reader stops before it. An older `fsck --repair` would free blocks it cannot see named, which is the case VERSIONSCOMPAT met: it needs a read-only-compatible root flag of its own.

## The verbs it needs

1. `derived(inode) -> Option<(made_by, bytes)>`: a read through the same gate as the file's own bytes.
2. `set_derived(inode, seen, made_by, bytes)`: stored only if the contents are still the ones the picture was made from; refused otherwise, changing nothing. `seen` comes from the first verb or from opening the file. The simplest honest value is a number stamped where contents change: `data_generation`, the root's commit generation (`RootRecord::generation`, already monotone) written beside `mtime` by `stamp_data`.
3. `replace_data` and `replace_fresh` take an optional picture, so a save writes both in one commit or neither.
4. `drop_derived(blocks)`: frees pictures until that much room is back. **Pictures go before any kept version and need no permission:** nothing of the person's is lost.

It must also: leave `ctime` and `mtime` alone; stay out of the index; never spend the metadata reserve (attribute blocks may, by `replace_fresh`'s note, so this needs the data side of `alloc_block`); answer `NoSpace` by storing nothing, quietly.

`data_generation` is worth having whatever is ruled here: it is the change number the memory cache's `change` field is waiting for (SR1611).

## When it is written: never by looking

| moment | who |
|---|---|
| a program of ours saves a picture (Facet, a screenshot, an export) | it has the pixels in hand: the small one goes in the same commit |
| a file is copied inside UnaFS, or a version put back | it comes along |
| the machine is idle and on mains power | one low-priority job walks files with none, newest first, 64 to a commit, and stops at the first key press |

Opening a folder writes nothing, as today: a missing picture is made in memory. The job is a preference of the person's, so it is Principia's (BP-handlers-5): on by default is Peter's to rule.

A disk that is not UnaFS gets nothing written on it, ever.

## What it costs

Measured with thumb_core and pixel_core on the test files:

| picture | raw | PNG | blocks | read back |
|---|---|---|---|---|
| 12 MP photo, grainy | 76.8 KB | 46.9 KB | 12 | 0.5 ms |
| 48 MP photo | 76.8 KB | 39.1 KB | 10 | 0.5 ms |
| RAW | 67.8 KB | 30.0 KB | 8 | 0.5 ms |
| screenshot, tall | 26.4 KB | 14.3 KB | 4 | 0.2 ms |

- **A folder of 5,000** (4,200 pictures and films): about 45,000 blocks, 185 MB, 0.7 % of its 25.9 GB. As JPEG it would be 2 to 8 KB each, one or two blocks: about 30 MB. We have no JPEG writer; that is the one thing worth building first if the 0.7 % is thought too much.
- **A save** gains 4 to 12 data blocks in a commit it makes anyway.
- **A first screen** of 48 becomes 48 short reads and 25 ms of decoding, against 2.1 s of processor time now. This is estimated from the figures above, not measured on UnaFS.

## Who calls what

- **thumb_core** gains `stored(bytes) -> Option<Rgba>` and `store(&Rgba) -> Vec<u8>`: the one form, for both rings.
- **The file browser, the usage card, Quick Look:** nothing changes. They ask `Previews` as now. A stored picture is the FINAL answer, unlike a photo's own small one.
- **The service** (Matrix's on the host, a UnaOS one later): its looker asks `derived` where it now asks the cache and then `quick`.
- **The usage screen's walk** (`usage_core::unafs_walk`) counts a file's blocks from its extents and its large attributes. It must count these as well, or they turn up as space nobody owns. They should have a line of their own, "small pictures", with one action that frees them.

## What stays with the file's owner

The picture is contents. It lies in the same encrypted blocks, and reading it must need the right to read the file, on every road: that is why verb 1 goes through the file's own gate, and why there is no shared folder of pictures anywhere. The Trash moves it with the file; deleting the file frees it.

## For the seat to rule

1. The slot on the contents, as here, or an attribute with a check. I recommend the slot: it needs a change to the format, and cannot be stale.
2. PNG now, or a JPEG writer first.
3. The idle job: on by default, or asked for. (Peter's.)

## What this depends on in 1272959a1

`versions.rs`: `Held`, `VersionEntry`, `version_hold`, `version_keep`, `restore_version`, `versions_remove_listed`, `encode_ring` / `decode_ring`. `fs.rs`: `stamp_data`, `replace_data`, `replace_fresh`, `replace_txn`, `with_room_permit`, `alloc_block`. `inode.rs`: the trailers, `INODE_VERSIONS_MAGIC`. `root.rs`: `generation`, `ROOT_ROCOMPAT_KNOWN`. Coming changes named by the bench: a getter for `replace_fresh`'s real charge (it must include the picture), the permit and snapshot fix, and saves that keep version history (which this design leans on). Not read: how a snapshot reads an old inode's trailers, and `fsck`'s own walk.
