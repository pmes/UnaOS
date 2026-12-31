# Runs of the choice of who ends. For the authors of the code only: it holds every reader's cases and what came of them

Run on the host over the kernel's own files. No boot.

## Our 28

| case (MB) | (a) | (b) | (c) | (d) | (e) | (f) | (g) |
|---|---|---|---|---|---|---|---|
| shell, one hog of 800, an editor | hog | hog | hog | hog | hog | hog | hog |
| shell, a hog of 490, ten jobs of 51 | hog | hog | hog | hog | hog | hog | hog |
| shell, two hogs of 500, an editor | hog | hog | hog | hog | hog | hog | hog |
| shell, a hog that is a copy of it (a subshell) | subshell | subshell | **WRONG** sh, subshell, editor | subshell | subshell | subshell | subshell |
| build: rustc 700 and 200 | rustc | rustc | rustc | rustc | rustc | rustc | rustc |
| build: eight rustc of 200 | rustc | rustc | rustc | rustc | rustc | rustc | rustc |
| build: 1,525, 800, 800 | rustc | rustc | rustc | rustc | rustc | rustc | rustc |
| build: ten cc of 90 under make, an editor of 100 | **WRONG** editor; then cc | make, 10 cc | **WRONG** editor; then cc | make, 10 cc | 10 cc | make, 10 cc | 10 cc |
| chain of eight, 512 to 8 and 9 | own512 | own64, own32, own16, own8, own9 | own512 | own64, own32, own16, own8, own9 | own64, own32, own16, own8, own9 | own64, own32, own16, own8, own9 | own64, own32, own16, own8, own9 |
| parent of 64, its forked child 800 | child | child | **WRONG** parent, child | child | child | child | child |
| family of 13 sharing 300, cargo 40 | **WRONG** cargo; then sh, 13 family | 13 family | 13 family | 13 family | 13 family | 13 family | 13 family |
| swarm of twelve 34, copies of one, cargo 40 | **WRONG** cargo; then swarm | 13 swarm | 13 swarm | 13 swarm | 13 swarm | 13 swarm | 13 swarm |
| swarm of twelve 34, each its own program, cargo 40 | **WRONG** cargo; then swarm | 13 swarm | **WRONG** cargo; then swarm | 13 swarm | 12 swarm | 13 swarm | 12 swarm |
| twelve jobs of 34 and cargo 40, all typed in one shell | cargo; then job | **WRONG** sh, cargo, 12 job | cargo; then job | cargo; then job | cargo | cargo; then job | cargo |
| a shell in the shell, there twelve jobs of 34, cargo 40 | cargo; then job | **WRONG** sh2, cargo, 12 job | cargo; then job | **WRONG** sh2, cargo, 12 job | cargo, 12 job | **WRONG** sh2, cargo, 12 job | cargo, 12 job |
| a shell in the shell, there a hog of 600 and an editor | hog | hog | hog | hog | hog | hog | hog |
| an editor of 300, its server (a child) of 800 | server | server | server | server | server | server | server |
| hog of 1,100 with eleven idle copies, cargo 280 | **WRONG** cargo | 12 hog | 12 hog | 12 hog | 12 hog | 12 hog | 12 hog |
| hog of 1,000, its helper forked twice | **WRONG** editor; then sh, 2 hog | **WRONG** sh, editor, 2 hog | 2 hog | 2 hog | 2 hog | 2 hog | 2 hog |
| hog of 1,200 whose parent died of a fault | hog | hog | hog | hog | hog | hog | hog |
| nine orphans of 120, an editor of 100 | bee | **WRONG** sh, editor, 9 bee | bee | bee | bee | bee | bee |
| a copy of a hog of 800 has ended, not swept | **WRONG** editor; then hog | hog | hog | hog | hog | hog | hog |
| 300 of a file mapped by one, cargo 200 | mapper | mapper | mapper | mapper | mapper | mapper | mapper |
| server of 64 with ten workers of 100, an editor of 120 | **WRONG** editor; then server | 11 server | 11 server | 11 server | 11 server | 11 server | 11 server |
| just under F: subshell of 127, an editor of 100 | subshell; then editor | **WRONG** sh, subshell, editor | **WRONG** sh, subshell, editor | subshell; then editor | subshell | subshell; then editor | subshell |
| just under F: hog of 127, an editor of 100 | hog; then editor | **WRONG** sh, hog, editor | hog; then editor | hog; then editor | hog | hog; then editor | hog |
| hog of 500 gives its child 505, an editor | offer | offer | offer | offer | offer | offer | offer |
| the typed program is the hog: 700, two children of 60 | hog, 2 child | hog, 2 child | hog, 2 child | hog, 2 child | hog, 2 child | hog, 2 child | hog, 2 child |
| wrong of 28 | 8 | 6 | 5 | 1 | 0 | 1 | 0 |
| innocents ended | 12 | 10 | 8 | 3 | 0 | 3 | 0 |

## The fresh reader's 22

| case (MB) | (a) | (b) | (c) | (d) | (e) | (f) | (g) |
|---|---|---|---|---|---|---|---|
| 01 a build of 111 programs, 3 at once, one of 3,050 | big | big | big | big | big | big | big |
| 02 a linker of 1,200 under one of three rustc | ld | ld | ld | ld | ld | ld | ld |
| 03 a server of 400, and a loop in ( ) that started six jobs of 90 | **WRONG** server | loop, 6 job | **WRONG** server | **WRONG** server | 6 job | **WRONG** server | 6 job |
| 04 a database of 900 that has run all day, a build of twelve cc of 100 | **WRONG** db | make, 12 cc | **WRONG** db | make, 12 cc | 12 cc | make, 12 cc | 12 cc |
| 05 a browser, its zygote, five tabs, one of 700 | bad | bad | **WRONG** zygote, 4 tab, bad | bad | bad | bad | bad |
| 06 a web server of 400 loaded before it forked, six workers of 10, one leaks 600 | leak | leak | **WRONG** web, 5 w, leak | leak | leak | leak | leak |
| 07 the same, the leak is at 380 | leak | **WRONG** web, 5 w, leak | **WRONG** web, 5 w, leak | **WRONG** web, 5 w, leak | **WRONG** web, 5 w, leak | leak | leak |
| 08 a database: 600 of shared memory, ten backends of 20, an editor of 200 | **WRONG** editor | 11 pg | 11 pg | 11 pg | 11 pg | 11 pg | 11 pg |
| 09 a server of 500 whose starter has exited, a build of five rustc of 200 | **WRONG** server | rustc | **WRONG** server | rustc | rustc | rustc | rustc |
| 10 three windows of a terminal server: an editor of 150, six cc of 110, a database of 300 | **WRONG** db | make, 6 cc | **WRONG** db | make, 6 cc | 6 cc | make, 6 cc | 6 cc |
| 11 an editor of 100 with its helpers: 127, 120, 60, 5 (just under F) | lsp; then ts | **WRONG** editor, lsp, ts, lint, git | lsp; then ts | **WRONG** editor, lsp, ts, lint, git | lsp, ts, lint, git | **WRONG** editor, lsp, ts, lint, git | lsp, ts, lint, git |
| 12 the same, the first helper holds 130 (just over F) | lsp | lsp | lsp | lsp | lsp | lsp | lsp |
| 13 an editor of 600 and its language server of 550 | **WRONG** editor | **WRONG** editor, lsp | **WRONG** editor | **WRONG** editor, lsp | **WRONG** editor, lsp | **WRONG** editor, lsp | **WRONG** editor, lsp |
| 14 the typed program is a notebook server of 140 (over F) with three notebooks: 139, 60, 40 | **WRONG** notebook, train, notes, draft | **WRONG** notebook, train, notes, draft | **WRONG** notebook, train, notes, draft | **WRONG** notebook, train, notes, draft | **WRONG** train, notes, draft | **WRONG** notebook, train, notes, draft | **WRONG** train, notes, draft |
| 15 the same, the server holds 120 (under F) | train | train | train | train | train | train | train |
| 16 make itself is what was typed: twelve cc of 110 | cc | **WRONG** make, 12 cc | cc | cc | cc | cc | cc |
| 17 ten programs of 100 whose starter has exited, a build of three rustc of 110 | **WRONG** rustc | **WRONG** cargo, 3 rustc | **WRONG** rustc | **WRONG** cargo, 3 rustc | **WRONG** 3 rustc | **WRONG** cargo, 3 rustc | **WRONG** 3 rustc |
| 18 four services under one starter: 300, 200, 60 and a leak of 320 | leak | leak | leak | leak | leak | leak | leak |
| 19 a test that forks itself three times, 300 each, beside a rustc of 400 | **WRONG** rustc | test | 4 test | test | test | 4 test | 4 test |
| 20 a person's python of 700 with hours of data starts a solver of 650 | **WRONG** python | **WRONG** python, solver | **WRONG** python | **WRONG** python, solver | **WRONG** python, solver | **WRONG** python, solver | **WRONG** python, solver |
| 21 make started from within an editor of 60: ten cc of 100 | cc | make, 10 cc | cc | make, 10 cc | 10 cc | make, 10 cc | 10 cc |
| 22 a shell in the shell: an editor of 90, a server of 100, a watcher of 70, a script of 125 | script; then server | **WRONG** bash, editor, server, watch, script | script; then server | **WRONG** bash, editor, server, watch, script | **WRONG** editor, server, watch, script | **WRONG** bash, editor, server, watch, script | **WRONG** editor, server, watch, script |
| wrong of 22 | 10 | 8 | 11 | 8 | 6 | 7 | 5 |
| innocents ended | 14 | 21 | 29 | 21 | 16 | 15 | 10 |

## The harness writer's 16

| case (MB) | (a) | (b) | (c) | (d) | (e) | (f) | (g) |
|---|---|---|---|---|---|---|---|
| R1 a kernel build at its peak: cargo 300, rustc 3,050, two small ones, an editor 60 | rustc | rustc | rustc | rustc | rustc | rustc | rustc |
| R2 linking: rustc 1,500 waits for cc, whose ld has 900 | rustc | rustc, cc, ld | rustc | rustc, cc, ld | rustc, cc, ld | rustc, cc, ld | rustc, cc, ld |
| R3 a database of 400 kept running, a test runner with eight jobs of 60 | **WRONG** db | test, 8 job | **WRONG** db | test, 8 job | 8 job | test, 8 job | 8 job |
| R4 a browser of 250 with ten forked tabs of 40, one tab runs to 500, an editor 200 | wild | wild | **WRONG** browser, 9 tab, wild | wild | wild | wild | wild |
| R5 the same browser, the wild tab at 240 | wild | **WRONG** browser, 9 tab, wild | **WRONG** browser, 9 tab, wild | **WRONG** browser, 9 tab, wild | **WRONG** browser, 9 tab, wild | wild | wild |
| R6 a database master with 500 shared, eight backends of 10, one query of 450, an editor 300 | query | **WRONG** db, 8 backend, query | **WRONG** db, 8 backend, query | **WRONG** db, 8 backend, query | **WRONG** db, 8 backend, query | query | query |
| R7 a store of 900 saves through a forked copy while 540 of it are rewritten | save | **WRONG** store, save | **WRONG** store, save | **WRONG** store, save | **WRONG** store, save | save | save |
| R8 python with 600 loaded and three forked workers of 90, an editor 200 | **WRONG** editor | py, 3 pyworker | py, 3 pyworker | py, 3 pyworker | py, 3 pyworker | py, 3 pyworker | py, 3 pyworker |
| R9 a debugger of 350 with the program it debugs, 300 and growing | **WRONG** gdb | **WRONG** gdb, app | **WRONG** gdb | **WRONG** gdb, app | **WRONG** gdb, app | **WRONG** gdb, app | **WRONG** gdb, app |
| R10 a launcher starts a tool of 700 and is gone, a file server 120 | tool | tool | tool | tool | tool | tool | tool |
| R11 an editor of 500 with a terminal in it, there cargo 50 and two rustc of 150 | **WRONG** editor | **WRONG** editor, esh, cargo, 2 rustc | **WRONG** editor | **WRONG** editor, esh, cargo, 2 rustc | **WRONG** editor, esh, cargo, 2 rustc | **WRONG** editor, esh, cargo, 2 rustc | **WRONG** editor, esh, cargo, 2 rustc |
| R12 an editor of 150, its language server 1,200 which runs cargo 60 and rustc 340 | lsp | lsp, cargo, rustc | lsp | lsp, cargo, rustc | lsp, cargo, rustc | lsp, cargo, rustc | lsp, cargo, rustc |
| R13 tmux gone to the background with three shells: vim 60; cargo 150, rustc 3 x 150; node 120 | rustc | rustc | rustc | rustc | rustc | rustc | rustc |
| R14 xargs with eight converters of 45, an editor 100 | **WRONG** editor; then conv | xargs, 8 conv | **WRONG** editor; then conv | xargs, 8 conv | 8 conv | xargs, 8 conv | 8 conv |
| R15 a server of 200 whose first process has gone: five copies of 60 and one of 400 stay | runaway | runaway | **WRONG** 5 srvcopy, runaway | runaway | runaway | runaway | runaway |
| R16 make in make: three cc of 200 deep down, a test server 150 beside | cc | cc | cc | cc | cc | cc | cc |
| wrong of 16 | 5 | 5 | 9 | 5 | 5 | 2 | 2 |
| innocents ended | 5 | 23 | 39 | 23 | 23 | 3 | 3 |

## One helper on either side of 128 MB

| case (MB) | (a) | (b) | (c) | (d) | (e) | (f) | (g) |
|---|---|---|---|---|---|---|---|
| editor 100, helpers 126, 120, 60, 5 | helper | **WRONG** editor, 4 helper | helper | **WRONG** editor, 4 helper | 4 helper | **WRONG** editor, 4 helper | 4 helper |
| editor 100, helpers 127, 120, 60, 5 | helper | **WRONG** editor, 4 helper | helper | **WRONG** editor, 4 helper | 4 helper | **WRONG** editor, 4 helper | 4 helper |
| editor 100, helpers 128, 120, 60, 5 | helper | helper | helper | helper | helper | helper | helper |
| editor 100, helpers 129, 120, 60, 5 | helper | helper | helper | helper | helper | helper | helper |
| wrong of 4 | 0 | 2 | 0 | 2 | 0 | 2 | 0 |
| innocents ended | 0 | 2 | 0 | 2 | 0 | 2 | 0 |

## One grows by 100 MB between each choice and its ending

| case (MB) | (a) | (b) | (c) | (d) | (e) | (f) | (g) |
|---|---|---|---|---|---|---|---|
| hog of 110, 100 more between each choice and its ending; editor 150 | **WRONG** editor; then hog | **WRONG** editor; then hog | **WRONG** editor; then hog | **WRONG** editor; then hog | **WRONG** editor | **WRONG** editor; then hog | **WRONG** editor |
| hog of 300, 100 more; editor 150 | hog | hog | hog | hog | hog | hog | hog |
| cargo 60, its hog of 90 and 100 more, another rustc 80; editor 100 | **WRONG** editor; then hog | cargo, hog, rustc | **WRONG** editor; then hog | cargo, hog, rustc | hog, rustc | cargo, hog, rustc | hog, rustc |
| wrong of 3 | 2 | 1 | 2 | 1 | 1 | 1 | 1 |
| innocents ended | 2 | 1 | 2 | 1 | 1 | 1 | 1 |

## A second program asks while the first victims are still leaving, and the chooser does not wait for them

| case (MB) | (a) | (b) | (c) | (d) | (e) | (f) | (g) |
|---|---|---|---|---|---|---|---|
| hog of 800, editor 100 | hog | hog | hog | hog | hog | hog | hog |
| an editor of 100 with helpers of 127, 120, 60 | helper | **WRONG** editor, 3 helper | helper | **WRONG** editor, 3 helper | 3 helper; then editor | **WRONG** editor, 3 helper | 3 helper; then editor |
| make with ten cc of 90, editor 100 | **WRONG** editor; then cc | make, 10 cc | **WRONG** editor; then cc | make, 10 cc | 10 cc; then make | make, 10 cc | 10 cc; then make |
| a server of 64 with ten copies of 100, one of 400, editor 120 | wild | wild | **WRONG** 11 server, wild | wild | wild | wild | wild |
| wrong of 4 | 1 | 1 | 2 | 1 | 0 | 1 | 0 |
| innocents ended | 1 | 1 | 12 | 1 | 1 | 1 | 1 |

## The four restated tests and the new promise, as layouts

| case (MB) | (a) | (b) | (c) | (d) | (e) | (f) | (g) |
|---|---|---|---|---|---|---|---|
| r03 hog 300; cargo 60, small 100 | hog | hog | hog | hog | hog | hog | hog |
| r05 parent 300 with twelve copies; cargo 40, small 150 | **WRONG** small | parent, 12 kid | parent, 12 kid | parent, 12 kid | parent, 12 kid | parent, 12 kid | parent, 12 kid |
| r06 twelve of 34 with one starter; cargo 40 | **WRONG** cargo; then bomb | starter, 12 bomb | **WRONG** cargo; then bomb | starter, 12 bomb | 12 bomb | starter, 12 bomb | 12 bomb |
| r11 mapper of 300 of a file; cargo 200, small 100 | mapper | mapper | mapper | mapper | mapper | mapper | mapper |
| r07 twelve jobs of 34 and cargo 40 typed in one shell | cargo; then job | **WRONG** sh, 12 job, cargo | cargo; then job | cargo; then job | cargo | cargo; then job | cargo |
| wrong of 5 | 2 | 1 | 1 | 0 | 0 | 0 | 0 |
| innocents ended | 2 | 1 | 1 | 0 | 0 | 0 | 0 |

## THE LAST TABLE: six candidates, the waiting and the sums of the kernel in all of them

The kernel's own choice was held against the last column in every cell, both steps.

### Our 28

| case (MB) | (g) | (g+since) | (g2) | (g), groups | (g+since), groups | (g2), groups |
|---|---|---|---|---|---|---|
| shell, one hog of 800, an editor | hog | hog | hog | hog | hog | hog |
| shell, a hog of 490, ten jobs of 51 | hog | hog | hog | hog | hog | hog |
| shell, two hogs of 500, an editor | hog | hog | hog | hog | hog | hog |
| shell, a hog that is a copy of it (a subshell) | subshell | subshell | subshell | subshell | subshell | subshell |
| build: rustc 700 and 200 | rustc | rustc | rustc | rustc | rustc | rustc |
| build: eight rustc of 200 | rustc | rustc | rustc | rustc | rustc | rustc |
| build: 1,525, 800, 800 | rustc | rustc | rustc | rustc | rustc | rustc |
| build: ten cc of 90 under make, an editor of 100 | 10 cc | 10 cc | 10 cc | 10 cc | 10 cc | 10 cc |
| chain of eight, 512 to 8 and 9 | own64, own32, own16, own8, own9 | own64, own32, own16, own8, own9 | own64, own32, own16, own8, own9 | own64, own32, own16, own8, own9 | own64, own32, own16, own8, own9 | own64, own32, own16, own8, own9 |
| parent of 64, its forked child 800 | child | child | child | child | child | child |
| family of 13 sharing 300, cargo 40 | 13 family | 13 family | 13 family | 13 family | 13 family | 13 family |
| swarm of twelve 34, copies of one, cargo 40 | 13 swarm | 13 swarm | 13 swarm | 13 swarm | 13 swarm | 13 swarm |
| swarm of twelve 34, each its own program, cargo 40 | 12 swarm | 12 swarm | 12 swarm | 12 swarm | 12 swarm | 12 swarm |
| twelve jobs of 34 and cargo 40, all typed in one shell | cargo | cargo | cargo | cargo | cargo | cargo |
| a shell in the shell, there twelve jobs of 34, cargo 40 | cargo, 12 job | cargo, 12 job | cargo, 12 job | cargo | cargo | cargo |
| a shell in the shell, there a hog of 600 and an editor | hog | hog | hog | hog | hog | hog |
| an editor of 300, its server (a child) of 800 | server | server | server | server | server | server |
| hog of 1,100 with eleven idle copies, cargo 280 | 12 hog | 12 hog | 12 hog | 12 hog | 12 hog | 12 hog |
| hog of 1,000, its helper forked twice | 2 hog | 2 hog | 2 hog | 2 hog | 2 hog | 2 hog |
| hog of 1,200 whose parent died of a fault | hog | hog | hog | hog | hog | hog |
| nine orphans of 120, an editor of 100 | bee | bee | bee | bee | bee | bee |
| a copy of a hog of 800 has ended, not swept | hog | hog | hog | hog | hog | hog |
| 300 of a file mapped by one, cargo 200 | mapper | mapper | mapper | mapper | mapper | mapper |
| server of 64 with ten workers of 100, an editor of 120 | 11 server | 11 server | 11 server | 11 server | 11 server | 11 server |
| just under F: subshell of 127, an editor of 100 | subshell | subshell | subshell | subshell | subshell | subshell |
| just under F: hog of 127, an editor of 100 | hog | hog | hog | hog | hog | hog |
| hog of 500 gives its child 505, an editor | offer | offer | offer | offer | offer | offer |
| the typed program is the hog: 700, two children of 60 | hog, 2 child | hog, 2 child | hog, 2 child | hog, 2 child | hog, 2 child | hog, 2 child |
| wrong of 28 | 0 | 0 | 0 | 0 | 0 | 0 |
| innocents ended | 0 | 0 | 0 | 0 | 0 | 0 |

### The fresh reader's 22

| case (MB) | (g) | (g+since) | (g2) | (g), groups | (g+since), groups | (g2), groups |
|---|---|---|---|---|---|---|
| 01 a build of 111 programs, 3 at once, one of 3,050 | big | big | big | big | big | big |
| 02 a linker of 1,200 under one of three rustc | ld | ld | ld | ld | ld | ld |
| 03 a server of 400, and a loop in ( ) that started six jobs of 90 | 6 job | 6 job | 6 job | 6 job | 6 job | 6 job |
| 04 a database of 900 that has run all day, a build of twelve cc of 100 | 12 cc | 12 cc | 12 cc | 12 cc | 12 cc | 12 cc |
| 05 a browser, its zygote, five tabs, one of 700 | bad | bad | bad | bad | bad | bad |
| 06 a web server of 400 loaded before it forked, six workers of 10, one leaks 600 | leak | leak | leak | leak | leak | leak |
| 07 the same, the leak is at 380 | leak | leak | leak | leak | leak | leak |
| 08 a database: 600 of shared memory, ten backends of 20, an editor of 200 | 11 pg | 11 pg | 11 pg | 11 pg | 11 pg | 11 pg |
| 09 a server of 500 whose starter has exited, a build of five rustc of 200 | rustc | rustc | rustc | rustc | rustc | rustc |
| 10 three windows of a terminal server: an editor of 150, six cc of 110, a database of 300 | 6 cc | 6 cc | 6 cc | 6 cc | 6 cc | 6 cc |
| 11 an editor of 100 with its helpers: 127, 120, 60, 5 (just under F) | lsp, ts, lint, git | lsp, ts, lint, git | lsp, ts, lint, git | lsp, ts, lint, git | lsp, ts, lint, git | lsp, ts, lint, git |
| 12 the same, the first helper holds 130 (just over F) | lsp | lsp | lsp | lsp | lsp | lsp |
| 13 an editor of 600 and its language server of 550 | **WRONG** editor, lsp | **WRONG** editor, lsp | lsp | **WRONG** editor, lsp | **WRONG** editor, lsp | lsp |
| 14 the typed program is a notebook server of 140 (over F) with three notebooks: 139, 60, 40 | **WRONG** train, notes, draft | **WRONG** train, notes, draft | train | train | train | train |
| 15 the same, the server holds 120 (under F) | train | train | train | train | train | train |
| 16 make itself is what was typed: twelve cc of 110 | cc | cc | cc | cc | cc | cc |
| 17 ten programs of 100 whose starter has exited, a build of three rustc of 110 | **WRONG** 3 rustc | **WRONG** 3 rustc | **WRONG** 3 rustc | **WRONG** 3 rustc | **WRONG** 3 rustc | **WRONG** 3 rustc |
| 18 four services under one starter: 300, 200, 60 and a leak of 320 | leak | leak | leak | leak | leak | leak |
| 19 a test that forks itself three times, 300 each, beside a rustc of 400 | 4 test | 4 test | 4 test | 4 test | 4 test | 4 test |
| 20 a person's python of 700 with hours of data starts a solver of 650 | **WRONG** python, solver | **WRONG** python, solver | solver | **WRONG** python, solver | **WRONG** python, solver | solver |
| 21 make started from within an editor of 60: ten cc of 100 | 10 cc | 10 cc | 10 cc | 10 cc | 10 cc | 10 cc |
| 22 a shell in the shell: an editor of 90, a server of 100, a watcher of 70, a script of 125 | **WRONG** editor, server, watch, script | **WRONG** editor, server, watch, script | **WRONG** editor, server, watch, script | script | script | script |
| wrong of 22 | 5 | 5 | 2 | 3 | 3 | 1 |
| innocents ended | 10 | 10 | 6 | 5 | 5 | 3 |

### The harness writer's 16

| case (MB) | (g) | (g+since) | (g2) | (g), groups | (g+since), groups | (g2), groups |
|---|---|---|---|---|---|---|
| R1 a kernel build at its peak: cargo 300, rustc 3,050, two small ones, an editor 60 | rustc | rustc | rustc | rustc | rustc | rustc |
| R2 linking: rustc 1,500 waits for cc, whose ld has 900 | rustc, cc, ld | rustc, cc, ld | ld | rustc, cc, ld | rustc, cc, ld | ld |
| R3 a database of 400 kept running, a test runner with eight jobs of 60 | 8 job | 8 job | 8 job | 8 job | 8 job | 8 job |
| R4 a browser of 250 with ten forked tabs of 40, one tab runs to 500, an editor 200 | wild | wild | wild | wild | wild | wild |
| R5 the same browser, the wild tab at 240 | wild | wild | wild | wild | wild | wild |
| R6 a database master with 500 shared, eight backends of 10, one query of 450, an editor 300 | query | query | query | query | query | query |
| R7 a store of 900 saves through a forked copy while 540 of it are rewritten | save | save | save | save | save | save |
| R8 python with 600 loaded and three forked workers of 90, an editor 200 | py, 3 pyworker | py, 3 pyworker | py, 3 pyworker | py, 3 pyworker | py, 3 pyworker | py, 3 pyworker |
| R9 a debugger of 350 with the program it debugs, 300 and growing | **WRONG** gdb, app | **WRONG** gdb, app | app | **WRONG** gdb, app | **WRONG** gdb, app | app |
| R10 a launcher starts a tool of 700 and is gone, a file server 120 | tool | tool | tool | tool | tool | tool |
| R11 an editor of 500 with a terminal in it, there cargo 50 and two rustc of 150 | **WRONG** editor, esh, cargo, 2 rustc | **WRONG** editor, esh, cargo, 2 rustc | rustc | **WRONG** editor, esh, cargo, 2 rustc | **WRONG** editor, esh, cargo, 2 rustc | rustc |
| R12 an editor of 150, its language server 1,200 which runs cargo 60 and rustc 340 | lsp, cargo, rustc | lsp, cargo, rustc | rustc | lsp, cargo, rustc | lsp, cargo, rustc | rustc |
| R13 tmux gone to the background with three shells: vim 60; cargo 150, rustc 3 x 150; node 120 | rustc | rustc | rustc | rustc | rustc | rustc |
| R14 xargs with eight converters of 45, an editor 100 | 8 conv | 8 conv | 8 conv | 8 conv | 8 conv | 8 conv |
| R15 a server of 200 whose first process has gone: five copies of 60 and one of 400 stay | runaway | runaway | runaway | runaway | runaway | runaway |
| R16 make in make: three cc of 200 deep down, a test server 150 beside | cc | cc | cc | cc | cc | cc |
| wrong of 16 | 2 | 2 | 0 | 2 | 2 | 0 |
| innocents ended | 3 | 3 | 0 | 3 | 3 | 0 |

## Two shortages within the minute (SR11044)

The whole rest at the second shortage (0), or first the part that gives 128 MB alone (1: once, 2: twice). By `oom::again`, host.

```
ours: wrong/innocents after two shortages: all the rest 2/19, one part spared 2/19
fresh: wrong/innocents after two shortages: all the rest 5/38, one part spared 5/38
R11 an editor of 500 with a terminal in it, there cargo 50 and two rustc of 150 | WRONG rustc; then editor,esh,cargo,rustc | rustc; then rustc
harness: wrong/innocents after two shortages: all the rest 3/42, one part spared 2/40
parts that may go alone=0, an editor starts a hog of 600: helper,helper,helper,helper; then editor,hog
parts that may go alone=0, an editor has cargo and two rustc of 150 in its terminal: rustc; then editor,esh,cargo,rustc
parts that may go alone=0, an editor starts four helpers again for ever: helper,helper,helper,helper; then editor,helper,helper,helper,helper
parts that may go alone=1, an editor starts a hog of 600: helper,helper,helper,helper; then hog
parts that may go alone=1, an editor has cargo and two rustc of 150 in its terminal: rustc; then rustc
parts that may go alone=1, an editor starts four helpers again for ever: helper,helper,helper,helper; then helper,helper,helper,helper; then editor,helper,helper,helper,helper
parts that may go alone=2, an editor starts a hog of 600: helper,helper,helper,helper; then hog
parts that may go alone=2, an editor has cargo and two rustc of 150 in its terminal: rustc; then rustc
parts that may go alone=2, an editor starts four helpers again for ever: helper,helper,helper,helper; then helper,helper,helper,helper; then helper,helper,helper,helper; then editor,helper,helper,helper,helper
```
