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

## Review round (the conditions on 1272959a1)
The runs from 22:20 on 2026-12-21 went beside other sessions' QEMUs with >= 6 GB available (8 for the boot), 6 jobs, on
the coordinator's word.

| run | sha | result |
|---|---|---|
| whole crate suite | 1272959a1, clean | rc=0: 51 result lines, 425 passed, 0 failed, 2 ignored |
| the three new tests on the OLD crate code, debug build | c8e83b6d6 + the tests | rc=101, 3 failed as intended: `a version that frees nothing was removed`; a panic at fs.rs:3380 (the debug_assert); an old pair named a new version |
| lib, room_permit, contract_api on the new code, debug build | c8e83b6d6 + the drafts | rc=101: 13/0, 22/0, 5 passed and 1 FAILED (contract_api's pinned Read count, 25 against 26; corrected) |
| whole crate suite | b37628e8a, clean | rc=0: 51 result lines, 429 passed, 0 failed, 2 ignored |
| kernel `cargo check`: plain x86, plain aarch64, x86 metal (scripts/image-line.env's list), arm-pi-image, arm-virt-el0, arm-tegra-image | b37628e8a, clean | rc=0 each |
| kernel `cargo check`: x86-zenbook-image | the same kernel code, before the commits | rc=0 |
| Pi image, three builds, NO BOOT | b37628e8a (with and without UNAOS_QUARRY), and a first wrong cure | rc=101 at the link: `undefined symbol: _start.1` |
| Pi image + QEMU raspi4b, 600 s wall | 17c8bade2, clean | the four typed lines `-> PASS`; the lane rc=1 on the base spec (105 of 128 required, forbidden hits below); the full 600.1 s wall ran |

Knobs of the boot: `UNAOS_SELFDIAG=1 UNAOS_PIDESK=1 UNAOS_TESTS_AT_BOOT=`, the four `tests` verbs typed. Lines:

    :: SELFDIAGTRUNC: inplace=ok id=ok rows=ok dotnew=ok -> PASS ::
    :: FILEVERSIONS: writes=10 kept=8 restore=ok bound=ok v7reader=ok menu=- listed=- restored_via_face=- refused=- -> PASS ::
    :: SAVEHISTORY: saves=3 versions=3 same=ok oldest=ok swap_versions=0 -> PASS ::
    :: FULLKEEP: free=12 cp=ok stream=ok nospace=ok oldorder=lost -> PASS ::

- `swap_versions=0` and `oldorder=lost` are the controls: the old save and the old order, run in the same fixture.
- FULLKEEP runs `StreamOut`, the file half of the export and the shot mask. The export's encoder is x86 only and did not
  run on a full volume.
- 17c8bade2 changes prof.rs and mmu_wxn.rs in bare-metal Pi code only; the type-checks above were not repeated on it (the
  Pi image build compiled it).
- The base spec's forbidden hits: `K3-mount … [w=0x1df]`, as before this arc, and compositor rows new against runs 2 and 3,
  which had no desktop: `[wc-g] … -> BLIT` 30, `[wc-d] verify … -> FAIL` 13, `[wc-j] … -> FAIL` 2, `[wc-fv]` 1. All but some
  `[wc-d]` rows print before serial line 1570; the first typed fixture prints at 3681. Likely the desktop
  (UNAOS_PIDESK) over the compositor's self-tests on a loaded host, but NO control run without this arc was made.
  The coordinator reports that another branch traced `[wc-d]` FAILs on a no-card or early-window boot to the console
  drawing over windows, and fixed it there: the likely cause here too, not asserted by any run of this branch.
- The typed spec is asserted only after a green base spec, so it was NOT asserted; the four lines were read from the
  serial log.
- NOT RUN: `./arroyo check` on the tip, any x86 kernel boot, anything on hardware.

## UNLINKRING-SAVE round
| run | sha | result |
|---|---|---|
| rename_over, contract_api, room_permit, core_logic | the crate drafts, release | rc=0: 6, 6, 22, 1 passed |
| rename_over, debug build (asserts on) | the same | rc=0: 6 passed |
| the same with the carry removed | the same, reverted after | rc=101: 4 of 6 failed, the first `a file without its history` |
| kernel `cargo check` arm-pi-image, x86-metal, drafts | a78c4bda6 + drafts | rc=101 (two missing imports), then rc=0 |
| Pi image + QEMU raspi4b, 600 s wall, beside other QEMUs | 3771e628a, clean | the five typed lines `-> PASS`; the lane rc=1: 106 of 128 on the base spec, the same rows as the boot before (`[wc-g]` 30, `[wc-d]` 20, `[wc-fv]` 1, `[wc-iso]` 1, K3-mount 1; no `[wc-j]`); the typed spec not asserted, the lines read from the serial log |
| kernel `cargo check`: arm-pi-image, x86-metal, plain x86, plain aarch64, arm-virt-el0, arm-tegra-image | 3771e628a, clean | rc=0 each |
| whole crate suite | 3771e628a, clean (last crate commit a78c4bda6) | rc=0, 435 passed / 0 failed / 2 ignored, 52 result lines |

    :: SELFDIAGTRUNC: inplace=ok id=ok rows=ok dotnew=ok -> PASS ::
    :: FILEVERSIONS: writes=10 kept=8 restore=ok bound=ok v7reader=ok menu=- listed=- restored_via_face=- refused=- -> PASS ::
    :: SAVEHISTORY: saves=3 versions=3 same=ok oldest=ok swap_versions=0 -> PASS ::
    :: FULLKEEP: free=12 cp=ok stream=ok nospace=ok oldorder=lost -> PASS ::
    :: RENAMEOVER: before=3 mv=4 cp=5 atomic=6 store=6 newest=ok owner=ok oldswap=0 -> PASS ::

- NOT RUN: the Linux O_TRUNC and rename(2) roads (x86 only, compiled); the export's encoder; `./arroyo check`; any x86
  kernel boot; anything on hardware.

## Review of 367ce0585 (N1 to N5)
| run | sha | result |
|---|---|---|
| rename_over, contract_api | 2302236ff (N1), release | rc=0: 6, 6 passed |
| rename_over, contract_api, room_permit | 4e0119450 (N2), release | rc=0: 6, 6, 22 passed; the cut test reads the access rows on both sides of every failed write |
| kernel `cargo check` x86-metal, per commit | N2, N4, N3 commits | rc=0 each |
| `test-zenbook`, four boots before the last | 25ad65603 .. 07ca59294 | the image refused by the .rodata gate (fixed, 9d591172f); the recovery-words screen not dismissed, no verb reached (fixed, 07ca59294); the typed verbs starved after `tests ec` by the audio retry (QUEUE ALERTRETRY); then, from the boot list, `LINUXHIST ... rename=6 -> FAIL (leg rE exit=TIMEOUT)`: `[stack] OVERFLOW task=linuxabi` in rename(2) (fixed, f77b1c7d1) |
| `test-zenbook 150`, x86 UnaFS root on NVMe, `renameover` and `linuxhistory` added to the lane's boot list for this run only (tree dirty by that one file) | f77b1c7d1 | both `-> PASS`; the lane rc=1: its typed verbs after `platform` not reached (ALERTRETRY), S5DRAIN, USBSTOR, WCPAR and INPUTSTALL FAIL |
| Pi image + QEMU raspi4b, 600 s wall | f77b1c7d1, clean | the five typed lines `-> PASS`; the lane rc=1 on its base spec |
| kernel `cargo check`: arm-pi-image, x86-metal, plain x86, plain aarch64, arm-virt-el0, arm-tegra-image | f77b1c7d1, clean | rc=0 each |
| whole crate suite | f77b1c7d1, clean (last crate commit 4e0119450) | rc=0, 435 passed / 0 failed / 2 ignored, 52 result lines |

x86, from the lane's boot list, on its UnaFS root:

    :: RENAMEOVER: before=3 mv=4 cp=5 atomic=6 store=6 newest=ok owner=ok deny=ok oldswap=0 -> PASS ::
    [linuxhist] rename(2) kernel stack high=18984 of 32768
    :: LINUXHIST: before=2 write=3 map=4 trunc=5 cut=6 rename=7 whole=ok owner=ok fresh=0 direct=8 -> PASS ::

raspi4b, typed:

    :: SELFDIAGTRUNC: inplace=ok id=ok rows=ok dotnew=ok -> PASS ::
    :: FILEVERSIONS: writes=10 kept=8 restore=ok bound=ok v7reader=ok menu=- listed=- restored_via_face=- refused=- -> PASS ::
    :: SAVEHISTORY: saves=3 versions=3 same=ok oldest=ok swap_versions=0 -> PASS ::
    :: FULLKEEP: free=12 cp=ok stream=ok nospace=ok oldorder=lost -> PASS ::
    :: RENAMEOVER: before=3 mv=4 cp=5 atomic=6 store=6 newest=ok owner=ok deny=ok oldswap=0 -> PASS ::

- The two typed verbs `renameover` and `linuxhistory` of x86-zenbook.spec were NOT reached as typed verbs (ALERTRETRY); the lines
  above come from the lane's boot list.
- The deepest kernel stack of that rename(2), 18,984 B, is more than half of the 32 KiB a ring-3 task has now.
- NOT RUN: the Linux roads on a FAT root; the export's encoder; `./arroyo check` (the coordinator's, at the join); anything on
  hardware. No program of a second logged-in person was driven: the refusal is `tests renameover`'s `deny`, a principal passed
  by the fixture.

## Review of 9ca2512ee (C1, C2)
| run | sha | result |
|---|---|---|
| `test-zenbook 150`, x86 UnaFS root on NVMe, the two fixtures added to the lane's boot list for this run only (tree dirty by that one file) | 509c38c82 | both `-> PASS`; the lane rc=1, its typed verbs not reached (ALERTRETRY) |
| kernel `cargo check`, the six legs above | 509c38c82, clean | rc=0 each |
| whole crate suite | 509c38c82, clean (last crate commit 509c38c82: a body and rustdoc, the API is 4e0119450's) | rc=0, 435 passed / 0 failed / 2 ignored, 52 result lines |

    :: RENAMEOVER: before=3 mv=4 cp=5 atomic=6 store=6 newest=ok owner=ok deny=ok take=ok oldswap=0 -> PASS ::
    [linuxhist] rename(2) kernel stack high=19248 of 32768
    :: LINUXHIST: before=2 write=3 map=4 trunc=5 cut=6 rename=7 whole=ok owner=ok fresh=0 direct=8 -> PASS ::

- NOT RUN: a write whose hold runs twice (C2's case): no fixture makes one. The Pi: its `renameover` has the new `take` leg and
  was only compiled.
