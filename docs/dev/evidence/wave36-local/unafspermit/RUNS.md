# UNAFSPERMIT (SR10262) — what ran, and on which sha

Every run waited for no `qemu-system` and >= 6 GB available; `CARGO_BUILD_JOBS=4`; one cargo at a time;
`--test-threads=2`. API sha: ae566be2e. The last commit that changes crate code (not rustdoc, tests or docs) is
ae566be2e too; the last kernel commit is 4ebb68640 (a fixture).

## Host
| run | sha | command (`cargo test --offline --release -p unafs` +) | result |
|---|---|---|---|
| go-red | ee3215633 (base code) | `--test room_permit` | rc=101, 1 failed, as intended |
| the permit | f9ffeaef3's tree | `--test room_permit` | rc=0, 16 passed |
| compile only | 53fcc202d, cffdb893b, ae566be2e, 6a42dd95a | `--no-run` | rc=0 each |
| whole crate suite, once | 6a42dd95a, clean | `--features review5-heavy --no-fail-fast` | rc=101: 51 result lines, 414 passed, 10 FAILED, 2 ignored |
| fresh scene, printed | 5ca5b393f + f11cee7bc's test | `--test room_permit replace_fresh_on_the_review` | rc=0: lands with no permit from 7 free, inside a permit from 6; the drop ran at 6 |
| the three affected files | b893f9da8 | `--no-fail-fast --test room_permit --test zz_review4_faults --test zz_review5_faults` | rc=101: 19/0, 11/0, 23 passed and 1 FAILED |
| the one left | 764f32aa7 | `--test zz_review5_faults --exact r5_notlanded_after_a_version_drop_landed` | rc=0, 1 passed: 20,544 runs, FALSE=0, 4,739 second saves, 1,034 drop in doubt (453 at risk), 9,946 NotLanded with N>0 |

- The 10 failures at 6a42dd95a were one test scene (`fresh`: zz_review4_faults 4, zz_review5_faults 6): the clean run
  answered NoSpace, the pre-check refusing with nothing removed. The scene now starts at 6 free (f11cee7bc).
  5ca5b393f set 10 on an estimate, was never run, and its body gives a wrong cause; f11cee7bc corrects it.
- The one failure at b893f9da8 was the `other-file-oldest` scene running outside a permit (764f32aa7).
- So every test of the suite has a green run on this crate code, but NOT in one run: the whole suite was not repeated
  after 6a42dd95a.

## Mutation (one)
At 764f32aa7, "the removal ignores the list" (versions.rs, the partition takes every entry), reverted afterwards:
`--test room_permit` rc=101, 15 passed, 4 failed: drop_versions_removes_exactly_the_list_in_one_commit,
permit_frees_equals_what_drop_versions_reports, permitted_and_other_counts_stay_apart, stale_pair_is_skipped.

## `./arroyo check`, once, on f9ffeaef3's tree: RED (rc=1)
- 98 of 98 kernel cfg legs rc=0.
- Host tests: 1,034 passed, 2 failed, both contract_api.rs (the new API not yet classified); closed by ae566be2e.
- Gates: 25 run, 23 green. Red: `status` (rmbp-0915 / flight39 capture logs NOT PINNED) and `deps` (90 crates, 34
  failing, lock versions). This arc touches neither's files.
- Not repeated on the tip (the seat runs the one whole check at the merge, R143).

## Kernel: QEMU raspi4b, native `/`, the two fixtures typed at the shell
`UNAOS_SELFDIAG=1 UNAOS_TESTS_AT_BOOT= UNAOS_K8_SCRIPT=<inject> UNAOS_K8_SPEC=<spec> ./arroyo kernel8-test <secs>`

| run | tree | result |
|---|---|---|
| 1 | 764f32aa7 | rc=1, QEMU NOT STARTED: banner-cert `census … MISSING`. This is SR10267 (a login-less Pi image drops the literal), fixed on exec-kernel8cert, not on this branch |
| 2, 420 s | 764f32aa7 + overlay | rc=1. `:: FILEVERSIONS: writes=10 kept=8 restore=ok bound=ok v7reader=ok menu=- listed=- restored_via_face=- refused=- -> PASS ::`; `:: SELFDIAGTRUNC: inplace=ok id=ok rows=FAIL dotnew=ok -> FAIL ::` |
| 3, 180 s | 764f32aa7 + overlay + 4ebb68640's fixture | rc=1. `:: SELFDIAGTRUNC: inplace=ok id=ok rows=ok dotnew=ok -> PASS ::` |

- OVERLAY: exec-kernel8cert's SR10267 lines in main.rs and tests.rs (`git diff 71938c923^ 70ba5a63b -- unaos`), applied
  uncommitted for the run and reverted. The branch by itself still cannot boot in this lane.
- Run 2's FAIL was the fixture's: `rows0=(None, Some(Int(3)))`, no owner row BEFORE the write, because a file the
  kernel principal makes has none. 4ebb68640 lays one. Run 3 prints owner and grants rows equal before and after.
- rc=1 in runs 2 and 3 is pi4-regression.spec: 104 and 106 of 128 required. The typed spec is asserted only after a
  green base spec, so it was NOT asserted; the verdict lines above were read from the serial log.
- Forbidden hits in run 3: `[chrome-truth]` twice and `K3-mount … [w=0x1df]`. The same three are in exec-kernel8cert's
  own capture of 2026-12-14 (124 of 128), which has none of this arc.
- Run 3 misses 19 more required rows than that capture. That capture ran with the boot registry on, these runs with it
  off, which is the likely cause; it was not tested.

## NOT RUN / NOT WRITTEN
- The whole crate suite in one run on the tip; `./arroyo check` on the tip.
- x86: no kernel boot, and no compile of 4ebb68640 (aarch64 only).
- The FILEVERSIONS leg after 4ebb68640 (it changes only the other fixture).
- The seq rule's stale-seq test (DESIGN.md "Not done in this round").
- Anything on hardware.

## Ledger gate (`unaos/scripts/ledger-check.sh`)
RED before and after this evidence (rc=1): 2,746 findings before, 2,745 after. The SR10262 row and the QUEUE rows add
none; the one that went was QUEUE.md citing SR10262 before its row existed. The branch gate lists this branch as
unregistered, as before (`docs/dev/exec-branches.txt` is the seat's).
