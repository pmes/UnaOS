# Review of exec-benchowed, 6d56acec0..1b81dd48c

All of this is by reading, by sha, in UnaOS-rmbp. Nothing was built or run.

**Verdict: HOLD. 1b81dd48c may NOT go to the remote as it is.** One finding blocks it: B15, a new fault in audio_core that a small hostile
file can use to stop a program, or the kernel's player. It is a few lines to cure. With B15 cured, the rest may go; B16 to B21 can be
queued, B17 best cured with it because it is one line in arroyo.

## New findings

**B15. HIGH. A hostile DiscardPadding makes the Vorbis cure ask for any amount of memory, or panic.**
unaos/libs/media/audio_core/src/container.rs:334 and :339.
`due = starts[k+1] - starts[k] + last_discard` for the last packet. But the last entry of `starts` is `acc.saturating_sub(pad)` (in
`MkvTrack::new`), and `pad` is the file's own DiscardPadding, any positive i64 of nanoseconds (demux_core/src/mkv.rs:480-490, no bound).
- pad greater than the last packet's own time: `starts[k+1] < starts[k]`, so the u64 subtraction overflows. With overflow checks (every
  dev build and test) that is a panic. In a release build it wraps, and adding `last_discard` wraps it back to the right number.
- pad greater than the whole sound: the subtraction saturated to 0, so wrapping does not come back right. `due` is `pad - starts[k]`, a
  number the file chose. The packet decoded fewer frames, so `n < due`, and `c.resize(due, 0.0)` runs for every channel.
Scenario: a WebM of a few kilobytes with two Vorbis packets, the last in a BlockGroup with DiscardPadding of ten hours. At 44.1 kHz that is
1.6 thousand million samples, about 6 GB for each channel; the largest i64 asks for more than a petabyte. The allocation fails and the
program aborts. No damage to a packet is needed. It is reached:
- by playing the file to its last packet, in Stria on the host, in ring-3 Stria (`panic = "abort"`) and in the kernel's player
  (crates/kernel/src/video/vplay.rs:742 goes through the same door);
- by thumb_core's sound strip (strip.rs, `open` and `window`), which decodes such a short file to its end. So a folder that shows sound
  strips can be enough, without a person opening the file.
Before this delta the same file only had its tail cut (`n.saturating_sub(last_discard)`), so the fault is new here. The two new tests have no
DiscardPadding. Cure: keep the last packet's own time before the padding is taken off, and use that for `due` (it is then at most half
the larger block size). Add a test with pad = one packet + 1, and pad = i64::MAX.

**B16. LOW to MEDIUM. A stripped prefix is now copied once for every packet when the file is opened.**
container.rs:198 and :213. `try_packet_at` builds prefix + payload anew for each packet, and `MkvTrack::new` does that for all packets
before the first sound. I found no bound on the prefix (demux_core/src/mkv.rs:381).
Scenario: a 20 MB file with a 10 MB prefix and a million tiny blocks copies some 10^13 bytes at open; the player, or a strip, hangs with no
cancel. Memory stays at two packets. Before, Opus and Vorbis did not read the prefix at all. Cure: refuse a prefix over a small size.

**B17. MEDIUM. `./arroyo host-tests --skip NAME` runs almost nothing and exits 0.** unaos/arroyo:15311.
The second word is always the log folder. The usage line says `host-tests [logdir] [--skip name]`, so a person may leave the folder out. Then
`--skip` becomes the folder and NAME becomes libtest's filter: only tests whose name holds NAME run.
Scenario: `./arroyo host-tests --skip public_api` prints a small `passed=`, a huge `not_run=`, `failed=0`, exit 0. A lane that reads the exit
status sees green. Cure: take $2 as the folder only when it does not begin with `-`.

**B18. LOW. A crate whose run shows no test binary is counted as 0/0/0 and not named.** unaos/scripts/test-count.py:178 (in `run_all`).
If cargo ends with 0 and no `Running` line is seen, it is taken for a crate with no tests. With `CARGO_TERM_COLOR=always` or
`CARGO_TERM_QUIET=true` in the environment no such line matches, so every green crate counts as nothing.
Scenario: a lane with colour on prints `passed=0 not_run=0 failed=0 crates=137`, exit 0. A red crate is still NO COUNT, so no failure is hidden.
Cure: set `CARGO_TERM_COLOR=never` and quiet off in `env`, and name the crates that have no test target.

**B19. MEDIUM. Some NOT RUN lines can hide a wrong result.** The reason says "missing", but what is asked is the code under test.
- tls_core/tests/m4_oracle.rs:351-352: any `TlsError::Transport` is "unreachable". If the host is reached and drops our handshake, the line
  reads `unreachable ()`, with an empty reason. Scenario: a malformed ClientHello makes all nine hosts reset; the test is NOT RUN, not failed.
  In the same test (:355) a chain that is REFUSED is only printed: nine refusals are a pass. The test asserts nothing about its hosts.
- unaos/builder/src/main.rs:2883 and :2905: "DejaVuSans.ttf not installed" and "no Noto face" are read from what `stage_fonts` returned. If
  `stage_fonts` breaks, its tests are NOT RUN on a machine that has the fonts.
- git_core/tests/http.rs:68, :155, :176: `serve` gives None for a server script that crashes too; the line says "python3 unavailable".
- text_host (line.rs `dejavu`, lib.rs, raster.rs:444), quartzite/src/text.rs:198 and aether's `face(..)` tests ask the resolver under test
  whether the font is there. aether engine_tests.rs:9457-9460 skips when mono and serif measure alike, which a broken `serif` also gives.
None is worse than before, when each was a silent or printed pass. Cure: ask the file system or the tool, not the code under test; in m4_oracle
skip only when `dial` fails.

**B20. LOW. In the kernel a read fault makes a short index look whole.** unaos/crates/kernel/src/fs/trash.rs:73-84.
`read_all` stops at the first error and returns what it has, and `read_file` gives that as the whole file. `trash` and `restore` then write
it back when a line has to go. Scenario: a FAT read error at 16 KB while a file is put back; the rewritten `.index` lacks every later line, so
those things stay in the Trash but their homes are forgotten. Also `forget` takes a `stat` that failed for "gone". Older than this delta; SR10588
names only the write. Cure: `read_file` answers with the fault, and the core does not write after one.

**B21. LOW. Records that say a little too much.**
- docs/dev/LAWS.md:477 quotes Peter with no R-id, and the words are not in RULINGS.md. LAWS's own head says his words live there and are cited
  by R-id. The entry names no seat, as its neighbours do.
- The same line says "in every crate" and names `./arroyo host-tests` as enforcer. The verb cannot see a test that returns without a word (the
  ledger row says so), and `check`'s GATE-HOSTTESTS still uses cargo's own count (queued as HOST-TESTS-LANE).
- test-count.py:135 says the kernel's tests "are the lanes of ./arroyo". crates/kernel/src/sched_spread.rs:98, :106, :115 are three `#[test]`s
  for which I found no runner.
- The verb has no time limit: a test that hangs holds it for ever. It never becomes a green result.

## 1. The test standard otherwise

B10: closed (tls_core m9_ct.rs, the clock is read after `pki()`). B11: closed for a death after the result, by exit status, signal or the guard's
102; the remaining limit (a binary that ends itself with 101 beside a named failure) is stated in SR10587.
B12: closed. B13: closed. B14: closed for the skips it named, except the TLS test above.
- Does not compile, crashes before its result, dies after it: NO COUNT, exit 2, by reading. Not hidden by `no_count`: exit is 2 whenever one is there.
- Doc tests: read as a binary of their own; a crash or a missing result is NO COUNT.
- Crates: 167 Cargo.toml files. No crate with a `#[test]` or a `test!` is missed, but for the kernel's three above. Not visited and without tests:
  handlers/{helm,junct,vug}, tools/orin-xhci-repro, crates/{bootloader,boot-info,xusb-fw}, all crates/user-*. una-abi is taken as a
  path member of the root workspace.
- Tests behind features that FEATURES does not turn on: midden_core/src/lib.rs, two tests (`installdemo`; `installdemo`+`login`+`uvc`). They
  are in no count, not even as not_run. Tests for macOS alone are the same on Linux.

## 2. The audio cures otherwise

`k` and `k + 1` are in bounds of `starts`. For any packet but the last, `due` is at most half the larger block size. The PCM sum is safe. A
well-formed file whose last padding is no longer than its last packet plays as before; one with a longer padding would panic in a dev build (B15).
Both tests fail on the old code by their own logic: bad_packet has the tail early and the stated length short; stripped_sound compares states, sound and
a seek with the unstripped file over both roads. Their two data files are in the tree.

## 3. Trash

One rule now, `trash_core::forget`, on both roads. Emptying keeps unparsed lines and lines of things that came meanwhile. I found no new road
to a wrong place. In Matrix a failed read writes nothing. Left: SR10588 (known) and B20.

## 4. Guarded crates

quartzite: lib.rs (a `#[cfg(test)]` module), text.rs:198 (inside `mod tests`), tests/surface_gtk.rs. Test code only. bandy and una-abi: no
change. player.rs, keymap.rs, xhci/mod.rs, video/text.rs: unchanged, over the whole branch too.

## 5. Every source change that is not test code

| file | behaviour |
|---|---|
| audio_core/src/container.rs:166-464 | changes (SR1581, SR1582, B15, B16) |
| trash_core/src/lib.rs:231-245, :472 | changes: emptying keeps unparsed lines; `forget` and `unread` are new |
| usage_core/src/trash.rs (`unread`, `kept`), src/window.rs (`after_empty`) | changes: the note tells of kept lines |
| handlers/matrix/src/bin.rs (`forget_what_is_gone`, `unread`), src/empty.rs (`write_file`, `clear`) | same effect, through the core; `unread` is new |
| kernel fs/trash.rs:209, :235; video/dock.rs `empty_trash_now`; video/quarry/ops.rs `do_empty_trash` | words only, when lines were kept |
| elf_core/src/lib.rs:20 | `forbid(unsafe_code)` holds outside tests only; the shipped build is the same |
| unaos/arroyo, scripts/test-count.py, libs/test_fetch.rs | tools of the tests |
| lib.rs of matrix, stria, amber_bytes, euclase, text_host, foreman, vein_ring3; builder/src/main.rs | `#[cfg(test)]` modules only |

All other source hunks are inside `#[cfg(test)]`; the rest are tests/ and docs.

## Not read

demux_core beyond the functions named; the Opus and Vorbis decoders beyond `decode`, `packet_blocksize` and the Opus packet source; whether the
kernel survives a failed allocation; the FAT and UnaFS writers; most test bodies outside the hunks; the 55 failing tests of host-tests.txt and
its numbers; whether any real muxer writes a padding longer than its last packet; whether Matrix asks for sound strips in every view.
