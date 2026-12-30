# REVIEW exec-deps 1bbfa5704..b7a57f826

By reading only. Nothing built, run or fetched. Lines are at b7a57f826. Upstream versions are the table's own answers; none was looked up.

## Verdicts

- Is the green now honest: NO, but the gap is small. The false greens named in the last review are cured. Two things remain:
  programs whose answers the tests compare with have no row (finding 1), and two pins were moved back in time (finding 2).
- May exec-deps merge into the boot tree: YES, after the runs at the end. No HIGH finding. Findings 1 and 2 concern tests and
  provenance, not what boots.

## 1. The earlier false greens

| earlier | now | by reading |
|---|---|---|
| FreeType | true, with one open fault | The code is ported, not only the row. See below. |
| wycheproof, test262, WPT, WPT URL files | true | Moved to the newest commit. outside.py:85 has no tolerance in days: any other newest commit is BEHIND. |
| html5lib-tests | true | tokenizer/ at the newest commit; the tree tests now come from WPT and have their own row. |
| tls_core list | true | Four rows (outside.toml:702-744): Botan, s2n-tls and Mbed TLS by release tag, wycheproof by newest commit. Each can go red. |
| libopus | true | outside.toml:747. The decoder is changed too (celt/*). Streams and answers were made again. |
| pins without a row (last finding 5) | those named: cured. Others: not | See finding 1. |

The rule for a pin: newest stable release where upstream publishes releases, else the newest commit at the last refresh
(under `path` where the row has one).

### FreeType
- Ported: accents (new file hint/autofit/accents.rs, 940-entry table by the commit's count), the serif rule (autofit.rs:2053-2064),
  the substitution closure and FreeType's hash order (hint/coverage.rs), 34 more script tags in the generator.
- Expectations: hint_kat.tsv loses one line and gains 70 (69 more in net), so nearly all old outlines stand. In shipped_same.rs only
  the hinted and desktop hashes changed. That fits a change in the hinter alone.
- 99.85 %: the share of glyph outlines equal point for point with the C library, 379,080 outlines, 29 non-shipped faces, 12/16/24 px.
  About 570 differ. This is an OPEN FAULT, not an accepted difference: no ruling accepts it. LEDGER SR10836 lists it as open ends
  (blue characters of two letters, Arabic isol, one composite off by 1/64 px).
- The task says the number was taken before the last ordering fix. Neither the ledger nor the commit says so. Take it again.
- hint_oracle.rs asserts 99 % overall, so it will not hold 99.85 %. That floor was there before.
- The CFF half (`src/psaux`) is relabelled from 2.13.2 to 2.15.0 at hint/mod.rs:4-5, but cff_hint.rs is unchanged and no commit says
  the two psaux sources were compared. The evidence in the tree is one CFF face, Loma, in hint_kat.

## 2. The eight held rows

| row | judgement |
|---|---|
| cxx-qt, cxx-qt-lib, cxx-qt-build | Honest. An SDK install needs the owner's leave, and the row now says that. Red again above 0.10.0 (pins.toml). |
| busybox 1.38.0, newest stable 1.36.1 | Honest: ahead by the table's figures. Before the branch it was already on a 1.37.0.git snapshot (arroyo:3987). |
| tinycc 0.9.28rc, newest release 0.9.27 | Honest: ahead by the table's figures. The commit did not change on this branch. |
| Raspberry Pi 1.20260521, newest 1.20260915 | Honest: a boot on that board. arroyo:12036-12040 gives the reason. Still no digest. |
| NVIDIA 325.15 | Honest reason. But the row has no `probe`, so the gate prints "latest not asked" and nobody sees how far behind it is. |
| Broadcom b43 | Honest: the owner's files. Also "not asked". |

The hold for being ahead ends by itself: outside.py:104-108 turns it red when a stable release reaches the pin.
- MT7925: gone from held; moved to 20261126112940. The operator must fetch the new pair, or the digest check says mismatch.
  The row watches the patch file only, not the RAM file.
- QEMU machine type: row removed. Justified, it is a setting and fetches nothing. Only the commit message says why.

## 3. The gate

- `current` is computed (outside.py:79-91, 113); nobody writes that word.
- It can still be made current by hand. `latest` and `asked` are plain text in outside.toml. There is one date for the whole table
  (outside.toml:21) and none per row. A row added or edited after a refresh passes for up to 30 days unseen (finding 3).
  On this branch the last commit that touches the table (1276ca9b3) is a refresh result and clears `failed`.
- Older than 30 days, a date in the future, or a failed refresh: red (outside.py:64-76), for crates.json too.
- `--check` is offline on every path: urlopen and ls-remote are reached only from refresh.
- Refresh sends User-Agent `deps-audit` and, for git, `git`. Public addresses only. Nothing names the project, owner or machine.
  The user's own git configuration still applies to ls-remote.

## 4. Ports, generators, changed expectations

Five changed expectations sampled:
1. js_core tests/tz.rs, zero offset "GMT+00:00" / "GMT+0". The commit cites UTS #35 v49 part 4 and the removal of gmtZeroFormat in
   CLDR 49. A real change by that citation; the text was not at hand. This is a new test; no old value changed.
2. html_core serialize.rs: a processing instruction is dumped with `?>`. Test dump format of the new WPT files, not the parser.
3. html_core tree_builder.rs: a template as fragment context counts as template contents. The commit cites HTML 13.2.4.4.
4. opus expected.txt, all 12 and the 6 loss runs. The STREAMS were made again as well, so this is not old input with new answers.
   The commit says the new decoder was also exact on the old streams; those are no longer in the tree.
5. he1/he2.ref.flac: FFmpeg 9.1 for 6.1.1, at most one step apart by the commit. The SNR floors (50 and 55 dB) are unchanged.
Also http_core host_e2e.rs:348, length 229610 to 252360: the upstream file grew, its pin and SHA-256 moved with it.

av1_core tables.rs: 49 lines changed, those seen are comments (line numbers and the commit id).

## 5. arroyo

- arroyo:4223: `ninja -j 4` and `ulimit -v` 8 GB for each process, both with a knob. The LOW is cured. The limit is per process,
  so four together may still ask for 32 GB of address space.
- arroyo:15931: fonts-fetch now fails when a face is missing. Cured.
- Fetches outside a verb or knob: none new. Older ones stay: tinycc, busybox and musl, the rustc tarball, test-f samples,
  Pi firmware (arroyo:13432, no digest), `rustup target add` (4144).

## 6. Guarded files

`git diff 227eb2e6a b7a57f826` lists none of them: player.rs, keymap.rs, una-abi, drivers/xhci/mod.rs, quartzite, bandy, kernel
video/text.rs. The net is empty. 98d1ce03e changed one comment in text.rs, b7a57f826 put it back.
A different file, crates/user-elessar/src/text.rs:152, does change (one line, for the font crate 0.4.0). It is not the guarded one.

## 7. Wall

kernelwall.registry:21 and kernelwall.seed:23 still say 975995 for font_core. The delta touches nothing in unaos/scripts. No ceiling
raised, no exemption added. By reading, the gate stays red. LEDGER SR10750 still gives the size as 1097447; 1131962 is nowhere.

## 8. Locks, lints, tests

- Every version in all 25 lock files compared at both shas: only syn 3.0.12 to 3.0.13 (three locks). Nothing went down.
- Against 227eb2e6a also nothing down: rsa 0.10.0-rc.18 to 0.10.0 is the release after its candidate.
- epoxy 0.2.0 is in vug's manifest only; no lock file holds it. So no lock and no workspace build covers that move.
- No `allow` on a lint in hand-written code, no `ignore`, no test deleted, no assertion weakened.
- html_core tokenizer: tests with `<?` no longer run with processing instructions off; one hand test with two cases stands in.

## Findings

1. MEDIUM. Answer programs without a row, though outside.toml:19 says a program whose answers a test compares with is a pin.
   - Chromium: frozen answers of build 1194 (font_core/oracle/vectors.txt:7 and :38; chrome_kats.rs, chrome_lines.tsv,
     kernelfont_chrome.tsv), of 141.0.7390.37 (css_core/tests/oracle-stress/*.json), Playwright 1.56.1
     (html_core/tests/data/eyes/SOURCE.txt:7). aether/src/engine_tests.rs:30972 already uses Chromium 158, so the tree itself shows the
     others are behind. The gate does not see it.
   - OpenJPEG 2.5.0 and ImageMagick 6.9.12-98: pdf_core/tests/jpx.rs:6, fax.rs:7, render.rs:263.
   - FFmpeg 6.1 as the source of the SBR tables: audio_core/src/aac/tables.rs:324, sbr.rs:21. The FFmpeg row covers the answers only.
   - dcraw 9.28 (raw_core/src/matrix.rs:20) and Mesa (scripts/pi-v3d*-qpu-gen.c, no fixed version).
2. MEDIUM. Two pins were moved DOWN in time, against "never a downgrade" and against outside.toml:16-17 ("no pin is ever moved down").
   - AV1 specification: from commit 5e04f3f7 of 2023-06-12, which the old row gave as the newest, to the errata1 tag (tables.rs:4).
   - argon2: from f57e61e1 of 2021-06-25, also given as the newest, to tag 20190702 (kat/vectors.txt:27).
   The tables and extracted cases are the same, so nothing changes in behaviour. But busybox and tinycc in the same position are
   held as ahead, and these two were moved back. Either put them back and hold them, or have the seat rule. BLAKE2 moved from a commit
   to a tag as well, with the same SHA-256; its direction is not recorded.
3. LOW. No date per row, so a hand edit of `latest` cannot be told from an answer (outside.toml:21; outside.py:79).
4. LOW. A crate declared ahead of the newest stable passes without a line (run.py:395-396); an outside pin in that position must be
   held. No crate is in that position today by DEPS.md.
5. LOW. test262: 24 new tests fail (evidence/deps/test262-2026-12-30.txt) and hide under the 95 % and 99 % floors
   (js_core/tests/test262.rs:90-93). No ledger or queue row was found that names the list.
6. LOW. `input.switch` is now a reflected property (aether/src/js/reflect_table.rs:198), taken from the WPT table. A page that tests
   for it will think the switch control is there. Whether the HTML standard has it was not looked up.
7. LOW. Work per face in the auto-hinter grew: 148,019 to 2,515,122 steps at worst (evidence/fontsize/sites.txt:40), within the
   2^24 budget. One of three QEMU boots had PREEMPTOFF not-fired; the ledger says the cause was not looked for.
8. LOW. Provenance words. aac_kat.rs:153 and tests/data/aac/expected.txt:22 still say FFmpeg 6.1.1.
   docs/dev/OS/06_NETWORK_STACK/mt7925.md:120-121 has the old digests. outside.toml:810 says freetype-py brings the FreeType whose
   answers are in the tree; vectors.txt:44 says its own library must be replaced. pdf_core/src/font/encoding.rs:8 and
   font_core/src/type1.rs:25 now name fontTools 4.69.1 for tables whose generator is not in the tree, and 98d1ce03e does not say
   it was run again for them.
9. LOW. hint/mod.rs:4-5, the CFF engine relabelled 2.15.0 (see section 1).

## Run before the merge

1. `./arroyo gates` on the merged tree: deps green with 8 held; the wall red for font_core as before.
2. The FONTHINT_FULL comparison again on the final code, to replace 99.85 %.
3. aether's host tests with the new WPT commit. LEDGER SR10838 says they were only type-checked.
4. `cargo check` of handlers/vug with epoxy 0.2.0 on a host with GTK 4.
5. x86 QEMU test and test-arm on the merged tree, with an eye on PREEMPTOFF.
6. `tools/trust-bundle` and `./arroyo fonts-fetch` on every building host; the new MT7925 pair where it is staged.
7. `./arroyo esp-x86` with the MacBook's knob line, then a look at accented letters at small sizes.

## Not read

- FreeType's, libopus' and HarfBuzz' own sources: the ports were read on our side only.
- The Opus changes line by line; the generated autofit and accent tables; most of hint_kat.tsv; the audio files.
- The captured certificates; the new vector lists line by line; the bodies of the WPT, test262 and html5lib tests.
- The texts of UTS #35, CLDR and HTML. No upstream version, date or digest was checked against its server.
- DEPS.md beyond a search. The fetch paths of the build beyond a search of arroyo, the scripts, the builder and tools.
- The search for pins without a row was by patterns, so finding 1 may not be the whole list.
