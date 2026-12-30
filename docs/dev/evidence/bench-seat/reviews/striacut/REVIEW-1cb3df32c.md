REVIEW: PASS WITH CONDITIONS

Review of exec-striacut 1cb3df32c against 7c346bc34. Deleted text read at e8741599a.
Read by sha only. Nothing was built or run. K/ = unaos/crates/kernel/src, S/ = unaos/crates/user-stria/src.

What was read whole or nearly: S/main.rs, media.rs (to the codec match), edl/play.rs, export.rs, face/{keys,mod,save,transport}.rs, sys.rs file calls, reader.rs, K/video/mediakeys.rs, the diffs of mixer, appres, assoc, attrfacts, avctp, quarry, and the three evidence files.
What was read by name or in part: vplay.rs 1926-5657 (the editor's face), S/face/{band,drag,help,meters,notes,scan}.rs, S/edl/source.rs past the open, export.rs's encoder half, hda_play.rs's kept half. A behaviour lost inside those can have been missed.

## Faults and conditions, worst first

F1. A crafted film can exhaust the KERNEL heap from Quick Look.
  K/fs/attrfacts.rs:193-195 `media_facts` calls `Demuxer::open_indexed_at` with default options. A file with no usable index falls back to the whole open (demux_core lib.rs:818-819). That expands the table up to TABLE_MAX, 1 GiB (lib.rs:1018). The kernel heap is 256 MiB on one configuration and 48 MiB on the other (allocator.rs:40, :42).
  A small fragmented MP4 whose `trun` states a large count and no per-sample fields reaches it.
  Stria has a guard for this shape (S/reader.rs:234 `table_cap`). The kernel road has none. The old poster had the same table risk but stood behind a 96 MiB file cap, ran on x86 only, and on its own task.
  It now runs inside `render_into` (quicklook.rs:260), on the desktop pass, with file reads. The old code said "never this pass" and used the `vposter` job with a 256 KiB stack. The render path's stack is 32 KiB (arch/x86_64/sched.rs:166). I did not measure the demuxer's frames.
  Fix: show only stored attributes and head facts in ring 0, or refuse when there is no index. Do not fall back to a whole open.

F2. On FAT a power cut in the middle of a save loses the edit.
  S/face/save.rs:63 `over` truncates the file and writes it over. `<name>.new` then holds the whole edit.
  `read` (save.rs:84) takes `.new` only when the file is MISSING. After a cut the file exists, empty or partial, so the partial one is opened. The next save overwrites `.new`, the only whole copy.
  A write that fails with an error while the program lives is handled: the old text is written back.
  Fix: when `<name>.new` stands beside a file, offer or prefer it if the file does not parse or is shorter.

F3. The face leg probably cannot run on a UnaFS image either.
  S/face/selftest.rs:26 tries `/home/STRIAFACE` and `/STRIAFACE`. A create is judged by the PARENT's access rule (x86 syscall.rs, the UNAMETAL2 note). A person owns `/home/<name>`, not `/home` or `/`. The file's comment says "in the person's home"; it is not.
  Fix: use `/home/<user>/STRIAFACE`. Otherwise QUEUE STRIAFACELANE's "lane with a UnaFS home" may answer -13 again.

F4. 1080p VP9 films are refused by a narrow sum.
  media.rs:50 counts 30 bytes a pixel. 1920x1080 is 60,750 KiB. The fixed part is about 1,322 KiB (1,922 less 600 in the evidence). The sum is about 62,070 KiB against `room_kib=61503`.
  AV1 (28) is about 58,020 KiB and H.264 (26) less, so those fit. The kernel had no VP9 decoder, so this is not a loss against it. It is my condition 3 not fully met.

F5. On x86 a film opened from Quarry first opens the staged sample.
  openers.rs:127-128 launches with no argument and sends the path as a notice after. S/main.rs:1265 `first_path` then finds no argument and opens /system/test-f/TEST.WEBM, with a sound stream, before the loop reads the notice. Opening Stria from the dock plays the test film.
  The spawn on x86 `wc` already takes `[path, file]` (live.rs `launch`). Pass it, as aarch64 does, and show the "Open a video" words when no file is named outside the self-test.

F6. `play stop` and the bezel follow the sound stream only.
  mediakeys.rs:137: a silent film answers "nothing is playing" and goes on. On aarch64 `stream_live` is always false, so `play stop` never stops anything there.

F7. The next picture is drawn into the live surface before it is due.
  main.rs:853 `pull_video` decodes ahead through `win.dst()`. The builder's own comment allows a composite in between. While paused after a still, the following picture is drawn too. Any recomposite then shows the next picture, or half of it, early. One picture, cosmetic.

F8. Two rules name the media program.
  `pick` uses the first registrant of video/mp4; `note_stream` uses STRIA_PATH. `stria_first` is gone from assoc.rs, so a system-volume program that declares video/mp4 and was sighted earlier comes first for opening films and for the keys, and the play state then reads false. Only programs on the root volume count (`is_foreign`).

F9. Save uses fixed names. save.rs:41 removes `<name>.old` without looking. A person's own `cut.edl.old` is deleted. After a cut-off save on UnaFS, Quarry shows only `cut.edl.new` and `cut.edl.old`; nothing opens the edit by its name.

## 1. Is it out

Yes, for the player and the editor. vplay.rs, player.rs, export.rs, soundopeners.rs, res/player, res/play, the `videoplayer` feature and its six dependencies (av1, vp8, timeline, yuv, h264enc, h264) are gone. No `use` of them is left in K/.
What still names or links media:

| where | what | kernel's own? |
|---|---|---|
| mixer.rs:44 | audio_core `resample::Sinc` | yes, the driver's rate converter |
| mixer.rs:1090, Cargo.toml:4005 | `timeline_core` in comments only | yes; the Cargo comment is stale |
| filetype.rs:81-135, 406-470 | demux_core / audio_core type sniffing | yes |
| attrfacts.rs:102, 112 | facts from a file's head | yes, shared cores |
| attrfacts.rs:145-205 | NEW: a full demuxer open in ring 0 | no: see F1; the queue has STRIACUT-FACTS |
| appres.rs:744-751 | STRIA_PATH, signature, app.res read at compile time | acceptable: a default-program row |
| mediakeys.rs | keys to the program | yes |
| striaapp.rs, dock pin | test fixture, dock row | yes |
| hda_stream.rs:2-3 | "the kernel player stands in for Stria" | stale words |

The wall: oneface.baseline lost its ten vplay.rs / export.rs lines and the registry its player rows. Any finding keyed to vplay.rs, player.rs or export.rs has no file left. I found no `stria.item` name in the tree at this sha, so I did not reproduce the count of 38. Do a run of the wall for that.

## 2. Was anything thrown away

The core of it moved: scaler (`distinct`, `sampled`, area filter), open colour, mid-stream AV1 colour, stand-in and return at a keyframe, image sequences, shuttle, scrub, help, meters, thumbnails, notes, the bar's drags, the export over export_core with more words than the kernel had. The gain ramp, source alignment and per-track mixing have a twin in timeline_core's render.

In the deleted text and not in the twin:

| kernel had | Stria |
|---|---|
| decode ahead: 3 pictures, on another core (vplay.rs QUEUE, job_cpu) | one thread, one picture ahead; NOT listed as such (only `vid queue` is) |
| file name in the window title, `NLE - <stem>` for an edit, and in the window | no title call; a FILM shows its name nowhere; NOT listed |
| codec, rate, channels line for a film; icon; state word; "opening..." ; remaining time | only a sound file shows a line; the bar shows time / length; NOT listed |
| bezel on F7 and F9 too (player.rs `media`) | F8 only; NOT listed |
| Quick Look: fps, and a film's SOUND codec | neither; the sound codec is NOT listed |
| `nle export <edl> <out.mp4 or .mkv>`: one file the person names | a folder, `<stem>-export` by default (export.rs:184); default sound word is `wav` (words.rs:267), not sound in the movie; NOT listed |
| film with no decoder: labelled test picture | words, and the sound alone; a refusal if there is no sound; NOT listed |
| `utp1` test reels | "no-decoder"; test only |
| `play` on an image with no desktop | "no desktop to open a file in"; NOT listed |
| decoder stall watch, MP3GUARD, DECJOB, PLAYCODEC verdict lines | gone with the task they watched; the sound leg covers opening, decoding and a middle seek |
| WAV refusals by name (tag, bits, channels, rate) | "Not a format Stria plays" |

The builder's list, one by one:

| loss | did the kernel do it | to keep it |
|---|---|---|
| Quick Look picture | yes, x86 with the video knob | a ring-3 poster over thumb_core `poster::rule`; never in ring 0 |
| frame rate in facts | yes | store it as an attribute |
| 1080p AV1 edit | yes, no 64 MiB window there | larger program window or smaller decoder state |
| silent film, bezel | yes | the program's own word that it plays |
| silent film, Bluetooth | NO: it read `hda::play::busy`, so a silent film was "stopped" there too | the same word |
| F8 types a space | no, it always toggled | an event of its own (una-abi, by permission) |
| tags after a save | NO: `write_file` used `put_file`, which unlinks and creates | copy the rows, or replace that keeps the object |
| "adopt" | shown by its policy | a word on the band |
| slider | it set the system volume, with amp read back | a master-volume call, or say "Stria's volume" |
| `vid queue` | a debug verb | the verb no; the decode-ahead yes |

## 3. The 14 conditions

1 met: assoc.rs:433, appres.rs:728, :757-771. On x86 `wc` the sighting runs in the owed read, and the declared fallback covers the time before.
2 met on UnaFS; F2 on FAT.
3 met for the heap copies; VP9 at 1080p, F4.
4 met in Stria (reader.rs:234); not in the kernel's new open, F1.
5 met: live.rs:3144, latch only in the HID path.
6 met for a film with sound.
7 met: main.rs `Win::open`.
8 met: media.rs:317, fallible `try_fill_colour`; AV1 bilinear.
9 met: play.rs:492 `draw_still`, main.rs `still`.
10 met for each caller I named; hda_stream.rs words are stale.
11 met: media.rs `decode`.
12 met: main.rs:1420.
13 met: `play_verb`; F6 for silent films.
14 met: save.rs `words`, shown on the band.

## 4. Roads

Save on UnaFS: each step that answers an error leaves the old file or puts it back. The one bad end (`kept: false`) is said, with the name of the file that holds the edit. Between the two renames a power cut leaves the name missing and both copies present; `read` finds `.new`.
Files are opened and written as the person: x86 `path_write_as(.., who)`; no installer grant is asked for by this road. aarch64 needs `selfdiag`; the three image lines I checked have it. The staging rule also stages Stria for `desktop_firmware` alone (arroyo:10978, :13061); without `selfdiag` it would not read or save by path.
A crafted Matroska file: it ends only Stria (EXIT_OOM, the panic handler, one program's heap). An edit open there is saved at each change, so little is lost. The crafted-file risk to the machine is F1.
Impersonation: an owner is matched on the path its launcher armed, so /home/x/STRIA.ELF does not match. The name is used only when no path is armed (mediakeys.rs:44). A program started by a relative name leaves the path empty, and one called STRIA.ELF would then match. It could receive Space, Home and End from the media keys. It gains nothing secret. Drop the name fallback.
Bluetooth buttons only latch; the pass delivers.

## 5. The runs

No run and no log line names the tip. The last run is at a2840942f. The tip renames two types. The builder's user-stria logs carry the tip's minute, so a check is likely; the ledger row does not list the commit.
The face leg (keys, drags, save, export) has never run. No aarch64 image was built. So the editor half of this move rests on reading.

Pace. From the code I read it as host load plus one thread, not the larger window:
- Only 11-12 of 82 pictures were converted. Dropped ones are decoded and not drawn. The total is about 82 x 30 = 2,460 ms. Twelve conversions, even at 40 ms each, are 480 ms of it.
- The conversion did not grow with the window. `sampled` converts each distinct source pixel once: at most 320x240 = 76,800, against 288x216 = 62,208 before. Only the gather and the copy grew, to 683x512.
- Sound cost, which this job did not touch, went from 5 to 9-11 ms.
- The same collapse is in the older evidence at the small window: runs-cut1.txt has 12/82 and 11/82 at 57-62 ms.
- Picture plus sound is 39-46 ms against 33. Above the budget the film falls to one picture per STALE_MS.
This is arithmetic on three loaded runs, not a measurement. `film_pic_ms` mixes reading, decoding and drawing, so the runs cannot settle it.
Fix before a quiet run: print read, decode and draw apart; add STRIALATEJUMP or decode-ahead, since the kernel had it; count the time in present, which is in neither number.

The read fault. QUEUE STRIAREADEIO says Stria takes one -EIO as final. The code does not: `stat` and `read_chunk` each ask up to eight more times. Code -5 is either nine refusals or ONE zero-length read, which reader.rs `fill` turns into -EIO with no retry. Give the zero read its own code before chasing the disk.
