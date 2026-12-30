# REVIEW exec-deps 1fd4c65d0..1bbfa5704

By reading only. Nothing built, run or fetched. Lines are at 1bbfa5704.

## Verdict

- Merge into the boot tree: YES, after the runs at the end. The HIGH finding of the earlier review is cured. No HIGH finding in the delta.
- The line "outside pins, 0 failing" is NOT honest as it stands. Do not quote it until findings 1 to 4 are settled in the table.
  They are faults of the table, not of what boots.

## The earlier findings

| earlier | state | by reading |
|---|---|---|
| (a) LLVM starts by itself | cured | arroyo:4201 builds only on UNAOS_SELFBUILD5_LLD=1. All six callers (5018 launch, 6163 test, 10403 esp-x86, 10472 vm-image, 10522 fat-img, 10726 SSD leg) go 3955 -> 3965 -> 3974 -> 4117 -> 4201. No script in the tree sets the knob. zenbook (11163) and twoboot (15948, 15954) stub the step. |
| (a) words when LLD.LNX is absent | cured | 4205 "not asked for, the image is built without it"; 4203 names an older file that stays. The summary at 4121 lists it too. |
| (b) old LLD.LNX deleted first | cured | 4224-4227: stripped in the build directory, checked, copied to .new, then moved. Failure keeps the old one (4235-4236). An operator's UNAOS_LLD_LNX is now checked as well (4197). |
| (b) versioned build directory | cured | 4209 |
| (c) age of the table | cured | outside.py:71 (30 days), and `failed` not empty is red. Both halves: crates.json and outside.toml. A lower answer than the saved one counts as a failed refresh. |
| (d) gate offline | cured | `--check` reads crates.json, outside.toml, manifests and locks. The only callers of urlopen and ls-remote are under refresh. A crate with no saved answer is red (UNRESOLVED). |
| (d) what refresh sends | clean | User-Agent `deps-audit` and `git`, public addresses. The user's own git configuration still applies to ls-remote. |
| (e) fonts | cured | 10281, 10331, 10354, 10386; verb at 15929. |
| (e) other fetches | not changed | Image builds still fetch without a knob: musl, tinycc, busybox (by commit id), the 4377 rustc tarball (SHA-256, opt-out knob), the test-f samples (SHA-256), Pi firmware (tag only), and `rustup target add` at 4144. All older than this delta. |
| (f) busybox failure loud | cured | 4113 red line, names the older file, tried again because the stamp is written only after success (4005-4006). The build still exits 0. |

## Findings

### 1. MEDIUM. False green: FreeType
outside.toml:278. The row is called "FreeType source" and reads pinned 0.24.0, latest 0.24.0, current. Those are versions of the
freetype-sys CRATE. FreeType inside it is 2.13.2: font_core/oracle/vectors.txt:39, and the message of f20c2a543 ("Both crates carry
FreeType 2.13.2"). LEDGER row SR10836 says FreeType is at 2.15.0 and the port is open. So the project knows it is behind, and the
gate says current. The row can never go red for a FreeType release. By the table's own rule a needed code port is not a reason to hold,
so the honest state is BEHIND, or a ruling. FreeType is a reference here, not shipped code; the hint tables come from it.

### 2. MEDIUM. False green: five commit pins that are behind and count as current
outside.py:42 and :82. The rule passes a pin until it trails by more than 180 days. The table itself shows five that trail:
- wycheproof (outside.toml:399): 2026-09-02 against 2026-11-09, 68 days
- html5lib-tests (:410): 2026-06-22 against 2026-11-05, 136 days
- test262 (:420): 2026-09-23 against 2026-12-20, 88 days
- web-platform-tests (:430): 2026-10-05 against 2026-12-30, 86 days
- web-platform-tests URL files (:629): 2026-10-04 against 2026-12-09, 66 days
LAWS says latest, always. The commit message says of 180: "The number is mine". No ruling names it. A tolerance is sensible for a
project that commits daily, but it needs the owner's word, and the gate should print the trailing rows as it prints held ones.
html5lib-tests is a special case: vectors.txt says that commit is the LAST one with tree-construction/. It can never move forward. Its
row does not say so, and it will turn red with the next upstream commit.

### 3. MEDIUM. False green by construction: the tls_core list
outside.toml:585, `probe = "bytes"`. This delta changed its four addresses from branch names to fixed commits or a tag (botan, s2n-tls,
mbedtls v4.3.0, wycheproof 878e5366). Bytes at a fixed commit never change, so the row can only answer "same" (or "gone"). Whether
mbedtls 4.3.0 is the newest is asked nowhere. The wycheproof commit there is not the one the wycheproof row watches (3fa63dd).

### 4. MEDIUM. Behind and not counted: libopus 1.5.2
Only a comment, outside.toml:18-22: 1.6.1 exists and gives other answers. It is in no count and in no printed line of the gate. The
reason is a fair one (audio_core is bit-exact to 1.5.2). The place for it is a row that prints, or a ruling. "NO ROW" is a fourth state
beside current, behind and held, and the file's own head says there are only three.

### 5. LOW. Pins that still have no row
- html_core/vectors.txt:28 and on: a second html5lib-tests commit, c777c408 (2026-09-29).
- tls_core/tests/m9_ct.rs:30: Chromium's CT log list of 2026-10-05. Kept old on purpose, with a reason in vectors.txt, no row.
- hevc_core/tests/vectors.txt:9: fluster at 5d9d2bc6. sbc_core/src/sbc.rs:8: libsbc at 6e505650 (source of a port).
- font_core/oracle/vectors.txt:36, :43: HarfBuzz 14.5.0, uharfbuzz 0.56.2, freetype-py 2.5.1; fontTools 4.66.1. Oracle tools by version word.
- vp8_core/tools/gen_tables.py:15: libvpx `main`, no digest in the address line.

### 6. LOW. The two nightly rows turn red on any refresh made a day later
outside.toml:26 and :37 compare dates with no `within`. A refresh is compulsory every 30 days, so each one demands a new toolchain, a new
staged rustc and perhaps a new LLVM. That follows the letter of the rule. The seat should know it before the first red.

### 7. LOW. Three generators write down the input digest and do not check it
font_core/oracle/gen_ucd.py:12, js_core/tools/gen_unicode.py:14, psl_core/tools/gen_psl.py:41. The rows say "inputs by SHA-256".
edit_core, html_core (gen_idna), gen_cldr and gen_tz do check and refuse.

### 8. LOW. Time zone text changed for a zero offset
js_core/src/builtins/intl/datetime.rs:862. The special case for zero is removed: "GMT" becomes "GMT+00:00" (long) and "GMT+0" (short).
The builder cites the current UTS #35. Not checked here. No test was changed for it, and none seen covers it.

### 9. LOW. When asked for, the LLVM build has no job limit
arroyo:4223 `ninja` without -j. On a 22 GB machine with many cores that may run out of memory. The default is off, so it needs a person.

### 10. LOW. Stale or crossed words
- LEDGER.md:2943 (SR10822) says LLVM is built only with the knob, and in the next clause that without it a host starts the build.
- LEDGER.md:2941 (SR10820) still lists as "behind today" the rows this delta moved.

### 11. LOW. Small ones in the gate
- A date in the future in `asked` passes (outside.py:71).
- Files over 4 MB are asked for, not hashed, and count as "same" (outside.py:152). The docstring says so; the gate line does not.
- `./arroyo fonts-fetch` returns 0 when every fetch failed (arroyo:15929; the last line of ensure_kfont_noto).

## The held rows, one by one

| row | reason given | judgement |
|---|---|---|
| Raspberry Pi firmware 1.20260521 (latest 1.20260915) | must match the bench bootloader, needs a boot | true: a real machine. Still no digest. |
| NVIDIA package 325.15 | archive order known for this one only | true: a real machine. kepler-bunker.sh carries an order for 325.15 alone. |
| Broadcom b43 5.100.138 | cut from the owner's package | true: the owner's files. |
| MT7925 firmware 20261016 (latest 20261126) | "the files are the owner's" | weak. mt7925.pins says the operator fetches them from linux-firmware, which is public, and the owner approved downloads. The true reason would be a boot on the Zenbook. Behind, with the wrong reason. |
| QEMU machine type pc-q35-10.0 (latest 11.2) | every building host's QEMU must offer it | not "a real machine". It is a setting, released by the seat. Harmless: nothing is fetched. An excuse in the wrong class. |
| cxx-qt, cxx-qt-lib, cxx-qt-build 0.9 (latest 0.10.0) | no Qt 6 SDK on a host | true that it cannot be compiled here, but an SDK is an install, not a machine or the owner's files. "A missing SDK" is a class the builder added. It needs the owner's yes to an install, or a ruling. A release above 0.10.0 makes it red again. |

So 3 of 8 are plainly right, 5 need better words or a ruling. All 8 are printed on every run, which is honest.

## The builder's four statements

- FreeType 2.15: counted as current. False green (finding 1).
- Opus 1.5.2: not counted at all (finding 4).
- 90 test262 tests: the row counts as current though it is 88 days behind (finding 2). Commit 419e8a4ba says the newest test262 commit
  has no Unicode 18 tests either, so moving the pin would not cure them. They hide under a 95% floor: 1789 of 1879 is 95.2%.
- h264_core's 4 failing files: the row is about the files, which are pinned and current. The failures are the decoder's and are an open
  ledger row (SR10835). Not a false green of this gate. Before this delta those files had no digest, so this is a gain.

## tinycc and busybox

- tinycc (outside.toml:81): passes as "ahead of the last release" by the word 0.9.28rc against 0.9.27. The 180-day rule is not applied to it,
  and new commits upstream do not show. PINS.md says "current: ahead of the last release", the gate line says nothing. Honest enough; a
  release 0.9.28 would turn it red. The commit is of 2026-10-03, so it would pass the 180-day rule today.
- busybox: at 227eb2e6a the tree had commit 371fe9f7, which arroyo:3987 now describes as a 1.37.0.git commit of 2024-07-14. So it was
  already on an unstable development snapshot, not on a stable 1.36.x. The branch moved from one unstable to a newer, tagged unstable.
  1.36.1 would be a downgrade. It does not break the rule against downgrades. It does not meet "latest stable" either, and did not before.
  The row passes as current without a printed line. A ruling is still owed.

## Regenerated tables

- All come from generators in the tree. Inputs carry SHA-256 values, checked or recorded (finding 7). No sign of a hand edit was seen.
  The commits say each generator first gave back the old tables byte for byte from the old inputs; that is the builder's word.
- gen_idna.py was rewritten: from the PyPI idna and unicodedata2 packages to four Unicode files. Mapping, joining types and
  compositions follow the same meaning by reading. Composition now uses Full_Composition_Exclusion instead of a trial NFC; equal in intent.
- gen_cldr.py: `_core` calendar names are skipped, the zero GMT format is gone (finding 8), and the ranges for implicit weights are
  changed the same way in the generator and in collator.rs.
- Code changed with the standard: GB9c in edit_core/src/unicode.rs:77 and font_core/src/grapheme.rs; LB12a in linebreak/mod.rs:177.

Five changed expectations, all in files cut from Unicode's own test files at a pinned SHA-256:
1. `094D | 0915` was a break, now none. Virama, then consonant.
2. `094D 0308 | 0915` was a break, now none. The same with an extender between.
3. `0061 094D | 0924` was a break, now none. A Latin letter before the virama.
4. `003F 094D | 0924` was a break, now none. A question mark before it.
5. `0009 | 00A0` was a break opportunity, now none. Tab, then no-break space.
1 to 4 fit the new GB9c (Linker Extend* x Consonant, no consonant needed before). 5 fits LB12a without the BA exception. The text of the
standard was not at hand, so whether Unicode 18 says this rests on the pinned files. Only 4 expected lines were removed in the
grapheme and line-break data; the rest are additions. No hand-written expectation was found changed.

## Mozilla roots

- Pinned by SHA-256 (system/trust/roots.pem.sha256), from a certifi wheel at a fixed address. The wheel's address is in SOURCE.
- Removed: Buypass Class 2 and 3, QuoVadis Root CA 1 G3 and 3 G3, Certigna Root CA, emSign ECC Root G3, emSign C1, emSign ECC C3.
- The tree's own fetches (curl, git, Python on the host) use the host's store, not this bundle, so they are not touched. On UnaOS, a
  site chained only to one of the 8 is refused. No such site was found named in the tree; no chain was looked at.
- roots.pem is not in git. The builder STOPS on a host whose file does not match the new pin (builder/src/main.rs:50). Each host must
  run `tools/trust-bundle` once first.

## Console font

- font.rs builds each glyph as exactly CELL_H rows of CELL_W bytes (204-228), so ink cannot leave its cell: no overlap with the row below.
- By CONSOLE-FONT.txt the ink now ends on rows 15 of 16, 19 of 20, 22 of 24. At 16 and 20 the lowest letter touches the last row of the
  cell; before there were 2 free rows. Not clipped, but no free row is left under g, p, y. The next row's ink starts at row 3 or 4.
- The clip test is on the whole cell, whose size did not change (font.rs:391). user-elessar's fallback uses the same rows.

## Tests, lints, locks

- No assertion weakened, no `allow` and no `ignore` added in the delta.
- Two lock files removed (builder, kernel). Both crates are members of the unaos workspace (unaos/Cargo.toml:3-4), so cargo did not read them.
- serde_json 1.0.157 to 1.0.158 only, in the root lock.
- New fetch without a digest: none. OpenSSL 4.1.1 is by tag only, as 3.5.9 was.

## Run before the merge

1. Correct or rule on the table: FreeType, libopus, the five trailing commit pins, the tls_core list. Then run the gate again.
2. `tools/trust-bundle` on every host that builds.
3. `./arroyo fonts-fetch` on every host that builds, or accept the host's own older faces.
4. `./arroyo esp-x86` with the MacBook's knob line, reading the SELFBUILD, FONTS and TRUST lines. The first run rebuilds tinycc and
   busybox once on every host, because the stamps are new.
5. The x86 QEMU test and test-arm on the merged tree.
6. `tests selfbuild`, `selfbuild3`, `selfbuild5` and the rustc test on UnaOS, as in the earlier review.
7. Aether's host tests. The ledger says they were not run, for taffy and for Bootstrap 5.3.9.
8. A look at the screen: descenders on the console, window titles, a line in each of the four scripts.

## Not read

- The generated tables row by row: idna_tables, js_core unicode/*, cldr/tables, collation, script, zones, the suffix list.
- The Unicode, UTS #10, #35 and #46 texts. No network, so no upstream version, date or hash was checked against its server.
- The picture console-font-old-above-new-3x.png. The pixels of the font crate; the rows above are the evidence file's.
- The hevc_core list line by line; most of the h264 list; the svg and pyca lists beyond their addresses.
- DEPS.md; most rows of PINS.md. The builder's run logs: test counts are from the ledger and commits.
- The full bodies of gen_cldr.py and gen_unicode.py beyond the diff and the heads.
- Nothing outside the delta was read again except where a finding needed it.
