# UNAFSCONTRACT5 (SR10261) — what ran, once, on which sha

Every run below went through `scratch/unafs5/run.sh` (waits for no `qemu-system` and >= 6 GB available;
`CARGO_BUILD_JOBS=4`; one cargo at a time; `--test-threads=2`). Each log's first line holds the tip and dirty count.

| run | sha | command | result |
|---|---|---|---|
| fault enumeration | 0f74fabfc (dirty: FOR-S3.md only) | `cargo test --release -p unafs --test fault_kinds -- --nocapture fault_kinds_every` | rc=0, 17,854 runs, FALSE=0 (enumeration.txt §1) |
| crate suite + reviewer files | e75c471b5, clean | `cargo test --release -p unafs --features review5-heavy --no-fail-fast -- --test-threads=2 --skip r5_notlanded_after_a_version_drop_landed` | rc=0, 50 result lines, 400 passed, 0 failed, 2 ignored (host-tests.txt) |
| reviewer's file, printed | e75c471b5, clean | same, `--test zz_review5_faults --nocapture` | rc=0, 20 passed, 1 filtered out by name (enumeration.txt §2) |
| the excluded test alone | e75c471b5, clean | `--exact r5_notlanded_after_a_version_drop_landed` | rc=101, red as ruled (R-1) |
| X15 panic plant | 734772117 + plant | whole crate suite, release, reviewer file copied in | 393 passed, 2 failed (the two review-5 reds of the base), 0 plant hits |
| mutation pass | e75c471b5 code | runmut5.sh | NOT FINISHED at hand-back (mutations.txt) |

Since e75c471b5 only these changed: FOR-S3.md (one sentence on R141), doc comments in fs.rs (R141), a comment in
Cargo.toml, tests/review5_heavy.sh (new, never run, `sh -n` only), and this evidence. The runs above stand for the code.

## Which stage runs what
- Debug leg (`./arroyo check`, `cargo test -p unafs`): every test file except zz_review5_faults.rs, which is gated by
  the empty `review5-heavy` feature. zz_review5_bench.rs runs there: the reviewer's harness copy, the X8, X10+X11, X12
  killers, and bench5_notlanded_after_a_version_drop_tells_the_count. fault_kinds.rs runs there with
  m16_a_held_block_is_in_the_doubts_identity (M16 is red in the quick stage: mutations.txt).
- Heavy (release) stage: tests/review5_heavy.sh (prints the excluded name and its reason, then runs the file with that
  one `--skip`). The script itself was never run; the same cargo command was run by hand above.

## WHOLE after the resolve
In the enumeration every Unknown answer is resolved three times (the instance's own device after power returns, a fresh
device on the flushed image, a fresh device on the image with the cache landed). For an answer that is not at risk the
judge counts any resolve that is not Landed-on-New or NotLanded-on-Old as a FALSE (fault_kinds.rs `one()`). WHOLE:
264 answers, FALSE=0, every image mounts in all 264, so 792 of 792 resolves were a certainty that a fresh mount of
that image agrees with. The explicit per-state counter and assertion for this are written but NOT COMPILED OR RUN
(not-compiled-fault_kinds.patch), by the seat's stop order.

## The two populations left out of the version identity
- Image unmountable: 16 runs. What the caller is told: an at-risk answer (cause VolumeAtRisk or DropVolumeAtRisk, its
  doubt at_risk(); DAMAGED where the look saw the block not whole).
- Drop in doubt, image mounts: 88 runs. What the caller is told: NotLanded with cause DropInDoubt(doubt) or
  DropVolumeAtRisk(doubt) on the autocommit path (the drop's own doubt; resolve it to learn whether the oldest kept
  version is gone), or on the split path NotLanded with the flip's own cause (its I/O error, or VolumeAtRisk) and the
  instance Unknown. Per state (enumeration.txt §1, the 104 drop-in-doubt answers before the 16 unmountable are taken
  out): not at risk 24, UNCHECKED 24, DAMAGED 4, split 24, split VolumeAtRisk 28.
- Also not in the identity: the 812 Unknown answers (the call's own commit is in doubt; its count is the doubt's).

## NOT RUN
- `./arroyo check`: not run on this branch (the seat runs one whole check on the merge, R143).
- The mutation pass did not finish (N5..N17, G8, G9, G10 have no row); X10+X11 as one combined mutation; N1 under the
  test that kills it.
- The not-compiled fault_kinds.rs patch (WHOLE counter and assertion, left-out breakdown, X14 killer).
- tests/review5_heavy.sh.
