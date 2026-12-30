# Review of exec-benchowed, f50773f46..6d56acec0

All of this is by reading, by sha, in UnaOS-rmbp. Nothing was built or run, the counting script included.

**Verdict: PASS WITH CONDITIONS. 6d56acec0 may go to the remote.** No finding touches product behaviour for the worse, and I found no
test road to another machine without a knob. Before its test results are used as a gate: cure B10 (a new test that can fail by chance)
and B11 (the count can hide a failure), and correct the false sentence of B12.

Guarded files: `git diff --name-only 22fa1d18f..6d56acec0` lists 67 files. None is player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite,
bandy, video/text.rs or under audio_core. (matrix's tests/about.rs and thumbs.rs name audio_core's vectors; they do not change them.)
Product files changed in the delta: aether security/address.rs, matrix bin.rs, gneiss_pal api/dial.rs, trash_core lib.rs.
The ledger has rows SR10575 to SR10584. There are no rows SR10585 to SR10589.

## B1 to B9

| | state | where at 6d56acec0 |
|---|---|---|
| B1 | closed | vein_ring3/tests/veintls.rs:263, before the look-up at :271 |
| B2 | closed | wpt_apis.rs:99, wpt_dom.rs:133; the only git before the knob was the widening, and it asks now |
| B3 | closed | matrix/src/bin.rs:246-248 and :363 take trash_core::entries; no second copy of the rule is left |
| B4 | partly | the named roads print NOT RUN now. Left: B14 |
| B5 | closed | reasons at wpt_dom.rs:108, wpt_apis.rs:75; crypto-check silent by test_fetch.rs:51; a nameless thread gives NO COUNT (test-count.py:94) |
| B6 | open, queued | make_core/src/review.rs:28; QUEUE section 5, SR10576 |
| B7 | open, queued | comscan/src/pump.rs:1496, :1503; SR10583 |
| B8 | partly | unparsed lines are kept in `trash` and `restore` (trash_core lib.rs:366-369, :409-412). Left: B13, and the kernel's put_file is not read |
| B9 | open, queued | usage_core/src/trash.rs:206; SR10584 |

## New findings

**B10. MEDIUM. The cured date test can now fail by chance.** unaos/libs/sys/tls_core/tests/m9_ct.rs:428-429.
The clock is read once and frozen, and only then does `pki()` make the certificates (tests/support/mod.rs:44-54: python3, openssl, then
gen_certs_openssl.sh, several openssl runs). OpenSSL dates `notBefore` with the real second at which each certificate is made. The check
has no tolerance: src/x509/verify.rs:163 `if now < c.not_before` gives NotYetValid, for the leaf and for the intermediate (:309).
Scenario: the clock is read at 12:00:00.95, the intermediate or p256.pem is made at 12:00:01.02. Its notBefore is one second after the
frozen now, so the first connection is refused and the test panics at :485. It needs only that a second turns while those programs run;
I did not measure how often. Before this delta the checking clock was live (f50773f46 m9_ct.rs:444), so this could not happen.
Cure: read the clock after `pki()` has returned, then date the list and check by that reading.

**B11. MEDIUM. test-count.py can leave a failure out of its count.** unaos/scripts/test-count.py:124 looks at cargo's exit status only
when no test failed by name (`if rc and not failed`). A binary that prints a good result and then dies is not seen if any other test failed.
Scenario: aether. Its loopback guard ends the binary with `_exit(101)` after libtest's result (aether/tests/loopback/mod.rs:67-78). On this
machine 44 aether tests fail anyway (SR10582). A new request to another machine on an engine thread makes one more binary red; the script
still prints `failed=44`, the known number, and a person sees no change. If the guard's exit comes before the NOT RUN printer, that
binary's NOT RUN lines are lost too and those tests count as passed.
With `--read`, `rc` is set to 0 (:109), so the same log with no other failure gives a count and exit 0. A log cut off between two binaries
does the same.
Cure: compare cargo's own list of failed targets with the binaries that have a named failure, and in `--read` look for cargo's `error:` lines.

**B12. MEDIUM (a false record, no harm in code). audio_core does have a knob.** unaos/libs/media/audio_core/tests/common/mod.rs:45 returns a
SKIP unless `AUDIO_CORE_FETCH=1`; curl at :52 is reached only after that. The file is the same blob on 22fa1d18f, and ledger row SR1452 says
"no test fetches on its own". These say the opposite: LEDGER SR10575 ("still fetches with no knob"), test-network.txt ("NO KNOB, LEFT ...
`cargo test -p audio_core` asks other machines"), test_fetch.rs:5, and QUEUE section 5 at SR10581. The first review said it as well, and was wrong.
Scenario: someone raises a guarded file for a fault that is not there; or runs with UNAOS_TEST_FETCH=1 and expects audio_core's vectors,
which that knob does not fetch, so Matrix's four tests stay NOT RUN.
Cure: say that audio_core has a knob of its own, and that the shared one does not reach it.

**B13. LOW. The kernel's empty-trash still wipes the unparsed lines.** trash_core/src/lib.rs:455-457 writes the index as nothing. SR10578 says
that lines go only by `index_without`, which keeps them byte for byte. Matrix's own emptying does keep them (matrix/src/empty.rs:184-186).
Scenario: a person's file once became `.Trash/.index`; `trash empty` in the kernel shell removes their words. Old behaviour, not made worse.
Cure: use `index_without` there, or say it in the row.

**B14. LOW. Skips that still count as passed.**
- With the knob on, tls_core m4_oracle.rs:351-353: all nine hosts unreachable is a printed line and a pass. veintls.rs:308 leaves out its
  second leg without a word when the egress bundle is absent.
- The script looks for SKIP or SKIPPED in capitals (test-count.py:30). These say "skipped" in small letters and return: matrix-view
  tests/window.rs:79, :104, :120; quartzite tests/surface_gtk.rs:57; exfat_core tests/image.rs:22; matrix tests/finder.rs:254.
  Scenario: on a machine without Xvfb, `test-count.py matrix-view` counts `matrixwindow_on_a_screen` as passed. SR10581 warns of tests
  that say nothing; these do say it.
- If a child's output breaks into the `test NAME ... ok` line, the name is not seen, and a skip told only by the word SKIP is lost (:71, :81).

## 2. The network claim

I found no road that breaks it. Read at the place of the fetch, the knob comes before curl, git, look-up or connect in: http_core (common,
cookies, h2_kats, host_e2e), font_core, html_core, css_core, vp8, vp9, av1, h264 (hevc by it), infer_core, crypto_core, tls_core (m3, m4, m8,
m9), js_core, vein_ring3, aether (style_time, wpt_dom, wpt_apis, look_up) and play-check. audio_core has its own.
Not in test-network.txt, and harmless by reading: vaire's git tests (their own temporary repositories); gneiss_pal tests/heif_avif.rs, which
takes av1_core's helper and so its knob; una's and vein's fake `claude` script; facet's `sh -c` of its suite commands.
git_core clones this repository by file:// (diff.rs:76, pack.rs:168, http.rs:171). If the source were itself a clone without blobs, an old git
could fetch them while it serves. New git refuses that, from memory; not looked up.
A proxy in the environment (HTTP_PROXY without NO_PROXY) could carry a loopback request of gneiss_pal's cache tests to the proxy's machine:
http_core host.rs:338-346 has no exception for loopback. Whether those tests take the proxy from the environment was not followed.

## 3. The counting script otherwise

- Does not compile, or a wrong crate name: no binary line, NO COUNT, exit 2.
- A binary that crashes before its result: NO COUNT, exit 2.
- A NOT RUN line of a test that passed is taken off the passed ones; of a failed test it stays failed.
- A filter that matches no test gives `passed=0 not_run=0 failed=0` and exit 0.
- The form printed by test_fetch.rs:56 is the form read at :28.

## 4. Trash

One rule, `trash_core::entries` (lib.rs:247-259): the last line of a name, by the store's rule of case. `restore`, the listing, one put back
and a lot put back all take it. Unparsed lines are kept by `trash`, `restore`, `forget_what_is_gone` (bin.rs:167-172) and `Lot::done` (:370-374).
Emptying does not choose by the index at all: it goes by the names in the folder, and Matrix also checks each thing's number.
A last line without an end does not run into the new one (lib.rs:371). Only B13 is left.

## 5. The 70 days

No file of tls_core/src changed. The rule is at src/ct/mod.rs:174-176. `a_list_of_70_days_is_stale` (m9_ct.rs:192) tests one second below 70
days, 70 and 71 by numbers of its own; `chrome_policy_branches` (:265) tests it too. The new flaw is B10.

## Not read

The kernel's put_file and FAT rename; Quarry's callers of the Trash; the bodies of most tests; aether's in-crate tests and its other test
files beyond the guard; stria's and nle's tests beyond a search; what Chromium asks on its own; the size ceiling of trash_core; the 44 names
of SR10582 against a run. The search for roads was by pattern over tests/, `#[cfg(test)]` code, build.rs, examples and test scripts, then by
reading the hits, so a road written in some other way could be missed.
