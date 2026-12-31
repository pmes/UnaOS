# advmem2, third read: (g)

Read at `ba5d93144`: VICTIM-RULE.md and the sources of `linuxabi/`; nothing else of that branch. **RUN** = my model (`model3.py`, `faults3.py`) or
their one file compiled alone (`holders3-test.rs.txt`). **PAPER** = reasoning. **READ** = by reading. No boot.

## 1. Verdict: build (g), with three named changes

(g) is the best of the seven, and the copy clause earns its place on cases it was not made from. I take back nothing of (e), but
their table is fair to it: my changes were made for my cases and gave the other reader's 16 nothing.

**The three changes, the first two before it is switched on:**
1. **A frame whose set is refused must still count for its holder** (section 5; RUN). Today one program can hold 1,000 MB that the books call 0.
2. **The mark on a spared top counts only what it has started SINCE** (section 2; RUN). This is my own "once", made exact.
3. **Children in different process groups are no swarm** (section 4; RUN): the largest group ends alone. It takes my 22 from 5 wrong and 10
   innocents to 3 and 5, and leaves the 28 at 0. Can follow later.

**The cells, RUN.** I wrote (e), (f), (g) from the text and committed the result (`b3a379220`) before I opened the table. On my 22: (d) 8/21,
(e) 6/16, (f) 7/15, (g) 5/10. All as theirs. On their 28 (27 in my model): (g) 0/0, also as theirs. For (a) and (c) I get two innocents fewer
on my 22, because my model goes on after the first program has ended; theirs ends the run, which is right.
**The other set:** the text now gives only totals, no case by name, so I could not check its 16. What it says in words I ran, and it holds: the
editor with helpers of N, 120, 60, 5 (at 110, 126, 127, 128, 140); the second asker; 110 grown beside an idle 150.

## 2. The second asker: COUNTING and TIME, not the rule

(g) asked twice in the same state gives the second answer for a state that is already being cured. RUN: first pick, the four helpers; second
pick while they leave, the editor and the four.

**Two things close it, and both are needed.**
- *The mark.* Spared "once" is meant for a launcher that fills its place again. So a spared top may end only for children it has started after it
  was spared, when those hold 128 MB. RUN: the second asker then finds only the four that are leaving; a swarm whose starter starts twelve
  again is ended with its starter. Then a mistake in the waiting costs a wait, never an editor.
- *The wait.* The chooser waits for this and nothing else: **frames that come back when all that are ending have ended**, that is
  `comes_back` over every program with `ended_at() != 0` or finished, whose tables are not gone, and not only over the one just chosen.
  - *If that sum is 0, it does not wait but chooses.* A copy that shares all it has gives nothing back; `again` waits up to 31 s for it now (READ).
  - *If it is not 0,* it waits and the asker tries its page at every tick, as today. It need not wait for all of it: one page is what lacks.
  - *How long:* 31 s from that program's own `ended_at`, as now, but longer while it still writes changed pages home. The sweep's bound is for a
    disk that answers "busy" (`table.rs:505`), not for one that is only slow: a gigabyte of changed file pages can take longer in good health
    (READ), and then a second branch ends for nothing.
  - *One bound for the asker too.* `oom.rs` renews the asker's wait each time anything is ending. In a build something always is, so there is no
    bound at all (READ). It mostly gets its page from those exits, so this is a slow machine, not a dead one.
- **If the memory never comes:** the stuck program leaves the sum and the candidates, and the rule chooses ONCE more. If that one does not
  come back either, the fault is the disk's, and more endings do not help: from then on whoever asks ends alone, and the card says the disk
  does not take the changes. Without this, one branch goes every 31 s until nothing is left (PAPER).

## 3. Growth: the RULE cannot know it; it needs one more number

**No rule over sizes at one moment can answer it** (PAPER, and certain): take the same tree with the same sizes twice, once with the 150 idle and
the 110 growing, once the other way round. Every such rule gives both the same answer, and it is wrong in one of them.

**The least thing that answers it is one earlier look.** When the room first falls below 128 MB, where the card speaks, keep `comes_back` of each
program: 64 numbers. At the choice, what a program has gained since then counts twice. The last 128 MB went to somebody, and this says to whom.
It must be taken where the page is given out, not in the card's 100 ms look, which a fast program outruns.

RUN, on 49 cases, with (g) as the rule:

| who took the last 128 MB | (g) wrong | with growth |
|---|---|---|
| the largest of the guilty (46 runs) | 5 | **1** |
| a program one would keep, each in turn (73 runs) | 12 | **19** |

It cures 13, 14, 20, 22 and their 110 beside 150. But an editor that opens a large file at the wrong moment pays for a hog that sits still.
**So: not in (g) now.** Write the two numbers in the log at every ending, and decide on real endings. I do not know which row is the common one.

Other signals: *age* is wrong for a build beside an old server that leaks. *What the person last touched* the kernel partly knows: who last read a
typed line. That would guard an editor in the terminal, but not one with its own window, and it can be had later. *Asking the person* is right and
too late in a page fault; the card is that question, and it now offers only the end of everything. A second button, "Stop <name>", for the
program (g) would choose, is worth more than any of these: the person knows who is growing.

## 4. The five of mine that (g) still gets wrong

| case | who ends | would a person forgive it? |
|---|---|---|
| 13 editor of 600, its server of 550 | both | **No.** Unsaved work is gone, and the server alone gave four times what was asked. Two like sizes: only growth tells |
| 20 python of 700, its solver of 650 | both | **No.** Hours of data, and the person knows that the solver did it. As 13 |
| 22 a shell in the shell: editor 90, server 100, watcher 70, script 125 | all four, the shell lives | **No.** Four things that have nothing to do with each other, for want of 3 MB to the 128. And the text's promise, "programs typed one by one in one shell are nobody's swarm", holds only in the FIRST shell |
| 14 notebook server of 140, notebooks of 139, 60, 40 | the three notebooks | **Hardly.** The server lives; two idle notebooks lose their data for the third |
| 17 ten orphans of 100, a build of three rustc of 110 | the three rustc | **Yes.** The build says why it failed and is started again. A nuisance: the ten are still there |

**22 and 14 need no new book.** An interactive shell gives each typed job a process group of its own, and a notebook server its kernels; `make`,
`cargo` and a swarm leave their children in one. The kernel has the group (`ProcInfo::pgid`). So where (g) would end what hangs under a top, and
the children are of different groups, the largest group ends alone. RUN, with the groups as I say them: 22 ends the script, 14 the large notebook,
their shell-in-a-shell ends `cargo` alone. Then the promise holds in every shell. Its price: a launcher that gives each child its own group is no
swarm for (g), and loses them one by one, largest first, among all others as in (a). What an editor does with its helpers I did not check.

13 and 20 stay. I would accept them for now, named in the text a person can find.

## 5. What the kernel cannot know at the moment of choosing

- **The books can go blind (RUN; the one thing here that must be cured first).** "The sums are ready at any moment" is not so once the 4,096 sets
  are used up. A new set is then refused, the frame is of the UNKNOWN one and "comes back for nobody" (`holders.rs`, `find`, `comes_back`).
  With their file alone: a program with 12 copies shares 32 MB, and each page is held by another choice of the 13. That uses every set. A
  program started after that takes 1,000 MB: `comes_back` says **0 MB**. (g) then never picks it for its pages, and ends the others one after
  the other. One page of 4 KB for each set is enough (4,094 sets, 16 MB), so this is cheap to do on purpose. It may also come by itself: twelve forked
  workers that each write to some of the pages they share, as Python's do by counting references, make just such choices (PAPER).
  Least cure: the set "held once by this space alone" is made with the space, 64 in all, and is never refused. Then what a program holds by
  itself is always known, and only shared pages can be lost.
- **One that has ended and still holds shares (READ).** The first text had such programs in the sums; this one no longer says so. `comes_back(who)`
  counts a set only if all its holders are in `who`. A finished copy that is not swept yet hides all it shares with the living. The bits of all
  that are ending belong in every `who`.
- **The kernel ends one, (g) ends many (READ).** `oom::again` chooses one program and calls `end` for it. For (g), all marks and the mark of the top
  must be set in one step, before anyone is asked to leave, or an asker in between sees half of it.
- **Tables and the heap are not in `comes_back` (READ).** They must be added per program, and `list` is still as of the last `measure`, which needs
  the lock. Small: 5 MB at most.
- What they name as missing is missing: who forked a process that has not called `execve`, whether it has started a program, which top was spared.
  `ppid` does not say the first: it changes to 1 when the parent ends, and an `execve` leaves no trace of the node before.

## Not checked

The other set's 16 cases. Their numbers for the time. The cures of the code faults, as asked. Whether real editors and servers give their helpers
process groups. Whether (g) is right while several programs grow at once: neither their table nor my model runs time.
