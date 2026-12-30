cubecut review notes (read-only), base 3b06dbf7f, head babdb8a9a (51e7fb236, eac8d91e2, 7181371e5, babdb8a9a)

- code-file scan at babdb8a9a (*.rs *.toml arroyo *.sh *.py *.env *.spec *.registry *.allow *.txt *.baseline *.capture *.painters *.json): no live use of rast_demo / orin_rast_* / run_mc / rastwin_* / RAST_PAPER / feature rast|pirast|rastmc / UNAOS_RAST* ; leftovers are comments (display_tegra.rs:2695, sched.rs:3440, main.rs:452/1412/7111/7188/9308, arroyo:1261/2125/2279/3009/3016/5441/8915/8965/9000/9006, builder lessons, Cargo.toml:280/3700), k8-reach.py:190 fixture, serial-analyzer.py:363 regex, image-line-pi.env:8 prose.
- main.rs: the ten edited lines equal r2-edited-lines.txt byte for byte (post-cut 1412 2730 2876 2886 3027 5586 7955 7995 8062).
- kernel inserts: Cargo.toml 2, display_tegra 3, syscall 1, sched 2, smp 2, main 15, appearance 1, wm 1 = 27; all in-place rewrites.
- matrix: 88 rows by design regex, 0 with rast/pirast/rastmc; token scan of every non-comment arroyo line: no feature list carries them.
- jetson-sync1.spec directive recount: base 157 (FORBID 24 PENDING 32 OPTIONAL 73 REQUIRE 26 COUNT 1 COMPLETE 1), head 151 (23/31/69/26/1/1).
- blueprint anchors: 50 changed anchors, each old->new pair reads the same line text except arroyo 8298->8282 / 8299->8283 (rows edited in place, rast token removed).
- GATE-RASTLIB: inside check_both, called bare under set -e; no skip path; check.log shows "Checking rast" twice and the OK line.
- check.log: 98 legs rc=0, kernel cfg coverage OK (98 legs); GATE-HOSTTESTS red: gneiss_pal vp8_webm_decodes_to_chromiums_frames (vector not cached, UNAOS_VECTORS_OFFLINE=1) -> "a root-workspace host test suite FAILED". gates.log: 25/26, deps red.
- guarded files: no path in the diff matches player|keymap|una-abi|xhci|quartzite|bandy|video/text|audio_core.
