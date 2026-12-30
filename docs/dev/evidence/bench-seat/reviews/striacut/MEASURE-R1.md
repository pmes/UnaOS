MEASURE: PASS WITH CONDITIONS

Read at e8741599a (code) and 1077e7560 (platform). Nothing was built or run. K/ = unaos/crates/kernel/src/, S/ = unaos/crates/user-stria/src/.

## Conditions, worst first

1. **Media can have no opener.** `appres::registrants` (K/fs/appres.rs:710) lists built-ins plus programs already sighted. STRIA.ELF is sighted only by a launch or a listing of /apps (K/fs/assoc.rs:1248-1257, K/video/quarry/columns.rs:388). The only sweep is inside `tests appres` (appres.rs:594). With the `player` row gone, a film on a fresh volume gets `none`. A stored `org.unaos.player` mapped to `org.unaos.stria` also fails: `opener_of_preferred` returns the bare signature when nothing is sighted, and `available()` refuses it. Fix: sight /apps/STRIA.ELF before the registry build at login, and return its path as the fallback.
2. **The save as written fails in a home on UnaFS.** `SYS_RENAME` takes root names only, no directory component (una-abi 316-345). `SYS_UNLINK` takes a handle, not a path. The right verbs exist already: `SYS_PATH_WRITE` with `PATH_W_UNLINK` (una-abi:1301) and `PATH_W_RENAME` (2605). Rename is same-volume, native UnaFS only; FAT answers -ENOTSUP, so FAT needs its own road. No una-abi append is needed.
3. **1080p film room.** `fb` (S/main.rs:98 area, `Win.fb`) and `Session.pend` (`VID_W*VID_H`) are heap. At 960x540 logical, scale 200, each is 7.9 MiB in an 8 MiB class: 16 MiB before a decoder. AV1 1080p decoder state is 55.4 MiB by S/media.rs `bytes_per_px`. Room is about 60. So AV1, VP9 and H.264 1080p films are all refused; the kernel plays AV1 1080p today. The design's risk table leaves these buffers out. The surface itself is outside the heap: draw into it.
4. **FILE_CAP is also a safety bound.** S/main.rs:102-105 and S/reader.rs (`table_cost` note): a Matroska or fragmented MP4 table is allocated before admission, up to `TABLE_MAX`, 1 GiB (demux_core lib.rs:1018). Without the cap a crafted file ends Stria by memory. The kernel budget keeps the system up.
5. **Media keys have no drain and a wrong play state.** Step 8 drops `player::service()` from K/video/quarry/live.rs:3121 and names no replacement. `fn_row_usage` may use atomics only (K/video/fnrow.rs header), so it cannot do the owner pick, which reads attributes. Bluetooth `playing()` reads `hda::play::busy()` (K/drivers/bt/avctp.rs:275-281), which is the kernel play, not the ring-3 stream. Then Pause and Stop do nothing, and Play while playing sends a toggle that pauses (avctp.rs:182-184). `bezel::arm_transport` needs the same state.
6. **Scale is unreadable before CREATE2.** The info header is written at the first CREATE2 (una-abi WIN_INFO_MAGIC_OFF note). Step 2 sizes the first window from it. This is the first thing that will go wrong.
7. **Colour is lost.** vplay.rs 1308-1325 (`open_colour`, `bitstream_colour`) sits in the block called dead. It fills an unstated AV1 colour from the bitstream through `Demuxer::fill_colour`. user-stria never calls `fill_colour`; it uses `t.colour` only. AV1 chroma is bilinear in the kernel (`colour_rgba_av1`), nearest in S/media.rs.
8. **Paused edits show the old picture.** `edl::play::Player::seek` when paused only sets `now_t` (S/edl/play.rs:535). The kernel restarts the job and shows the frame. Every paused edit, jump and scrub depends on this.
9. **Uncaught callers.** `soundopeners`: K/lib.rs:336, K/tests.rs:151. K/video/quarry/quicklook.rs:257-262 (`play` arm: sound card) and :411. `midden_core` lib.rs:374 lists `nle`. scripts/oneface.registry:17-27 and oneface-check.py:328. type_registry_core stamp KAT: hash and n change too, not only 13 and :47 (`edl` row; `audio/opus` was declared by the Player alone).
10. **Stand-in is lost for films.** vplay.rs:172-300 `StandIn` / `decode_swap`: an AV1 stream the core calls Unsupported shows a labelled picture and returns at a later keyframe. The Stria film road counts an error. Stria's EDL road has a grey stand-in for a decoder that will not open.
11. **Click on the picture** is play/pause in the Player (player.rs `press_route`). `bar::hit` answers Nothing there.
12. **The `play` word.** `quarry::live::openers` is behind `quarry`; K/shell.rs:5992 `play` is behind `hda-tone`. `play stop` has no new meaning in the design. In Landing 1 `shell_verb` still exists in hda_play.rs; keep it until Landing 2.

## Dead blocks, checked

- 57-883: duplicated except the stand-in (10) and `fact_lines` (design moves it). The poster is a named loss.
- 884-1955: duplicated by `timeline_core::render` except the open colour (7).
- 2432-5657 pieces: read by name and in part, not line by line. The area filter and in-band colour are the design's own finds.

## What a person loses that the design does not list

Click on the picture; the stand-in; unstated AV1 colour; 1080p AV1 films; Bluetooth pause; the play/pause bezel's true state; the sound format line in Quick Look; `play stop`.

## Guarded files and una-abi

Deleting player.rs whole and the ramp.rs comment is enough. ramp.rs:53 also names player.rs in a comment; it can stay. una-abi needs nothing past the 64 lines at 1077e7560.

## Safety

Path reads and writes run as the caller on both arches (x86 `path_write_as`; aarch64 `sys_pathio`, behind `selfdiag`, which `stria` turns on). The kernel save ran as the kernel principal (export.rs:313), so this is stricter: an EDL the person may not write now refuses, and the face must say so.

## Not measured

Build results, image size, speed, and the 2432-5657 pieces line by line.
