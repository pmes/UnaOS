# advmem, fourth read: the rule (g)

Read: `VICTIM-RULE.md` and kernel sources at ba5d93144. RUN = my prototype, written from the words of the text before I looked at its table.
It runs over real address spaces of the kernel at e71e83582 on the host. Nothing was booted. PAPER = argued. READ = read in the source.
Probe and output: `probe4/`.

## 1. Verdict: build (g) with four named changes

(g) is the best of the seven and never did worse than (d) in what I ran. The changes:

1. **End the chosen branch in two steps.** First the deepest part of it that gives F. The rest goes only if a page is still lacking after
   that part is back. This replaces "the top is spared, once, when what hangs under it holds as much as the top".
2. **The first part must be gone, or given up, before anyone is chosen again** (section 2).
3. **Leave a program that was asked to end out of the choice and out of every sum** (section 2).
4. **Do not count the kernel heap as memory that comes back** (section 5).

**The cells (RUN).** Wrong / innocents:

| set | (d) | (e) | (f) | (g) | (g), two steps |
|---|---|---|---|---|---|
| my 16 | 5/23 | 5/23 | 2/3 | 2/3 | 0/0 |
| their 28 | 1/1 | 0/0 | 1/1 | 0/0 | 0/0 |
| my 8 edge cases | 4/4 | 4/4 | 3/3 | 3/3 | 2/2 |

All their cells for my 16 are confirmed. On the 28 the wrong cells agree, but I count 1 innocent for (d) and (f) where they have 3. I did not
find out why. It does not touch (g).

**The other reader's 22: not checked.** `VICTIM-RULE.md` gives totals for that set and no case with its sizes, except the editor with helpers.
I ran that one, and the shapes the text lists as not known, with sizes of my own (S1 to S7 in the probe).

**Why two steps.** (g) compares what hangs below with what the top holds. That comparison causes both its misses on my 16. Without it, an
editor of 500 with a build of 352 in its terminal loses one rustc of 150, not everything.

**What the two steps cost.** PAPER: until the branch is used up, they end only programs that (g) would have ended at once, so they add no
innocent there. The price is a second wait when the first part was not enough. RUN: a hog of 300 with a tool of 130, beside an idle editor of
350, asked until 300 MB are back. Only dropping the comparison ends the tool and then the editor. The two steps end the tool, then the hog.

**Caution.** I made this change after seeing my 16, so its 0/0 there proves little. Run it on the 22 before it is built.

**How long the rest is remembered.** RUN: an editor whose four helpers were ended and started again loses everything at the next shortage under
(g), because "once" has no end. Forget the mark one minute after the first part is back. The minute is my judgement, not measured.

## 2. The second asker: a fault of timing, not of the rule

**It happens (RUN).** (g) ended four helpers. 312 MB were on the way and 0 were back. Asked again at once, it ended the editor. When the
helpers had gone, 313 MB were free: the editor would have died for nothing.

**The wait in `oom.rs` closes most of it (READ).** Nobody is chosen while a program that was asked to end, or has ended, still has page
tables, for up to 31 s. The look and the choice are under one lock (`LOOK`). (g) must choose, mark and remember the rest under that lock.

- **What to wait for:** every program of the first part, until its page tables are gone (`books.tables == 0`). Not until F is free: others may
  take the pages at once, and then a page is truly lacking.
- **How long:** the 31 s that are there. The disk is allowed 30 s to take changed pages of mapped files, so a shorter bound ends an innocent
  on a slow disk.
- **If the memory never comes back:** do not end the rest of the branch for it. Choose anew among the living, with the stuck ones left out
  of the choice and of the sums. If nothing else can go, the asker ends, as now.

**Two things to change for that (READ):**

- `lives()` (`oom.rs:51`) leaves out only programs ended for want of memory. One ended by `kill` and stuck for more than 31 s is still "live",
  so it can be chosen again and its memory is counted. Under (g) that makes its parent's branch look large, and the parent goes. Test
  `is_ending()` there too.
- A branch is marked one program at a time. `register` refuses a child only if its own parent is already marked, so a member not yet marked
  can still fork. Mark parents before children, then look at the table again until no unmarked child of a marked program is left.

## 3. Growth: a fault of the rule, and no rule over sizes can cure it

**PAPER.** Take 150 and 140 MB. In one world the 150 is idle and the 140 grows, in the other it is the reverse. At that moment every size is
the same, so any rule over sizes picks the same one in both and is wrong in one. Something from outside that moment is needed.

- **Who asked** is known already and is not enough: an innocent program asks as soon as it touches one page.
- **Age** says who started late, not who grows.
- **What the person last touched** is the best sign for whom to keep. I found no foreground program recorded in the kernel's Linux layer.
- **Asking the person** needs memory and time at the worst moment.
- **The least thing is a rate:** each program's size about ten seconds ago, one number each, with what it has grown since counted twice.

**RUN:** an idle editor of 150 beside one that stood at 110. By size the grower goes only once it holds more than the editor (at 151, not at
149). With growth counted twice it goes from 131. Below that, nobody can tell.

**Where the rate is wrong:** an editor that is just loading a large file looks like the culprit. So do not put it into (g) now. Record the
number and print it in the line that says who ended. Decide when real shortages have shown what it would have changed.

## 4. The two of my 16 on which (g) is wrong

- **R11, an editor of 500 with a terminal, in it cargo 50 and two rustc of 150: not forgiven.** The editor holds unsaved work. One rustc
  would have given enough, and a build can be run again.
- **R9, a debugger of 350 with its program of 300: grudgingly forgiven.** The session is lost, but the person was working on that very
  program and can start both again. It is still needless: the program alone gives 301.

The two steps cure both (RUN). The same holds for a parent of 400 with a child of 380, which the text lists as not known.

**Still wrong with the two steps (RUN):**

- A swarm whose starter has gone, beside a build: the build goes.
- An editor, a server and a wild program of 110 to 125 each in one inner shell: all three go, though 128 MB needed only two. This is the one I
  would not forgive. It comes from the 128 MB edge, and I have no cure that I tested.

## 5. What the kernel can know when it chooses (READ)

`holders.rs` answers my earlier point about stale books. It keeps, for each frame, the exact set of holders. For (g):

- **What a copy holds alone:** exact. A frame moves to another set when a holder leaves.
- **File pages:** right. The cache is not a holder, so a page that only the victims map counts.
- **A fork under way:** right. Until it is in the table, its space counts with the one it is copied from.
- **Pipes whose maker has ended:** (g) does not need them. All such charges together are at most 64 MB, and they are kernel heap.

**What contradicts the text:**

- **"The charge on the kernel heap" does not come back as pages.** On a machine with a frame pool, the heap is a fixed block (256 MB; I read
  that size in my own tree, not at ba5d93144). A program may be charged up to 32 MB of it, so one that gives 97 MB of pages can pass for 129,
  over F. Count frames and page tables only.
- **"Exact" has a limit.** There are 4,096 sets. When they run out, a frame is counted for nobody until it is free, so a program can hold more
  than the sums say. `fill()` reports how many such frames there are. Print it in the line that says who ended.
- **Who forked whom must be a record of its own.** When a parent ends, `orphans` sets the child's parent to 1, so the node cannot be
  rebuilt from `ppid`. Write it at the fork, clear it at `execve`, and keep it after the maker's death. The text lists it as missing.
