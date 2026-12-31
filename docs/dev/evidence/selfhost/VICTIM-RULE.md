# Who ends when Linux programs have no memory left: the rules, by table

A choice to be judged, not built: the kernel still picks by `Books::share`. Each cell was run on the host, over the kernel's own address
spaces, forks, page tables and ending (`unaos/crates/linuxmem-host/src/victim.rs`, tests `victims_*`). No boot ran it.

## The words

* **Unit:** a program and its forks that have not called `execve`. `execve` starts a new one. The kernel does not record it yet.
* **What comes back:** frames held by nobody else but the cache of files, with page tables and the charge on the kernel heap. Nothing is
  divided. A program that has ended and still holds memory is in the sums.
* **F:** 128 MB, a quarter of the reserve. A rule is asked again until that much has come back.
* A program whose parent has ended hangs under the first program of the run. Its unit stays under the nearest unit before it that still lives.

## The rules

* **(a)** The one program whose end by itself gives the most.
* **(b)** From the first program down into the largest branch, while the branch holds at least what its top holds by itself, and F. That branch ends.
* **(c)** The largest unit ends.
* **(d)** As (b), over units. The first unit is left for a smaller branch too, unless it holds F itself. If one forked copy holds more by
  itself than the rest of its unit without the copies, and F (in the first unit: any amount), that copy ends alone.
* **(e)** is (d) with the four changes that the second reader named (`cloud-read/advmem2/REPORT-2.md`):
  1. The top of the branch that would end is spared, once, if what hangs under it gives F and at least what the top holds. A top that is
     picked again ends too: else a starter makes its swarm for ever.
  2. A fork that has started a program is a node of its own, with what it started under it: a loop in `( )` is not the shell.
  3. It is asked again only when a page is still lacking, not until F is back. The other four are asked until F is back.
  4. It reads the books (`holders.rs`) alone: no process's lock, no walk, no allocation of the kernel's.

## The table: my cases

A cell says what ended, in order, and what came back. **WRONG**: somebody a person would keep was ended while one they would let go was still
there. Whom a person would let go is my judgement, in the `may` list of each case.

| case (MB) | (a) | (b) | (c) | (d) | (e) |
|---|---|---|---|---|---|
| shell, one hog of 800, an editor | hog: 803 | hog: 803 | hog: 803 | hog: 803 | hog: 803 |
| shell, a hog of 490, ten jobs of 51 | hog: 491 | hog: 491 | hog: 491 | hog: 491 | hog: 491 |
| shell, two hogs of 500, an editor | hog: 501 | hog: 501 | hog: 501 | hog: 501 | hog: 501 |
| shell, a hog that is a copy of it (a subshell) | subshell: 702 | subshell: 702 | **WRONG** sh, subshell: 704 | subshell: 702 | subshell: 702 |
| build: rustc 700 and 200 | rustc: 702 | rustc: 702 | rustc: 702 | rustc: 702 | rustc: 702 |
| build: eight rustc of 200 | rustc: 200 | rustc: 200 | rustc: 200 | rustc: 200 | rustc: 200 |
| build: 1,525, 800, 800 | rustc: 1530 | rustc: 1530 | rustc: 1530 | rustc: 1530 | rustc: 1530 |
| build: ten cc of 90 under make, an editor of 100 | **WRONG** editor; then cc: 190, 2 asks | make, 10 cc: 908 | **WRONG** editor; then cc: 190, 2 asks | make, 10 cc: 908 | 10 cc: 903 |
| chain of eight, 512 to 8 and 9 | own512: 514 | own64, own32, own16, own8, own9: 129 | own512: 514 | own64, own32, own16, own8, own9: 129 | own64, own32, own16, own8, own9: 129 |
| parent of 64, its forked child 800 | child: 803 | child: 803 | **WRONG** parent, child: 867 | child: 803 | child: 803 |
| family of 13 sharing 300, cargo 40 | **WRONG** cargo; then sh; then family: 350, 15 asks | 13 family: 308 | 13 family: 308 | 13 family: 308 | 13 family: 308 |
| swarm of twelve 34, copies of one, cargo 40 | **WRONG** cargo; then swarm: 142, 4 asks | 13 swarm: 409 | 13 swarm: 409 | 13 swarm: 409 | 13 swarm: 409 |
| swarm of twelve 34, each its own program, cargo 40 | **WRONG** cargo; then swarm: 142, 4 asks | 13 swarm: 409 | **WRONG** cargo; then swarm: 142, 4 asks | 13 swarm: 409 | 12 swarm: 409 |
| twelve jobs of 34 and cargo 40, all typed in one shell | cargo; then job: 142, 4 asks | **WRONG** sh, cargo, 12 job: 451 | cargo; then job: 142, 4 asks | cargo; then job: 142, 4 asks | cargo: 40 |
| a shell in the shell, there twelve jobs of 34, cargo 40 | cargo; then job: 142, 4 asks | **WRONG** sh2, cargo, 12 job: 451 | cargo; then job: 142, 4 asks | **WRONG** sh2, cargo, 12 job: 451 | cargo, 12 job: 449 |
| a shell in the shell, there a hog of 600 and an editor | hog: 602 | hog: 602 | hog: 602 | hog: 602 | hog: 602 |
| an editor of 300, its server (a child) of 800 | server: 803 | server: 803 | server: 803 | server: 803 | server: 803 |
| hog of 1,100 with eleven idle copies, cargo 280 | **WRONG** cargo: 281 | 12 hog: 1128 | 12 hog: 1128 | 12 hog: 1128 | 12 hog: 1128 |
| hog of 1,000, its helper forked twice | **WRONG** editor; then sh; then hog: 1038, 4 asks | **WRONG** sh, editor, 2 hog: 1038 | 2 hog: 1005 | 2 hog: 1005 | 2 hog: 1005 |
| hog of 1,200 whose parent died of a fault | hog: 1204 | hog: 1204 | hog: 1204 | hog: 1204 | hog: 1204 |
| nine orphans of 120, an editor of 100 | bee: 240, 2 asks | **WRONG** sh, editor, 9 bee: 1186 | bee: 240, 2 asks | bee: 240, 2 asks | bee: 120 |
| a copy of a hog of 800 has ended, not swept | **WRONG** editor; then hog: 905, 2 asks | hog: 804 | hog: 804 | hog: 804 | hog: 804 |
| 300 of a file mapped by one, cargo 200 | mapper: 300 | mapper: 300 | mapper: 300 | mapper: 300 | mapper: 300 |
| server of 64 with ten workers of 100, an editor of 120 | **WRONG** editor; then server: 221, 2 asks | 11 server: 1069 | 11 server: 1069 | 11 server: 1069 | 11 server: 1069 |
| just under F: subshell of 127, an editor of 100 | subshell; then editor: 227, 2 asks | **WRONG** sh, subshell, editor: 229 | **WRONG** sh, subshell: 129 | subshell; then editor: 227, 2 asks | subshell: 127 |
| just under F: hog of 127, an editor of 100 | hog; then editor: 227, 2 asks | **WRONG** sh, hog, editor: 229 | hog; then editor: 227, 2 asks | hog; then editor: 227, 2 asks | hog: 127 |
| hog of 500 gives its child 505, an editor | offer: 506 | offer: 506 | offer: 506 | offer: 506 | offer: 506 |
| the typed program is the hog: 700, two children of 60 | hog: 702 | hog, 2 child: 823 | hog: 702 | hog, 2 child: 823 | hog, 2 child: 823 |
| wrong cells of 28 | 8 | 6 | 5 | 1 | 0 |
| programs ended that a person would keep | 12 | 10 | 6 | 3 | 0 |
| wrong cells when each is asked once | 8 | 6 | 5 | 1 | 0 |

## The table: the second reader's cases

They were written down with who may go before any rule ran on them (`b382fa176`), and are in the test as that file has them. (e) was made
by the same reader after seeing the cells of (a) to (d), so its number here is not a blind one either.

| case (MB) | (a) | (b) | (c) | (d) | (e) |
|---|---|---|---|---|---|
| 01 a build of 111 programs, 3 at once, one of 3,050 | big: 3061 | big: 3061 | big: 3061 | big: 3061 | big: 3061 |
| 02 a linker of 1,200 under one of three rustc | ld: 1204 | ld: 1204 | ld: 1204 | ld: 1204 | ld: 1204 |
| 03 a server of 400, and a loop in ( ) that started six jobs of 90 | **WRONG** server: 401 | loop, 6 job: 542 | **WRONG** server: 401 | **WRONG** server: 401 | 6 job: 542 |
| 04 a database of 900 that has run all day, a build of twelve cc of 100 | **WRONG** db: 903 | make, 12 cc: 1209 | **WRONG** db: 903 | make, 12 cc: 1209 | 12 cc: 1204 |
| 05 a browser, its zygote, five tabs, one of 700 | bad: 702 | bad: 702 | **WRONG** zygote, 4 tab, bad: 1084 | bad: 702 | bad: 702 |
| 06 a web server of 400 loaded before it forked, six workers of 10, one leaks 600 | leak: 603 | leak: 603 | **WRONG** web, 5 w, leak: 1058 | leak: 603 | leak: 603 |
| 07 the same, the leak is at 380 | leak: 382 | **WRONG** web, 5 w, leak: 838 | **WRONG** web, 5 w, leak: 838 | **WRONG** web, 5 w, leak: 838 | **WRONG** web, 5 w, leak: 838 |
| 08 a database: 600 of shared memory, ten backends of 20, an editor of 200 | **WRONG** editor: 200 | 11 pg: 855 | 11 pg: 855 | 11 pg: 855 | 11 pg: 855 |
| 09 a server of 500 whose starter has exited, a build of five rustc of 200 | **WRONG** server: 501 | rustc: 200 | **WRONG** server: 501 | rustc: 200 | rustc: 200 |
| 10 three windows of a terminal server: an editor of 150, six cc of 110, a database of 300 | **WRONG** db: 301 | make, 6 cc: 667 | **WRONG** db: 301 | make, 6 cc: 667 | 6 cc: 662 |
| 11 an editor of 100 with its helpers: 127, 120, 60, 5 (just under F) | lsp; then ts: 247, 2 asks | **WRONG** editor, lsp, ts, lint, git: 413 | lsp; then ts: 247, 2 asks | **WRONG** editor, lsp, ts, lint, git: 413 | lsp, ts, lint, git: 313 |
| 12 the same, the first helper holds 130 (just over F) | lsp: 130 | lsp: 130 | lsp: 130 | lsp: 130 | lsp: 130 |
| 13 an editor of 600 and its language server of 550 | **WRONG** editor: 602 | **WRONG** editor, lsp: 1154 | **WRONG** editor: 602 | **WRONG** editor, lsp: 1154 | **WRONG** editor, lsp: 1154 |
| 14 the typed program is a notebook server of 140 (over F) with three notebooks: 139, 60, 40 | **WRONG** notebook: 140 | **WRONG** notebook, train, notes, draft: 380 | **WRONG** notebook: 140 | **WRONG** notebook, train, notes, draft: 380 | **WRONG** train, notes, draft: 239 |
| 15 the same, the server holds 120 (under F) | train: 139 | train: 139 | train: 139 | train: 139 | train: 139 |
| 16 make itself is what was typed: twelve cc of 110 | cc: 220, 2 asks | **WRONG** make, 12 cc: 1328 | cc: 220, 2 asks | cc: 220, 2 asks | cc: 110 |
| 17 ten programs of 100 whose starter has exited, a build of three rustc of 110 | **WRONG** rustc: 220, 2 asks | **WRONG** cargo, 3 rustc: 391 | **WRONG** rustc: 220, 2 asks | **WRONG** cargo, 3 rustc: 391 | **WRONG** 3 rustc: 331 |
| 18 four services under one starter: 300, 200, 60 and a leak of 320 | leak: 321 | leak: 321 | leak: 321 | leak: 321 | leak: 321 |
| 19 a test that forks itself three times, 300 each, beside a rustc of 400 | **WRONG** rustc: 401 | test: 301 | 4 test: 1206 | test: 301 | test: 301 |
| 20 a person's python of 700 with hours of data starts a solver of 650 | **WRONG** python: 702 | **WRONG** python, solver: 1355 | **WRONG** python: 702 | **WRONG** python, solver: 1355 | **WRONG** python, solver: 1355 |
| 21 make started from within an editor of 60: ten cc of 100 | cc: 200, 2 asks | make, 10 cc: 1009 | cc: 200, 2 asks | make, 10 cc: 1009 | 10 cc: 1004 |
| 22 a shell in the shell: an editor of 90, a server of 100, a watcher of 70, a script of 125 | script; then server: 225, 2 asks | **WRONG** bash, editor, server, watch, script: 389 | script; then server: 225, 2 asks | **WRONG** bash, editor, server, watch, script: 389 | **WRONG** editor, server, watch, script: 386 |
| wrong cells of 22 | 10 | 8 | 11 | 8 | 6 |
| programs ended that a person would keep | 12 | 21 | 27 | 21 | 16 |
| wrong cells when each is asked once | 10 | 8 | 11 | 8 | 6 |

| all 50 | (a) | (b) | (c) | (d) | (e) |
|---|---|---|---|---|---|
| wrong cells | 18 | 14 | 16 | 9 | **6** |
| programs ended that a person would keep | 24 | 31 | 33 | 24 | **16** |

Asked once each, as the kernel asks, (a) to (d) have the same wrong cells.

One file mapped five times on an idle machine is not a row, because no rule should be asked: test f26, nobody ends.

## How far to trust it

* I wrote (d) with my cases in view, so its count there flatters it. The reader's cases showed by how much.
* After the first run (25 cases; wrong: 10, 5, 6, 2) I changed what counts as wrong: ending somebody after every guilty one had gone no
  longer does. That took the two "just under F" rows off (a) and one each off (c) and (d). I also added three cases: the two with a shell in
  the shell, and the editor with its server. One of them is the wrong cell of (d).
* Only sizes at the moment of the choice are tried: no program grows, and no second program asks while the first one ends.

## The pick: (e), not built

(d), my first pick, was wrong once on my cases and eight times on the reader's, level with (b). (e) is wrong in none of mine and six of
theirs.

**What (e) does not know.** A person should be able to find this list:
* A child a little smaller than its parent, both large: they end together, and the parent may be the one with the work (13, 20).
* A worker that leaks, while it still holds less than what its server had loaded before it forked: the server ends with all its workers (07).
* A swarm whose starter has exited, beside a build: each of the swarm is small by itself, and the build ends (17).
* A server that a person typed, its largest child just under it: all its children end, not the one (14).
* Several programs of like size typed in an inner shell: all of them end, the shell stays (22, and the twelve jobs in my list).
* Programs typed one by one in ONE shell are nobody's swarm: the largest ends first, whatever it is. That is a promise, with a test of its own.

**The constant, 128 MB.** With F at 1, 16, 32, 64 or 112 MB, (e) has 5 wrong cells of 50; at 128 to 256, 6; at 384, 9. So it does not
decide who is right. It decides how much one ending gives: at 32 MB and less the first ending gives less than 128 MB in 18 cells of 50, at
128 in 5, and a swarm goes one by one while it is made again. 128 MB is a quarter of the reserve, where the memory card speaks too.

**One megabyte beside it.** An editor of 100 with helpers of N, 120, 60 and 5: with N up to 127 all four helpers end, from 128 on the largest
alone. The editor stays on both sides (`victims_an_editor_is_not_lost_for_a_megabyte`, N from 100 to 140); under (d) it ended up to 127. The
other edge is no constant: a child that holds as much as its parent ends alone, one that holds a little less does not (13, 14, 20).

## Time

The sums are ready at any moment since SR10976 (`holders.rs`, DESIGN-USERMEM.md). In each cell of the table the test takes them from there and
from a walk over all pages, and they must be the same. The walk took up to 115 ms on the host, the whole choice of (e) 0.06 ms. A sum
over a full table of 4,096 sets takes 2 us. What is missing in the kernel for (e): who forked a process that has not called `execve` since, whether it has started a program, and which top was spared.
