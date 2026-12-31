# Who ends when Linux programs have no memory left

BUILT and switched on (LEDGER SR11028): `linuxabi/choice.rs` is the choice, `oom.rs` asks, waits, marks and ends. Both readers said to build (g)
with changes; the last table below decided between them, by a rule that was fixed before it was printed. Host runs over the kernel's own files;
no boot has run it. What each candidate did in each case is kept apart, in `runs/`.

## The rule

1. **Node:** a program and its forks that have not called `execve`. A fork that has started a program is a node of its own. The kernel keeps
   that apart from the parent it shows to programs, which changes when a parent ends.
2. **What comes back:** frames that only those who end hold, the cache of files being nobody, and their page tables. The kernel heap does not
   come back as pages and is not counted. A program that is ending already is not chosen and is in no sum; what somebody shares with it alone is.
3. **The branch:** from the first program down into the largest branch, while that holds at least what its top holds by itself, and F.
   F is 128 MB. One copy that holds F and twice what any other copy of its node does ends alone.
4. **Two steps:** first the deepest part of the branch that gives F. What is left of the branch is remembered for a minute, and the
   minute slides: each choice that leaves a rest begins it anew, and so does memory that comes back (it is a judgement, not measured). So a program that starts a
   helper every 50 s comes to its end too. When a page is lacking again the choice is made anew, among all. The rest goes only if
   everyone whom the new choice names is of the rest, or was forked by one of it since. If those named give F by themselves they go alone, once, and the
   others stay remembered (SR11044); the next time the whole rest goes. When the new choice names anybody else,
   that one goes by the ordinary rule, and the old rest is forgotten (SR11034). The rest does not go when the first part gave nothing for a fault of
   its own, and one run remembers nothing of another (SR11033). The last table
   stops after the first part; the one after it is of this step.
5. **Process groups:** what hangs under one program and holds as much as it is no swarm when it is of several process groups. When no
   single branch there gives F, the largest group ends alone and nobody is next. When one does, it is chosen as in 4, and only what is of its own
   group can be next (SR11039). A program sets its own group and that of its children until they call `execve`, no others' (SR11037).
   Today a shell gives its jobs no groups, because the terminal does not answer its question (`JOBCONTROL-NEED.md`): until it does, the column of the
   table that counts for typed jobs is "(g2)" without groups.
6. **The first program:** its end is the end of the run. While it holds less than F, the largest of its branches and of its own copies goes,
   however small, also when there is no branch (SR11035). It holds what does not come back when all of its copies end: what it shares with them is its
   own, what each has alone is not. A server of 300 with six copies that share it holds 300, and no small helper ends for it: the run does.
   **A child of `vfork`** runs in its maker's memory until it calls `execve` (SR11048). The two are one here: the memory is its maker's and is counted
   once. The child is never asked for by itself, for its end gives nothing, and it ends with its maker in the one step, or the pages would not come
   back. The space is not given back while the child still runs in it. A maker that has ended already, by a `kill` it may be, is not on its way
   as long as such a child lives: then the child stands for the memory and can be chosen at once.
7. **Waiting:** nobody is chosen while a page is on its way back. 31 s for each program that ends, longer while it writes its files home. Two
   choices that come to nothing are the disk's fault: then whoever asks ends alone, and the terminal says so. A program that somebody killed, or that
   ended by itself, is no choice, however long it is stuck (SR11036). Whoever asks waits 30 s at a time and begins again 3 times, 10 times while files
   are written, as long as anything is ending; after that, about 2 minutes or 5.5, it ends itself, though nobody chose it.

The question whether memory is coming, the choice, the marks and the memory of the rest are one masked step under the lock `REST` (`oom.rs`); all marks
of one choice are set in one hold of `TABLE`, the process table's lock, under which `register` lets a fork in or refuses it (SR11038).
On a machine without a frame pool there are no books, and the program with the largest share ends, as before.

## The last table

Wrong cells / innocents ended. Wrong: somebody a person would keep was ended while one they would let go was still there; whom a person would let go
was written down by the author of each set before a rule ran on it. Points 2 and 7 are in every column. "(g+since)": a spared top goes only for
what it has started since. "(g2)": two steps instead of sparing the top.

| set | (g) | (g+since) | (g2) | (g), groups | (g+since), groups | (g2), groups |
|---|---|---|---|---|---|---|
| our 28 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 | 0/0 |
| fresh 22 | 5/10 | 5/10 | 2/6 | 3/5 | 3/5 | **1/3** |
| harness 16 | 2/3 | 2/3 | 0/0 | 2/3 | 2/3 | **0/0** |
| all 66 | 7/13 | 7/13 | 2/6 | 5/8 | 5/8 | **1/3** |

The rule of decision: the fewest wrong on the set a candidate was NOT chosen on, two steps on the fresh 22 and the since-mark on the harness 16;
then the fewest innocents over all; then the shorter text. Without groups that is 2 against 2, and 6 innocents against 13. With groups 1 against 2.
Groups break no cell on any set. So: two steps, with groups. Which programs give their children groups is an assumption of the cases (shells,
a terminal server, a notebook server); an editor or a launcher that does it for its helpers loses them one group at a time.

The second step was decided apart. Two shortages within the minute, wrong cells / innocents, the first program asking; in most cells nothing guilty is
left at the second, so the numbers are higher:

| set | the whole rest at the second | what gives F alone, once |
|---|---|---|
| our 28 | 2/19 | 2/19 |
| fresh 22 | 5/38 | 5/38 |
| harness 16 | 3/42 | **2/40** |
| an editor of 100 starts a hog of 600 | hog and editor | the hog |
| an editor of 500, in its terminal cargo and two rustc | rustc; editor, shell, cargo, rustc | rustc; rustc |
| an editor starts its four helpers again for ever | the editor goes at the second | at the third |

"Once" is one number, and any other choice clears it, so it bounds nothing for ever: two editors whose helpers take turns never reach it, and a helper larger
than its editor is a whole branch, which leaves no rest. Every shortage still ends a helper of 128 MB or more, so the others go on. The reader of the fifth round accepts
it, and priced it in three cases (run by them):

| case | ends, in order |
|---|---|
| an editor that starts two hogs within a minute goes with the second | helper, hog, editor with the second hog |
| an editor whose terminal holds a build that keeps starting compilers | rustc, rustc, then editor, shell, cargo and all rustc |
| a stuck spared one makes an idle stranger go next | an idle program of 150, then the editor of 300 |

No cell gets worse. The count is 1: with none the first two cases stay wrong, without a bound the last never ends, and 2 gains nothing here and lets
that one go on once more. The number is the readers' to argue.

The shapes that both readers named:

| | (g), (g+since) | (g2) | (g2), groups |
|---|---|---|---|
| an editor of 100, helpers of 126 or 127, 120, 60, 5 | the four helpers | the same | the same |
| the same with 128 or 129 | the largest helper | the same | the same |
| an editor of 600, its server of 550 | **both** | the server | the server |
| python of 700, its solver of 650 | **both** | the solver | the solver |
| an editor of 500, in its terminal a build of 350 | **all** | one rustc | one rustc |
| a debugger of 350, its program of 300 | **both** | the program | the program |
| a swarm of 480 whose starter has gone, beside a build of 360 | **the three rustc** | **the same** | **the same** |
| three of like size in an inner shell, 120, 110, 125 | **all three** | **all three** | the largest |

No change among these cures the swarm whose starter has gone. Dropping the comparison of (g) for its choice of part, which the two steps do, cures the
editor with its server and python with its solver and breaks no cell.

## What it does not know

* **Who grows.** An idle editor of 150 goes before one of 110 that is growing. No rule over the sizes of one moment can tell. The log has, at every
  ending, what each of the eight largest held about ten seconds before, when 128 MB were left, and then. The choice does not go by it.
* **A swarm whose starter has gone. Still wrong** (LEDGER SR11043). It is many small programs under the first one, and a build beside it is one
  branch, larger than any of them. An editor's helpers that the shell starts again are the same case. When a starter ends, what it started hangs one
  higher, and nothing says any more that they are of one kind. The kernel would have to keep that: the id of the node they were started from, after
  its last process has ended, for as long as one of them lives, and count those who have the same dead starter as one branch. That is one number for
  each process and no new constant. It must not count those whom a living shell started, nor a program that a launcher started and left, one alone.
  What it breaks is not known: a login that starts a person's programs and ends makes one swarm of them all. Not built, not tabled.
* **At the line of 128 MB. Still wrong at a constant.** The first program is Python with eight workers of 200. When Python holds 126, one worker ends.
  When it holds 130, the whole run ends. The rule asks only whether the first program is itself worth ending. To be smooth there it would have to
  know what the end of one worker gives against what is lacking now. One worker gives 200 on both sides of the line, and the first program's own
  size would then matter only when no branch and no copy gives enough. No new constant is proposed.
* **The helper before the hog.** A hog of 1,500 has started a program of 200: the helper goes first, the hog when a page is lacking again. It is the
  price of sparing an editor whose server is the hog.
* **The price of choosing anew.** The harness writer had promised that the rest of a branch goes second. A hog of 300 with a tool of 130, beside an idle editor of 350:

  | | first | second |
  |---|---|---|
  | the rest goes unasked (18a6f065e) | the tool | the hog |
  | chosen anew (since 09ffbcf17) | the tool | **the idle editor** |

  In its words: "This is the price of choosing anew. I think it is the better side of the trade, for a hog elsewhere is the likelier case."
* **Groups used against the rule. Still wrong:**

  | case | ends | should end |
  |---|---|---|
  | a starter of 1 fills up to six workers of 60, all in one group | the six; then the starter with the next seven | the same |
  | the same, each worker in a group of its own | one worker at each choice, six times of six; the starter lives, nobody else ends | the starter with all |
  | a program joins the group of a neighbour, which the standard allows in one session | both, if their group is the largest | the one that joined |
  | that, run: 60 joins an editor of 65, beside a job of 118 in an inner shell | the 60 and the editor; without the joining the job | the job, or the 60 alone |

  What would cure the second: what a starter's branch has given at the choices of the last minute counts as that branch's when the next choice falls on
  something it has forked since. That is the memory of the rest, kept for a group too, and no new constant. But then nobody can tell a shell
  in which a person starts the next job from a program that evades. For the third: the group that a program was in at its `execve` counts, not one
  it joined later. Neither is built.
* **Sums when sets run out:** 4,096 choices of holders are kept. What a program holds alone is always known. Shared pages may find no set; then the
  sums say the most it can be, and the log says how many frames that concerns.

## Two probes, and the readers' rulings

Both are about native programs' grants and not about who ends. Sizes in MB; the pool is 2,048, its reserve 512.

**Probe 1: two native growths are counted once.** A Linux program holds 700, a small one has a page still to touch. The kernel takes memory until Linux
programs have 122 left. Two native programs ask for 60 each; the first takes its 60, the second gives up. 61 are left, as there should be. Then
the probe takes those until nothing is left, and the small program touches its page. It demands that the program of 700 is not asked to end.
*Our argument:* the count is right, 61 of 61. The last step takes the room away by itself, and with none left somebody has to end for the page.
The same probe with the page touched while the 61 are there is green.
*Ruled:* the demand was wrong. The probe now touches the page while the 61 are there, and nobody ends; and once more when none is left, and one does. Green.

**Probe 2: the reserve holds while a grant is open.** Linux programs have 200 left. A native program asks for 60 and takes nothing yet. In the same task the
kernel takes 60 without a grant. A Linux program then takes all it can. The probe demands that 570 are free afterwards: the reserve and the promised 60.
*Our argument:* one task asks for 60 and takes 60, which is exactly what a window's surface does, so the kernel holds the promise for drawn. It
could tell the two apart only if the grant were handed along with the taking. With the taking in another task the probe is green.
*Ruled:* the red is true, and stays red. **The limit:** what one task promises and what the same task takes without a grant are taken for one, so a promise may not be
kept from Linux programs. The harm stays within the reserve of 512: the native program draws on that, and no Linux program is wronged.

## Time

| programs | the choice, on the host | |
|---|---|---|
| the named shapes, up to 23 | 0.1 to 0.37 ms | 0.02 to 0.10 before a thousand could live (SR11121): each question reads all 4,096 sets of holders, which are eight times as large |
| 1,000 that share pages | 14 ms, **the kindest shape** | each program is asked once or twice what comes back with it |
| 1,000: each in a group of its own; a script that calls itself; groups of their own with all sets of shared pages in use | 28; 33; 72 ms | the other seat's reader, on another machine, where the row above is 12.7. Marking adds about 7. The cure is designed: `DESIGN-LINUXSMP.md`, section 6 |

Interrupts are masked meanwhile. It comes once for each time that somebody has to end. The page walk that checks the books in each cell of the tables takes up to 115 ms and is the tests'
alone. The choice asks the kernel heap for nothing: what it reckons in, 280 KB, is made with the books. No cell of the tables moved.

## The first seven

* **(a)** The one program whose end by itself gives the most.
* **(b)** From the first program down into the largest branch, while the branch holds at least what its top holds by itself, and F. That branch ends.
* **(c)** The largest unit ends.
* **(d)** As (b), over nodes. If one forked copy holds more by itself than the rest of its node without the copies, and F, it ends alone.
* **(e)** is (d) with the fresh reader's changes: the top of the branch is spared, once, when what hangs under it gives F and as much as the
  top holds; a fork that has started a program is a node of its own; it is asked again only when a page is still lacking.
* **(f)** is (d) with the harness writer's: a copy ends alone when it holds F and twice what any other copy of its node holds. It is measured
  against its like, not against the rest.
* **(g)** is both. They contradict in one place: (f) goes on until F has come back, (e) only while a page is lacking. (g) does the second.

### Wrong cells and innocents, each set apart

Wrong: somebody a person would keep was ended while one they would let go was still there. Whom a person would let go was written down by the
author of each set before a rule ran on it. (e) was made after its reader had seen the 22, (f) after its reader had seen the 16.

| set | (a) | (b) | (c) | (d) | (e) | (f) | (g) |
|---|---|---|---|---|---|---|---|
| our 28, wrong | 8 | 6 | 5 | 1 | 0 | 1 | 0 |
| fresh 22, wrong | 10 | 8 | 11 | 8 | 6 | 7 | 5 |
| harness 16, wrong | 5 | 5 | 9 | 5 | 5 | 2 | 2 |
| **all 66, wrong** | 23 | 19 | 25 | 14 | 11 | 10 | **7** |
| our 28, innocents | 12 | 10 | 8 | 3 | 0 | 3 | 0 |
| fresh 22, innocents | 14 | 21 | 29 | 21 | 16 | 15 | 10 |
| harness 16, innocents | 5 | 23 | 39 | 23 | 23 | 3 | 3 |
| **all 66, innocents** | 31 | 54 | 76 | 47 | 39 | 21 | **13** |

On cases that it was not made from, the copy clause takes 8 wrong to 7 and 21 innocents to 15 (the 22). The changes of (e) take 5 to 5 and
23 to 23 (the 16), and 1 to 0 on ours. So the copy clause has shown its worth elsewhere; those of (e) only on small things.
