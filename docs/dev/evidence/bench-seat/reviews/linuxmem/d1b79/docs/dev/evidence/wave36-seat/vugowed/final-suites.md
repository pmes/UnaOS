# Suites at a43f3f391 (the last product commit), run once

cargo test --no-fail-fast -p geom_core -p volmesh_core -p fea_core -p doc_core -p vugface_core -p vug-view; cargo test --no-run -p doc_host -p scan -p photo (rc=0)

    geom_core 76 passed / volmesh_core 58 / fea_core 134 (14 ignored: release measures) / doc_core 162 / vugface_core 101 + 1 FAILED / vug-view 163; 0 other failures
    the red: vugface_core tests/keys.rs vugfacekeynames_help_spellings_unchanged — the help pin of study::KEYS did not carry SR1517's new row "n"; fixed in the next commit (the pin gains the row, the way SR1495 added "[ / ]"); keys.rs re-run alone: 4 passed

## frames 01-20b re-rendered by the run, decoded against HEAD: pixel-identical but the solve-seconds strip; words identical but the seconds (restored after)
    06-lug-result.png diff px 206 rows 579-590 cols 299-338
    06-lug-result.txt lines 45 45 changed 1 [('18189 DEGREES OF FREEDOM, SOLVED IN 9.791 S', '18189 DEGREES OF FREEDOM, SOLVED IN 16.78 S')]
    07-round-hole-result.png diff px 95 rows 579-590 cols 299-338
    07-round-hole-result.txt lines 46 46 changed 1 [('11028 DEGREES OF FREEDOM, SOLVED IN 4.461 S', '11028 DEGREES OF FREEDOM, SOLVED IN 5.883 S')]
    08-bracket-singular.png diff px 47 rows 580-590 cols 292-329
    08-bracket-singular.txt lines 38 38 changed 1 [('6900 DEGREES OF FREEDOM, SOLVED IN 2.392 S', '6900 DEGREES OF FREEDOM, SOLVED IN 3.884 S')]
    12-lug-deformed.png diff px 209 rows 579-590 cols 299-338
    12-lug-deformed.txt lines 46 46 changed 1 [('18189 DEGREES OF FREEDOM, SOLVED IN 9.791 S', '18189 DEGREES OF FREEDOM, SOLVED IN 16.78 S')]
    14-bracket-singular-640x480.png diff px 114 rows 459-470 cols 291-330
    14-bracket-singular-640x480.txt lines 45 45 changed 1 [('6900 DEGREES OF FREEDOM, SOLVED IN 2.451 S', '6900 DEGREES OF FREEDOM, SOLVED IN 4.025 S')]
    15-plate-at-the-floor.png diff px 67 rows 580-590 cols 299-337
    15-plate-at-the-floor.txt lines 44 44 changed 1 [('15894 DEGREES OF FREEDOM, SOLVED IN 30.48 S', '15894 DEGREES OF FREEDOM, SOLVED IN 46.22 S')]
    16a-cantilever-mode-1.png diff px 73 rows 580-590 cols 292-327
    16a-cantilever-mode-1.txt lines 44 44 changed 1 [('8487 DEGREES OF FREEDOM, SOLVED IN 41.37 S', '8487 DEGREES OF FREEDOM, SOLVED IN 56.33 S')]
    16b-cantilever-mode-3.png diff px 73 rows 580-590 cols 292-327
    16b-cantilever-mode-3.txt lines 44 44 changed 1 [('8487 DEGREES OF FREEDOM, SOLVED IN 41.37 S', '8487 DEGREES OF FREEDOM, SOLVED IN 56.33 S')]
    16c-cantilever-mode-5.png diff px 73 rows 580-590 cols 292-327
    16c-cantilever-mode-5.txt lines 44 44 changed 1 [('8487 DEGREES OF FREEDOM, SOLVED IN 41.37 S', '8487 DEGREES OF FREEDOM, SOLVED IN 56.33 S')]
    17a-column-buckles.png diff px 57 rows 580-589 cols 291-325
    17a-column-buckles.txt lines 43 43 changed 1 [('8487 DEGREES OF FREEDOM, SOLVED IN 15.43 S', '8487 DEGREES OF FREEDOM, SOLVED IN 26.99 S')]
    17b-stocky-column-yields-first.png diff px 67 rows 580-590 cols 307-327
    17b-stocky-column-yields-first.txt lines 46 46 changed 1 [('1173 DEGREES OF FREEDOM, SOLVED IN 1.243 S', '1173 DEGREES OF FREEDOM, SOLVED IN 1.774 S')]
    18-unheld-bar-free-motions.png diff px 28 rows 582-587 cols 300-329
    18-unheld-bar-free-motions.txt lines 42 42 changed 1 [('5043 DEGREES OF FREEDOM, SOLVED IN 19.62 S', '5043 DEGREES OF FREEDOM, SOLVED IN 18.29 S')]
    20a-pulled-rod-checked.png diff px 16 rows 582-587 cols 300-321
    20a-pulled-rod-checked.txt lines 46 46 changed 1 [('2325 DEGREES OF FREEDOM, SOLVED IN 22.64 S', '2325 DEGREES OF FREEDOM, SOLVED IN 26.84 S')]
    20b-pulled-rod-lower-bound.png diff px 98 rows 580-590 cols 283-319
    20b-pulled-rod-lower-bound.txt lines 30 30 changed 1 [('819 DEGREES OF FREEDOM, SOLVED IN 7.654 S', '819 DEGREES OF FREEDOM, SOLVED IN 8.079 S')]
