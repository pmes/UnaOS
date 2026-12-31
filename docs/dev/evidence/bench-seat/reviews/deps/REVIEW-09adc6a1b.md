# Review: exec-deps at 09adc6a1b (base 227eb2e6a, earlier review b7a57f826)

Everything here is READ from git by sha. No build, test, gate or network request was run. Line numbers are at 09adc6a1b.
Where a number comes from the author's runs, it says so.

## Plain answers

- **Is the gate's verdict honest now: yes.** Red on one row, and that row is true. Two limits: some reference programs have no row (M1), and a pin label is still a typed statement (M2).
- **Merge into the boot tree before a first install on real hardware: no, better after.** No defect was found that would break an install. But the branch changes the compiler, the bootloader's UEFI crate, the serial crate and the console font together, none of them has run on a real machine, and none is needed for the install.
- **The one red row: merge with it standing; do not hold for a re-ask program.** It is about where test answers came from, nothing in it boots, the reason is true and QUEUE.md:816 owns it. Holding keeps every other update out for a test tool. Condition: it goes green only when the answers are asked again, never by editing the label.

## Findings

### HIGH
None found.

### MEDIUM

**M1. Reference programs without a row.** `tools/deps-audit/outside.toml:23` says a pin includes "a program whose ANSWERS a test compares with". These fit and are not in the table:
- onnxruntime 1.30.0, HF tokenizers 0.23.2 and candle 0.11: `unaos/libs/ml/infer_core/tests/oracle.rs:6-13`, recorded by `kat/record.py`. The infer_core row (outside.toml:530) covers only the model and UCD files.
- libvorbis and libogg: `unaos/libs/media/audio_core/oracle/gen-vorbis.sh:2-7`. No version is written at all. The comparison is an optional aid (`tests/lossy_oracle.rs:128`).

I cannot say whether they are behind (no network). The gate cannot either, and does not say so.
Cure: add the rows; write the libvorbis version into the script.

**M2. A typed pin can be green without the work.** `question()` (`tools/deps-audit/outside.py:67-69`) does not cover `pinned` or `at`. For `head` rows, `ask()` (`outside.py:256-271`) checks the commit in `at` against `pinned` only when the newest commit differs from `pinned`. So typing the newest date and commit into `pinned` and leaving the old commit in `at` stays green, even after a refresh. For version rows, `at` is often a comment ("the same in FFmpeg 9.1"): the gate proves that the label is the newest, not that the comparison was done again. I found no row where this has happened.
Cure: in `ask()`, always resolve the commit in `at` and compare it; offline, require the commit in `pinned` to be a prefix of the one in `at`, or the reverse.

**M3. Runs are claimed without their output.** `docs/dev/evidence/deps/` holds only CONSOLE-FONT.txt, PINS.md, one picture, hint-2.15.0.txt and test262-2026-12-30.txt. There is no output for:
- "the same 11 at 227eb2e6a". QUEUE.md:817 describes the 11, but four are only "`background_*`", and there is no list for either sha.
- 3804 passed, 11 failed; `30 run 26 green`; `MBENCH FAIL 34/34, 5 forbidden`; the ARM run.

The PREEMPTOFF explanation (QUEUE.md:820) is marked "Read from the code". It is plausible, not proven.
Cure: commit the failing-test lists at both shas and the tails of the gate, x86 and ARM logs.

**M4. The boot path has run in QEMU only.** nightly-2026-12-30 compiles everything; uefi 0.41 to 0.42; uart_16550 0.9 to 0.10; noto-sans-mono-bitmap 0.3.2 to 0.4.0 with a real change in `video/font.rs`. The ledger rows I read say "open — not on metal".
Cure: after the first install, boot this tree's media on the laptop without installing, then merge.

**M5. Two new steps on each build host, easy to miss.** A media build no longer fetches fonts (SR10828). Without `./arroyo fonts-fetch` run once, media are made with one yellow line and no Arabic, Hebrew, Devanagari, Thai or CJK faces. `tools/trust-bundle` must also run once for the new roots (SR10837).
Cure: put both in PLAYBOOK.md's media steps, or make a missing face red for install media.

### LOW

- **L1. kernelwall is further over.** font_core's ceiling is unchanged at 975995 (`unaos/scripts/kernelwall.registry:21`, `kernelwall.seed:23`); SR10836 gives the size as 1,132,290, about 35 KB more than the earlier review's figure. No ceiling was raised; unafs's was lowered by 3 (registry:41). "Red as before" is true of the colour, not the size. Cure: say the growth in the commit or queue row.
- **L2. The hinting floor does not hold the result.** `font_core/tests/hint_oracle.rs:320` still passes at 99 %; the result is 99.87 %. Cure: fail above 582 differing glyphs on the full run.
- **L3. html_core allow-list went from 3 to 12 named vectors** (`tests/m3_oracle.rs`), and that comparison runs with processing instructions on while the product has them off. QUEUE.md:815 owns the default. Cure: also run it in the product's setting.
- **L4. test262 scope exclusion added:** `regexp-buffer-boundaries` (`js_core/tests/t262/meta.rs:86`). Commit 3d6adae3c says so; the queue row does not. Cure: name it in TEST262NEW24.
- **L5. Outside holds have no end version.** Crate holds stop at 0.10.0 (`pins.toml`, `until`); the five outside holds stay held whatever comes out next. Cure: add `until` there too.
- **L6. The OpenSSL oracle is pinned by tag only** (`tls_core/tests/oracle/build_openssl35.sh`), then built and run. Manual tool. Cure: check the commit id.
- **L7. Only direct crates are audited** by `run.py`; transitive ones are not. Cure: say so in DEPS.md.
- **L8. Stale text:** `run.py:8-12` says the answers are saved in outside.toml; it is outside.json.
- **L9. `check_crates.py`** (repo root, older than this branch) fetches with the User-Agent `UnaOS/1.0`, which names the project. Cure: delete it; `run.py` replaces it.
- **L10. The checksum on outside.json and crates.json is a plain SHA-256.** It catches a slip, not a person who recomputes it. Acceptable if described that way.

## 1. The gate

- "Latest" is in `outside.json`, per row, with the day asked. Only `--refresh` writes it. A `latest` typed in outside.toml is ignored (`outside.py:72-82`).
- By reading, these are red: a hand edit without a new checksum, a missing answer, an answer to another question, one older than 30 days, a silent upstream. The self-test has a cell for each (`run.py:636-670`).
- Can hand text make it green? Yes, by M2 or by recomputing the checksum. Not by accident.
- Held crates: cxx-qt, cxx-qt-lib, cxx-qt-build 0.9.1 against 0.10.0, for want of a Qt 6 SDK.
- Held outside: busybox 1.38.0 and tinycc 0.9.28rc (ahead of the newest stable); Raspberry Pi firmware, b43 5.100.138 and NVIDIA 325.15 (want a machine or the owner's files). Each has a reason, a condition and a date, and the reasons read true.
- The red row (`outside.toml:943-951`, Chromium 158.0.8127.36) is true.
- Else behind: nothing in PINS.md or DEPS.md. Outside the tables: M1.

## 2. Earlier cures

| Cure asked at b7a57f826 | State | Where |
|---|---|---|
| Rows for Chromium, OpenJPEG, FFmpeg, ImageMagick, libtiff, dcraw, Mesa | CURED | f72bf636c, d787c4e23, d6c043097; other programs missing, M1 |
| Pins that went back in time (AV1 tables, argon2; BLAKE2 too) | CURED | 685ed7afc |
| `latest` and date written per row by the refresh | CURED | outside.json; remaining gap M2 |
| A crate ahead of stable needs a pin | CURED | run.py:~411-417 and self-test |
| CFF hinter labelled 2.15.0 but not ported | CURED | 72fcbf2d0; differences stated in hint/mod.rs:4-11 |
| Hinting difference recorded as a fault | CURED | QUEUE.md:818; floor not raised, L2 |
| 24 test262 failures listed by cause | CURED as a record | QUEUE.md:819; the failures are open |
| `input.switch` reflected | CURED | reflect_table.rs, gen_reflect_table.py |
| MT7925 RAM row and digests; Pi firmware SHA-256 at every use | CURED | outside.toml:197; arroyo ~12042, 13439 |
| NVIDIA and b43 asked; wrong source labels fixed | CURED | outside.toml:207, 221; aac_kat, encodings, fontTools rows |
| PREEMPTOFF explained | PARTLY | QUEUE.md:820, from the code only |
| vug's epoxy loading | PARTLY | handlers/vug/src/renderer.rs:89; run off-screen only |
| `text.rs` comment | CURED | one word, 2d6afed7d |
| font_core over its kernelwall ceiling | NOT CURED | larger than before, L1 |

## 3. Ports and expected values

**CFF hinter:** reads as faithful to the change the author describes: blue values keep their 16.16 fraction (`cff.rs` `dict_fixed`, `delta_array`; `cff_hint.rs` `blues_init` no longer rescales). I had no FreeType source to compare with. The new test's numbers are worked by hand. The FreeType comparison covers two CFF faces, Loma and Loma-Bold, 0 differing.

**The 0.13 %** (582 of 449,493) is recorded as an open fault with a row, faces and glyph list. None is in a shipped face.

**Expected values that changed:**

| Place | Source of the new value |
|---|---|
| css_core, html_core, pixel_core, forms, script and cssom answers | Chromium 159; most changes are labels, three system colours, a table border colour and `border-image` text |
| css_core `tests/common/style.rs:47` (the test's own style sheet) | edited to follow Chromium 159 |
| font_core `hint_kat.tsv` | FreeType 2.15.0 |
| font_core `shipped_same.rs` hashes | **our own output**; supported by the FreeType comparison, not independent |
| Opus streams and answers | libopus 1.6.1 |
| HE-AAC references | FFmpeg 9.1; floors unchanged |
| hevc_core digests, all previously unpinned | the ITU files; the decoded-picture MD5s shown are unchanged |
| Unicode, IDNA, test262, html5lib, WPT | upstream files; test262 floors unchanged |
| http_core `host_e2e.rs` length 229610 to 252360 | the new pinned file |

I saw no new `#[ignore]` and no lowered floor. Loosenings: L3 and L4. A trimmed `0usize` in `unafs/tests/ls_visit.rs` only offsets a size change. h264_core fails 4 ITU files on their first run (SR10835), recorded as open.

## 4. Toolchain and lock files

- nightly-2026-12-30. 27 lock files became 25; the two deleted belonged to workspace members and were unread. Changed: root, unaos, user-aether, user-elessar, tools/orin-xhci-repro.
- All sources are crates.io. No git or `[patch]` source.
- Breaking bumps include wgpu/naga 30 to 31, harfrust 0.12 to 0.16, taffy 0.15 to 0.17, r-efi 6 to 7, resvg/usvg 0.48 to 0.51, rsa to 0.10.0 final, constant_time_eq 0.4 to 0.6, uefi 0.42, uart_16550 0.10.
- New proc macros: macro_rules_attribute-proc_macro, a second pastey, yoke-derive, zerofrom-derive. No new crate has a build script, C code or network code.
- `--locked`: the locks agree with the manifests as read; not run. Yanked status cannot be told offline.

## 5. Kernel

- Of the files named, only `video/text.rs` is touched, one word in a comment. player.rs, keymap.rs, una-abi, drivers/xhci/mod.rs, quartzite and bandy are not in the diff.
- Real kernel changes: `video/font.rs` and two version lines in Cargo.toml. `v3d.rs` and `selfbuild5.rs` change in comments only.
- Wall: red on font_core, no ceiling raised (L1).

## 6. Downloads

- **Hosts:** github.com, api.github.com, raw.githubusercontent.com, gitlab.com, gitlab.freedesktop.org, storage.googleapis.com, googlechromelabs.github.io, www.gstatic.com, www.itu.int, www.unicode.org, publicsuffix.org, static.rust-lang.org, index.crates.io, pypi.org, files.pythonhosted.org, registry.npmjs.org, chroma-onnx-models.s3.amazonaws.com, us. and download.nvidia.com, archive.ubuntu.com (http, SHA-512), repo.or.cz, git.musl-libc.org, busybox.net, dechifro.org, curl.se, valid.apple.com, ccadb.
- **Pinned:** SHA-256 or a commit id for what goes on media. Exceptions: the OpenSSL oracle (L6); Mesa, opus, FFmpeg and faad2 recipes by tag; Apple and CCADB lists in `tools/trust-bundle`, which are not pinned.
- **Executed:** the Rust toolchain; tcc, busybox, musl and (only when asked) LLVM for the self-build; an apt package behind the knob; the OpenSSL oracle by hand.
- **Identity:** no name, email or machine identity in any request I read. The refresh sends `deps-audit` and `git`. See L9.
- **Tests:** every test helper I found that calls curl or git names the `UNAOS_TEST_FETCH` switch. I matched the name in each file, not every path through it. Separately, the image builder fetches sample files with curl at build time with no switch (`unaos/builder/src/main.rs:339`, older than this branch).

## 7. Claims not borne out

- "The same 11 at 227eb2e6a", and the gate, MBENCH and ARM figures: no output in the tree (M3).
- "Red as before" for kernelwall hides growth (L1).
- The other claims I checked match the code and the evidence files.

## 8. What a person would see

| Change | Tested by |
|---|---|
| Console and window-frame letters about 7 % larger, baseline 2 rows lower at face 16 | pixels read from the crates; the QEMU shot does not show this font |
| Accented letters at small sizes | host tests, QEMU boots |
| Whole system built by a new compiler; UEFI 0.42; serial 0.10 | QEMU |
| Browser layout (taffy 0.17), three system colours, `border-image` | host tests only |
| Line and word breaking, IDNA, public suffixes at new data | host tests only |
| JavaScript dates: London in winter in en-US is "GMT+0" | host tests only |
| Opus decoding rewritten to libopus 1.6.1 | host tests only |
| 8 root certificates gone: some sites may stop opening | host tests only |

## Reviewer's note

The order was to write one file and nothing in /tmp. Before I noticed the slip I made three small helper files in the session scratchpad: `/tmp/claude-1000/s/234591516179/scratchpad/l.py`, `m.py` and `old.txt`. The two scripts ran (Python, reading git and `~/.cargo/registry` only). Nothing in any repository was changed.
