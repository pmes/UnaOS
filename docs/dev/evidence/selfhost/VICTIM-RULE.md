# Who ends when Linux programs have no memory left

A choice to be judged, not built: the kernel still picks by `Books::share`. The candidates ran on the host over the kernel's own address
spaces, forks, page tables and ending. No boot ran them. What each did in each case is kept apart, in `runs/`, which readers are not given.

## The words

* **Node:** a program and its forks that have not called `execve`. The kernel does not record it yet.
* **What comes back:** frames held by nobody else but the cache of files, with page tables and the charge on the kernel heap. Nothing is
  divided. A program in a system call counts as any other, and so do the pages that a fork under way has shared by then: the books
  (`holders.rs`) are read without any process's lock.
* **F:** 128 MB, fixed. It is not tied to the reserve: on a machine of 64 GB that would be 2 GB, and the choice gets worse from 256 MB on.
* A program whose parent has ended hangs under the first program of the run.
* **The first program:** its end is the end of the run, for every candidate. While it holds less than F by itself, the largest of its
  branches and of its own copies goes, however small. The text said so before and the code did not; the text is what holds.

## The candidates

* **(a)** The one program whose end by itself gives the most.
* **(b)** From the first program down into the largest branch, while the branch holds at least what its top holds by itself, and F. That branch ends.
* **(c)** The largest unit ends.
* **(d)** As (b), over nodes. If one forked copy holds more by itself than the rest of its node without the copies, and F, it ends alone.
* **(e)** is (d) with the fresh reader's changes: the top of the branch is spared, once, when what hangs under it gives F and as much as the
  top holds; a fork that has started a program is a node of its own; it is asked again only when a page is still lacking.
* **(f)** is (d) with the harness writer's: a copy ends alone when it holds F and twice what any other copy of its node holds. It is measured
  against its like, not against the rest.
* **(g)** is both. They contradict in one place: (f) goes on until F has come back, (e) only while a page is lacking. (g) does the second.

## Wrong cells and innocents, each set apart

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

## The pick: (g), not built

* **It must wait for memory on its way back.** A top is spared once. If a second program asks while the first victims are still leaving, the
  top ends too: an editor for nothing. The wait is in `oom.rs` for every ending (SR10977); (g) needs the mark set and read in one step with it.
* **128 MB, one megabyte beside it.** An editor of 100 with helpers of N, 120, 60 and 5. N up to 127: (d) and (f) end the editor and all
  helpers, which is not tolerable; (e) and (g) end the four helpers. N from 128: every candidate ends the largest helper alone. Four helpers
  or one for a megabyte is harsh and I think tolerable: the editor with the work stays, and three small helpers less give little.
* **A program that grows.** The choice takes under 0.1 ms with the books and nothing else of the run goes on in it. Between a choice and the
  next, one of 110 MB that grows by 100 is not seen beside an idle editor of 150: every candidate ends the editor first. No candidate looks
  at who grew.
* **What it does not know:** a parent and a child of like size, both large, end together; a swarm whose starter has gone, beside a build; a
  program that grows under a steady one that is larger; several of like size typed in an inner shell end together, the shell stays.
* **A promise:** programs typed one by one in one shell are nobody's swarm. The largest ends alone, whatever it is.

## Time

The sums are ready at any moment since SR10976 (`holders.rs`, DESIGN-USERMEM.md). In each cell of the table the test takes them from there and
from a walk over all pages, and they must be the same. The walk took up to 115 ms on the host, the whole choice of (g) 0.1 ms. A sum
over a full table of 4,096 sets takes 2 us. What is missing in the kernel for (g): who forked a process that has not called `execve` since, whether it has started a program, and which top was spared.
