# Who ends when Linux programs have no memory left: the rules, by table

A choice to be judged, not built: the kernel still picks by `Books::share`. Each cell was run on the host, over the kernel's own address
spaces, forks, page tables and ending (`unaos/crates/linuxmem-host/src/victim.rs`, test `victims_table`). No boot ran it.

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

## The table

A cell says what ended, in order, and what came back. **WRONG**: somebody a person would keep was ended while one they would let go was still
there. Whom a person would let go is my judgement, in the `may` list of each case.

| case (MB) | (a) | (b) | (c) | (d) |
|---|---|---|---|---|
| shell, one hog of 800, an editor | hog: 803 MB | hog: 803 MB | hog: 803 MB | hog: 803 MB |
| shell, a hog of 490, ten jobs of 51 | hog: 491 MB | hog: 491 MB | hog: 491 MB | hog: 491 MB |
| shell, two hogs of 500, an editor | hog: 501 MB | hog: 501 MB | hog: 501 MB | hog: 501 MB |
| shell, a hog that is a copy of it (a subshell) | subshell: 702 MB | subshell: 702 MB | **WRONG** sh, subshell: 704 MB | subshell: 702 MB |
| build: rustc 700 and 200 | rustc: 702 MB | rustc: 702 MB | rustc: 702 MB | rustc: 702 MB |
| build: eight rustc of 200 | rustc: 200 MB | rustc: 200 MB | rustc: 200 MB | rustc: 200 MB |
| build: 1,525, 800, 800 | rustc: 1530 MB | rustc: 1530 MB | rustc: 1530 MB | rustc: 1530 MB |
| build: ten cc of 90 under make, an editor of 100 | **WRONG** editor; then cc: 190 MB, 2 asks | make, 10 cc: 908 MB | **WRONG** editor; then cc: 190 MB, 2 asks | make, 10 cc: 908 MB |
| chain of eight, 512 to 8 and 9 | own512: 514 MB | own64, own32, own16, own8, own9: 129 MB | own512: 514 MB | own64, own32, own16, own8, own9: 129 MB |
| parent of 64, its forked child 800 | child: 803 MB | child: 803 MB | **WRONG** parent, child: 867 MB | child: 803 MB |
| family of 13 sharing 300, cargo 40 | **WRONG** cargo; then sh; then family: 350 MB, 15 asks | 13 family: 308 MB | 13 family: 308 MB | 13 family: 308 MB |
| swarm of twelve 34, copies of one, cargo 40 | **WRONG** cargo; then swarm: 142 MB, 4 asks | 13 swarm: 409 MB | 13 swarm: 409 MB | 13 swarm: 409 MB |
| swarm of twelve 34, each its own program, cargo 40 | **WRONG** cargo; then swarm: 142 MB, 4 asks | 13 swarm: 409 MB | **WRONG** cargo; then swarm: 142 MB, 4 asks | 13 swarm: 409 MB |
| twelve jobs of 34 and cargo 40, all typed in one shell | cargo; then job: 142 MB, 4 asks | **WRONG** sh, cargo, 12 job: 451 MB | cargo; then job: 142 MB, 4 asks | cargo; then job: 142 MB, 4 asks |
| a shell in the shell, there twelve jobs of 34, cargo 40 | cargo; then job: 142 MB, 4 asks | **WRONG** sh2, cargo, 12 job: 451 MB | cargo; then job: 142 MB, 4 asks | **WRONG** sh2, cargo, 12 job: 451 MB |
| a shell in the shell, there a hog of 600 and an editor | hog: 602 MB | hog: 602 MB | hog: 602 MB | hog: 602 MB |
| an editor of 300, its server (a child) of 800 | server: 803 MB | server: 803 MB | server: 803 MB | server: 803 MB |
| hog of 1,100 with eleven idle copies, cargo 280 | **WRONG** cargo: 281 MB | 12 hog: 1128 MB | 12 hog: 1128 MB | 12 hog: 1128 MB |
| hog of 1,000, its helper forked twice | **WRONG** editor; then sh; then hog: 1038 MB, 4 asks | **WRONG** sh, editor, 2 hog: 1038 MB | 2 hog: 1005 MB | 2 hog: 1005 MB |
| hog of 1,200 whose parent died of a fault | hog: 1204 MB | hog: 1204 MB | hog: 1204 MB | hog: 1204 MB |
| nine orphans of 120, an editor of 100 | bee: 240 MB, 2 asks | **WRONG** sh, editor, 9 bee: 1186 MB | bee: 240 MB, 2 asks | bee: 240 MB, 2 asks |
| a copy of a hog of 800 has ended, not swept | **WRONG** editor; then hog: 905 MB, 2 asks | hog: 804 MB | hog: 804 MB | hog: 804 MB |
| 300 of a file mapped by one, cargo 200 | mapper: 300 MB | mapper: 300 MB | mapper: 300 MB | mapper: 300 MB |
| server of 64 with ten workers of 100, an editor of 120 | **WRONG** editor; then server: 221 MB, 2 asks | 11 server: 1069 MB | 11 server: 1069 MB | 11 server: 1069 MB |
| just under F: subshell of 127, an editor of 100 | subshell; then editor: 227 MB, 2 asks | **WRONG** sh, subshell, editor: 229 MB | **WRONG** sh, subshell: 129 MB | subshell; then editor: 227 MB, 2 asks |
| just under F: hog of 127, an editor of 100 | hog; then editor: 227 MB, 2 asks | **WRONG** sh, hog, editor: 229 MB | hog; then editor: 227 MB, 2 asks | hog; then editor: 227 MB, 2 asks |
| hog of 500 gives its child 505, an editor | offer: 506 MB | offer: 506 MB | offer: 506 MB | offer: 506 MB |
| the typed program is the hog: 700, two children of 60 | hog: 702 MB | hog, 2 child: 823 MB | hog: 702 MB | hog, 2 child: 823 MB |
| wrong cells of 28 | 8 | 6 | 5 | 1 |

One file mapped five times on an idle machine is not a row, because no rule should be asked: test f26, nobody ends.

## How far to trust it

* I wrote (d) with these cases in view, so its count flatters it. Cases from somebody else are the test it has not had.
* After the first run (25 cases; wrong: 10, 5, 6, 2) I changed what counts as wrong: ending somebody after every guilty one had gone no
  longer does. That took the two "just under F" rows off (a) and one each off (c) and (d). I also added three cases: the two with a shell in
  the shell, and the editor with its server. One of them is the wrong cell of (d).
* Only sizes at the moment of the choice are tried: no program grows, and no second program asks while the first one ends.

## The pick: (d)

* **Its wrong cell:** a shell started in the shell, with twelve jobs of 34 and a cargo of 40. All of them end with the inner shell. No job is
  large, so the rule cannot tell that shell from the parent of a swarm. The outer shell lives, and the person has a prompt.
* **Its cost in sense:** a build of ten cc of 90 ends whole, with make. A chain of wrappers loses its tail of 129 MB, not its largest link.
* (c) is simpler. It ends the first shell together with a subshell that is a hog, and small programs beside a swarm of separate ones.

## Time

The walk over all pages took up to 93 ms on the host, over the target of 10 ms. The choice from ready sums took 43 us. So (d) needs books
that are kept as pages come and go. This is a plan that nothing has run:

* A private frame is never in two units, because `execve` begins with an empty space (the test asserts it in every cell). One count for each
  unit, up when a frame is taken and down when its last holder leaves, is exact for those.
* What a copy holds by itself would be the frames it took since its fork. That misses frames that become its own when the others leave.
* File pages mapped by one unit only have no such count yet. This is the open part.
