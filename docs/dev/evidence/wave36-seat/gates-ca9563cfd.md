# Script gates on trunk ca9563cfd (all 22 queued folds in), cloud seat, 2026-12-01 ~17:45Z

25 run, 18 green, 7 red at ca9563cfd; kernel legs of ./arroyo check not run (host target only).

- gate=charter rc=1 ❌ GATE-CHARTER: kernel writes a dotfile not on the allowlist: '.prb' ({}.prb") — a preference belongs in Principia's store; if it is not one, add a `dotfile |` row with its ledger id
- gate=arch rc=1 ❌ GATE-ARCH: new parser|fs/unafs.rs|elf — see docs/dev/STRUCTURAL_GATES.md §GATE-ARCH (fix it; a NEW key never gets a baseline row)
- gate=attrkeys rc=1 GATE-ATTRKEYS: files=2232 findings=12 baseline=9 new=3 stale=0
- gate=status rc=1 status-check: rows=417 confirmed=173 open=12 parked=4 refuted=17 unflown=211 claiming-uncited=0 baseline=0 -> FAIL
- gate=appearance rc=1 appearance-check: literals_outside_theme=1 files=1 certified=0 allow_rows=21 allowed_hits=24 stale=0 plants=32 painters=9 unlisted=0 ring3=4 core_literals=334
- gate=deps rc=1 deps-audit --check (policy any): 90 crates, 24 failing
- gate=verbs rc=1 GATE-VERBS: RED — dispatch arm with NO HOST_VERBS entry (B47's shape: an arm that can never be reached): nle vid 

## Fixed by the commit that carries this file
- charter: hidboot.rs and nvme.rs header lines put in the gate's form (`CHARTER: <handler> — <seam>`); `.prb` registered in unaos/scripts/charter.registry as SR472's probe-record extension. `bash unaos/scripts/charter-check.sh` rc=0 after.
- attrkeys: 1 of 3 new findings was this wave's (a test log label spelled `doc:` in handlers/aether/src/engine_tests.rs, SR1291); relabelled. 2 remain.

## Still red, not fixed here (each needs a kernel or cross build this seat cannot run, or a decision recorded in its ledger)
- arch: `parser|fs/unafs.rs|elf` — unaos/crates/kernel/src/fs/unafs.rs:6334 tests `out.starts_with(b"\\x7fELF")`; the magic belongs to elf_core (BP-ring3-7); elf_core exports no magic constant today (PT_LOAD, PF_* only).
- attrkeys: FIXED in the next seat commit: the 2 in unaos/libs/cad/doc_core/tests/doc.rs were test witness lines (`eprintln!`) spelled `doc: `, read by nothing; now `doc_core: `. `python3 unaos/scripts/attrkeys-check.py unaos` rc=0 (findings=9 baseline=9 new=0); `cargo test -p doc_core` 77 passed, 0 failed (host).
- appearance: 1 literal outside the theme in crystal.rs.
- verbs: dispatch arm `nle vid` with no HOST_VERBS entry.
- status: status-check FAIL (rows=417, open=12, unflown=211).
- deps: 24 of 90 crates fail the audit.
