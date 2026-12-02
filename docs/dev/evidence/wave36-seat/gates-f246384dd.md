# Script gates on trunk f246384dd, run by the cloud seat 2026-12-01 ~16:30Z (./arroyo gates, clean detached worktree)

25 run, 18 green, 7 red. The kernel legs of ./arroyo check were NOT run: this container has only the host Rust target.

- gate=charter rc=1 ❌ GATE-CHARTER: kernel writes a dotfile not on the allowlist: '.prb' ({}.prb") — a preference belongs in Principia's store; if it is not one, add a `dotfile |` row with its ledger id
- gate=arch rc=1 ❌ GATE-ARCH: new parser|fs/unafs.rs|elf — see docs/dev/STRUCTURAL_GATES.md §GATE-ARCH (fix it; a NEW key never gets a baseline row)
- gate=attrkeys rc=1 GATE-ATTRKEYS: files=2232 findings=11 baseline=9 new=2 stale=0
- gate=status rc=1 status-check: rows=417 confirmed=173 open=12 parked=4 refuted=17 unflown=211 claiming-uncited=0 baseline=0 -> FAIL
- gate=prefs rc=0 prefs-schema-check: declared=87 referenced=81 undeclared=0 -> PASS
- gate=appearance rc=1 appearance-check: literals_outside_theme=1 files=1 certified=0 allow_rows=21 allowed_hits=24 stale=0 plants=32 painters=9 unlisted=0 ring3=4 core_literals=334
- gate=deps rc=1 deps-audit --check (policy any): 90 crates, 24 failing
- gate=knob rc=0 ✔ HOST-LINT: toolchain=0 hostidiom=0 allowed=44
- gate=verbs rc=1 GATE-VERBS: RED — dispatch arm with NO HOST_VERBS entry (B47's shape: an arm that can never be reached): nle vid 
- gate=banner rc=0 banner-cert --registry: rows=120 measured=95 unmeasured=17 findings=0 -> PASS
- gate=k8reach rc=0 ✅ k8 reachability (202 knobs: 39 armed, 163 registered unarmed — 99 still TODO; env knobs: 25 option_env!, 17 named by arroyo, 4 dual-keyed with a _feats line, 4 unnamed and registered ENV)
- gate=sanity rc=0 GATE-SANITY: files=443 const_asserts=17 fixture_asserts=0 findings=0 -> PASS
- gate=image-line rc=0 ✅ image-line OK: 52 kernel knobs in arroyo's map AND the builder's, 1 [media] knob(s) arroyo stages and nothing compiles, nothing unknown, in knob order
- gate=knob-parity-orin rc=0 ✅ image-line[orin] OK: 19 kernel knobs in arroyo's top-level _feats map (esp_jetson), every feature in Cargo.toml and banner-cert; 14 shared in arroyo's map AND the builder's, 5 BOARD_ONLY_orin; 0 [media]; nothing unknown, in board-map order
- gate=knob-parity-pi rc=0 ✅ image-line[pi] OK: 23 kernel knobs in kernel8()'s K8_FEATS arms, every feature in Cargo.toml and banner-cert; 15 shared in arroyo's map AND the builder's, 8 BOARD_ONLY_pi; 0 [media]; nothing unknown, in board-map order
- gate=mbench-selftest rc=0 ✅ SELF-TEST PASS — 55/55
- gate=specscore rc=0 ✅ SPECSCORE SELF-TEST PASS — 48/48
- gate=blueprint rc=0 BLUEPRINT: sheets=16 ids=306 anchors-checked findings=0 -> PASS
- gate=nonet rc=0 NONET: furniture_fns=1182 edges=14003 walk=paths net=smolnet+net_fetch+net_dns+netring3 allow=1 findings=0 -> PASS
- gate=nonetreach rc=0 NONET-REACH: roots=5442 edges=20790 reach=0 -> PASS
- gate=neutral rc=0 NEUTRAL: files=362 findings=111 allowed=111 new=0 stale=0 -> PASS
- gate=firmware rc=0 FIRMWARE: census=git files=4 pins=4 digests=12 other=0 findings=0 -> PASS
- gate=locktype rc=0 LOCKTYPE: files=443 raw=0 allowed=9 stale=0 -> PASS
- gate=knob-parity-zenbook rc=0 ✅ image-line OK: 28 kernel knobs in arroyo's map AND the builder's, 1 [media] knob(s) arroyo stages and nothing compiles, nothing unknown, in knob order
- gate=speccov rc=0 SPEC-COVERAGE: lanes=2 unscored=0 -> PASS

## charter
      ❌ GATE-CHARTER: unaos/crates/kernel/src/drivers/hidboot.rs declares no owner — add a header line `CHARTER: <CODEX handler|Kernel> — <seam>` (seams: wm driver fs-core shared-core fulfiller kernel-by-ruling owed; a NEW file never gets a registry or baseline row)
      ❌ GATE-CHARTER: unaos/crates/kernel/src/drivers/nvme.rs declares no owner — add a header line `CHARTER: <CODEX handler|Kernel> — <seam>` (seams: wm driver fs-core shared-core fulfiller kernel-by-ruling owed; a NEW file never gets a registry or baseline row)
      ❌ GATE-CHARTER: kernel writes a dotfile not on the allowlist: '.prb' ({}.prb") — a preference belongs in Principia's store; if it is not one, add a `dotfile |` row with its ledger id

## arch
      ❌ GATE-ARCH: new parser|fs/unafs.rs|elf — see docs/dev/STRUCTURAL_GATES.md §GATE-ARCH (fix it; a NEW key never gets a baseline row)

## verbs
    GATE-VERBS: RED — dispatch arm with NO HOST_VERBS entry (B47's shape: an arm that can never be reached): nle vid 

## appearance
      crystal.rs: 1

## attrkeys
    GATE-ATTRKEYS: NEW   attrkey|unaos/libs/cad/doc_core/tests/doc.rs|doc: photo-ref text={:?} late-line={} second=SecondPhoto diff={}  — name the una_abi::attr_keys constant (add the key there if it is new)
    GATE-ATTRKEYS: NEW   attrkey|unaos/libs/cad/doc_core/tests/doc.rs|doc: photo-ref-crop text={:?} bits-equal=true eight=BadValue(h) nan=NonFinite  — name the una_abi::attr_keys constant (add the key there if it is new)

## status
    status-check: rows=417 confirmed=173 open=12 parked=4 refuted=17 unflown=211 claiming-uncited=0 baseline=0 -> FAIL

## deps
    deps-audit --check (policy any): 90 crates, 24 failing

