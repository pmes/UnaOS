# exec-join r44: lane verdicts, one line each, with the sha they ran on

A truncated run is not a pass. Reds are listed, not explained away.

| lane | sha | verdict line |
|---|---|---|
| login | 227eb2e6a | MBENCH FAIL — 34/34 required witnesses, 21 forbidden hit(s), 20391 lines scanned, 3 unreachable FORBID(s) [full wall 2100.7s] |
| twoboot | 227eb2e6a | TWOBOOT: boot1=desktop-built boot2=console wall_s=50 -> PASS |
| arm | 227eb2e6a | aarch64 test complete |
| kernel8 | 227eb2e6a | MBENCH FAIL — 136/139 required witnesses, 13 forbidden hit(s), 37618 lines scanned, pending 1/1 matched, 34 unreachable FORBID(s) [full wall 700.6s] |
| x86 | 227eb2e6a | TRUNCATED at about 31 min |
| check | 227eb2e6a | FAILED: gates rc=1; 98 legs rc=0; two knobs with no leg (tests-at-boot, genet_fsroute) |
| gates | c28ece51c | GATES: 30 run 27 green -> FAIL (glassauth, deps, kernelwall red=76) |
| native | c28ece51c | x86_64 test FAILED — the serial log carries fault text (24 red lines) |
| gates | a23ebab78 | GATES: 30 run 28 green -> FAIL (deps 37 failing, kernelwall red=61) |
| native | a23ebab78 | x86_64 test FAILED — the serial log carries fault text (20 red lines; the account staged on the card was refused, not kernel-owned) |
