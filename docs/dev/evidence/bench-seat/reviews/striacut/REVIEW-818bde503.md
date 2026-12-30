REVIEW: PASS WITH CONDITIONS

# STRIACUT round 2: 1cb3df32c..818bde503

Read by sha (`git show`, `git diff`, `git grep`) and the builder's run extracts. Nothing built or run.
K = unaos/crates/kernel/src, S = unaos/crates/user-stria/src, D = unaos/libs/media/demux_core/src.

Fit to land: yes. The one serious item (G1) is older than this branch: base 7c346bc34 had the same parse with no guard at all. The branch narrows it and does not close it, so the text that calls it closed must change.

## Findings, worst first

**G1. The 1 GiB table ask is not gone. K/fs/attrfacts.rs:94-99, :113-114.**
Quick Look no longer opens media in ring 0; that half is done. `refresh_in` (:236) still runs `demux_core::facts::facts_of` on any film or MP4 sound of at most 4 MiB. `states_too_much` misses these shapes (3 is harmless):
1. It asks for `ftyp` at byte 4 (:97). `demux_core::probe` (D/lib.rs:319) also takes a file that begins with `moov`, `styp`, `mdat`, `free`, `skip`, `wide` or `moof`. Such a file is not counted at all.
2. It reads the count at a fixed place after the tag (`trun`+8, `stsz`+12, :96-97). A box may carry a 64-bit size (D/mp4.rs `box_head`, size 1: 16-byte header). Then the count is 8 bytes further on, and the guard reads other bytes.
3. The kind is found by its four letters anywhere, so an `stz2` is not counted. That one is backed by bytes for its 4 and 8 bit fields, so it is small.
4. Matroska laces: the builder names this one (KFACTSCAP). 256 empty frames cost about 7 bytes, so 4 MiB states more than the core's cap of 19,173,961 samples.
In 1, 2 and 4 the sample table grows until `TABLE_MAX`, 1 GiB, in a kernel heap of 256 MiB (x86) or 48 MiB (others).
The road is wider than the queue row says. KFACTSCAP says "a program HANDS it". In fact Quarry queues every file of a newly opened folder (K/video/quarry/attrcols.rs `begin`, `st.pending.push_back`, no column needed) and every opened file (openers.rs:66), and parses them in its service pass (attrcols.rs:264). Opening a folder that holds the file is enough, on a volume with attributes.
Cure: do not demux in `refresh_in`; or refuse when the file is not a plain `ftyp` MP4 with 32-bit boxes, and refuse Matroska, until the core's cap lands. Walking the boxes with `mp4::boxes` instead of searching for letters would cure 1 and 2.

**G2. The desktop pass may wait 2 s for the helper to die. K/video/quarry/poster.rs:103-109 (`end`), called from `with`, `reap`.**
`bg_kill` waits for the kill to land: `KILL_CONFIRM_MS` 2000 (arch/x86_64/syscall.rs:16759), `KILL_CONFIRM_SECS` 2 (aarch64:13154). `with` runs inside `render_into`, under Quick Look's PANEL lock and the poster's STATE lock, on the render pass. An arrow to the next film while the helper is in a long disk call can hold the desktop that long. The usual wait is one preemption. The kill should be asked for here and confirmed on later passes.

**G3. The last answer outlives its person. poster.rs:64 (`done`), `with`.**
The key is path, size and mtime. It has no person in it and nothing clears it at Log Out. The next person who looks at the same path sees the picture made with the first person's rights. Quick Look's pictures of still images are read by the kernel, so this is no worse than its neighbour (facet.rs `decode_file`), but the new road is meant to read as the person. Clear it when `session_epoch` moves.

**G4. A bare Ogg's length is lost in Quick Look too. quicklook.rs:290.**
The stored facts are used only when the helper sent no lines. For an Ogg it sends the codec line and no length (S/poster.rs `sound_lines`), so the stored length, which the kernel does hold (`audio_core::facts_of` reads the tail), is dropped. Add the stored length when the helper's lines have none. The same attribute, read by S, would also give the player its length: the kernel Player did exactly that (e8741599a player.rs:191-215, `attr_facts`).

**G5. The writer is known by slot, not by slot and generation. poster.rs:225-236.**
If the helper ends without a record and its slot is given to another program before the next service pass, that program may write a record. It could only draw a false picture in one Quick Look panel. Small; add the generation or let `take_write` ask that the pid still runs.

**G6. With two Strias the keys do not go back. mediakeys.rs:55-67.**
The last to publish has them. Each state change publishes, so a background film that ends takes the keys from the one in front. When the owner closes, `OWNER` is 0 although the other still plays: no keys, and a headset is told nothing plays, until that one changes state. Two Strias need a deliberate second launch, so this can wait.

**G7. `runs` can miss a late arm. mediakeys.rs:50.**
It reads the path the launcher armed after the spawn. If the program published first, the publish is dropped and is not repeated until the state changes (S/playback.rs `told`). `bus_route` falls back to the early record for this reason. A window and an open file come before the first publish, so it is unlikely; F7 and F8 were delivered in x86-native2.txt.

**G8. A full menu table takes the keys away. appmenu.rs:41, :66.**
64 distinct trees a boot for all programs. A program can use them up with trees of its own; then Stria's first publish is refused with -EAGAIN, asked again four times a second with a serial line each, and there are no media keys. The limit was there before; the keys now depend on it. The LEAKED table itself is a good cure for Play / Pause.

**G9. FAT recovery leaves one hole. S/face/save.rs:47-53.**
The damaged file is known when it is missing, a beginning of the new text, not UTF-8, or has a zero byte. A cut that leaves old text of another shape (the directory entry new, the clusters old) is none of these. Then the damaged file opens and the next save writes over `.stria-new`. A marked file beside that differs from the file could be kept under another name, or the person asked.

## The eleven conditions as built

| # | State | Where |
|---|---|---|
| 1 | Half met: Quick Look opens no media in ring 0 (attrfacts.rs `media_lines`, quicklook.rs:281-305). The index road stays open, G1 | attrfacts.rs:94, :113 |
| 2 | Met but for G9; not run | save.rs:39-62, :102, :134-157, :160 |
| 3 | Met: `SYS_WHOAMI`'s home, then the root; ran, `face=11/11 save=ok export=ok` | face/selftest.rs `dirs` |
| 4 | Met on x86 with `wc` and aarch64; x86 without `wc` keeps the notice | openers.rs `open`, `launch_with` |
| 5 | Met: VP9 counted as its core allocates, 58.5 MiB at 1080p. The tenth picture is named and not counted | media.rs `state` |
| 6 | Met: the name fallback is gone, the path alone decides | mediakeys.rs:50 |
| 7 | Met on both arches by the menu's row, silent films too | mediakeys.rs:70, `play_verb` |
| 8 | Met for the keys: one rule, the path, last publisher | mediakeys.rs:55 |
| 9 | Met: see "losses" | ahead.rs, bar.rs:119, export.rs `movie`, shell.rs `play_plain` |
| 10 | Met: read, decode, draw, show apart; decode-ahead and late jump | ahead.rs `step`, `jump`; main.rs end line |
| 11 | Met: `SHORT` = `no-bytes`, asked again 2 s; queue row corrected | sys.rs `read_inside`, reader.rs `fill` |

My older F9 (a person's own `.old` deleted) is cured by the names `.stria-new` / `.stria-old`.

## (a) The poster road

- Person: the kernel's spawn stamps the session's user (x86 `slot_user_stamp`, syscall.rs:17003; aarch64's `bg` body, principal kept). The file is read by the helper's own syscalls, so a file the person may not read answers "Could not read it". With no session it is `anon`.
- Time: 250 ms settle, 10 s run, then killed. It goes on being watched when Quarry closes: the service pass runs always.
- Memory: the helper has the program window (64 MiB) and Stria's own admission (S/poster.rs `look`). The kernel holds the program's image, charged, 1 MiB read a pass, 30 s; and one record, at most 16 + 1024 + the picture, reserved before the spawn.
- Where the picture goes: a kernel buffer. `/dev/quicklook/poster` is no file; only the write call knows it. No program can read it back. Another writer gets -EACCES.
- A crafted file: the record's sizes are checked against its length (`record`), lines are cut to six, `picture` clips. An endless or failing decode ends the helper only. The helper has all the person's rights, as the player has: it is no sandbox.
- Can a program have the kernel run it on a file the asker may not read: no road found. Only Quarry's panels ask (`live` true at three calls). A program that starts `STRIA.ELF poster …` itself runs as itself and its write is refused.

## (c) Keys and the playing state

- Claim to be the media program: no. The path comes from the launcher, `/apps/STRIA.ELF` on the system volume; a name or argv does not count, and the ids in a stranger's menu are ignored.
- Lie: only Stria itself could. A stranger cannot hold the keys or the Bluetooth state.
- Take Stria's keys: no; the pick goes to the recorded owner's ring.
- Two Strias: acceptable for landing, G6 after.

## (d) The system volume

`BUS_VERB_PREF_SET` on `system.audio.volume` and `system.audio.mute`. Yes, any program may set it to full, with no word to the person: `prefs_core/src/cap.rs` lets even an unnamed caller write the rows marked for programs, and both keys are in that list. That is the tree's design before this branch; S/volume.rs uses the door and widens nothing. The kernel Player's slider was the system's too. Whether any program should be able to is the owner's question.
Two small faults: a busy answer at `Volume::open` makes the slider the program's own for the whole run (volume.rs `open`); a failed read in `pass` drops the change it was told of (`CHANGED` is already cleared).

## (e) SINKALL

- c56c8bcfe is a cure by reading, not only a guess. `start_off_pump` lets a caller off the pump go on (`singleton_is_current` false) while the pump posts the `hda-start` task, and both could call `start` for one pending stream. The flag plus the second look at handle and state under it closes that: the state is set to armed before the flag is cleared. The loser returns and the next tick looks again.
- fb15e882d does not loosen the bar: a source that is not heard within 3 s still fails, and the slider's limit is unchanged. It narrows what is measured: a level set while the stream comes up is no longer timed. The run before it read 30 ms there. That is a real wait for a person who moves the slider as a sound begins. Keep it as a queue row.

## (f) Losses that remain

| Loss | Did the kernel have it |
|---|---|
| An edit of 1080p AV1 | Yes: 256 MiB heap on x86, no 64 MiB window |
| The file's name in the title bar | Yes: e8741599a player.rs:283, `Player - <file>` / `NLE - <stem>` |
| Decode-ahead for 1080p VP9 | Yes: three pictures for every film |
| A bare Ogg's length | Yes, from the attribute, player.rs:191-215. Curable now, G4 |
| `stria export` at the x86 prompt | Yes: `nle export <edl> <out>` worked on any root |

Not listed by the builder:
- The Ogg length in Quick Look (G4).
- The F7 / F9 bezel, on my earlier list, is back (`service`, `arm_transport`).
- `play` without a desktop kills the Stria before it even when the new file does not exist: `play_plain` ends the old job before it looks at the path (shell.rs:9099, `bg_kill_cmd` before `stat`). `play` of a wrong name stops the music.
- The export's `--qp --gop --bframes --crf --aac --preset` against export_core's words: not compared.

## The runs

- x86-native6.txt: tree fb15e882d, load 22, `end -> PASS`, 57/82 shown, `SINKALL -> PASS`. The code after it differs only by a type's name (ahead.rs).
- Decode 17 to 18 ms and draw 21 to 24 ms a picture on another core; 57 to 69 of 82 shown over three plays. That fits what I said of the pace: host load on one thread. The window was not the cause.
- Not run: FAT recovery, the late jump, the stand-in, `edl adopt`, `play` without a desktop, a headset, every aarch64 image (Orin not compiled).

## Limits

Reading only. main.rs, edl/play.rs and bar.rs were read in part. No run looked at a crafted file; G1 is from the code.
