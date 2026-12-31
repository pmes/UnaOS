# advmem, sixth read: the cures at d3b865c48

**(4) Nothing here should stop the boot.** The first run, a build and a hog side by side under one shell, meets none of what is left.

RUN = the built files at d3b865c48 in my own harness on the host. READ = the source. Nothing was booted. Probe: `probe6/`.

## 1. The four cures

**(a) A rest from an earlier run: closed (RUN).** A run ended while its first part was still leaving. The next run had the same pids 1 to 3, and its
hog went, not its editor. It made no difference whether the old memory came back before or after the new run was set up. READ: the number
is 64 bits wide.

**(b) Choosing anew: closed for what it was meant to cover.** First part gone, an editor of 100 is the rest, and a page is lacking again (RUN):

| What came since | Who goes | Right? |
|---|---|---|
| four helpers, started by the editor or by a launcher of it that has gone | editor and helpers | as the text says |
| four helpers, started by the shell | the editor, then an innocent | no: a swarm without a starter, known |
| the editor forks a copy of 120 or 140 | both | as the text says |
| a hog of 600 elsewhere, also in the editor's process group | the hog | yes |
| a hog of 120 in the same inner shell | hog and editor | the ordinary swarm rule, not the rest |
| **a hog of 600 that the editor has started** | **hog and editor** | **no: the hog alone was enough** |
| two more askers while the first part leaves | nobody | yes |

Two things to know, neither for this boot:

- **The rest goes even when the new choice alone gives enough (RUN).** The hog in the table is one case. The other is the editor of 500 with cargo and
  two rustc in its terminal: the first rustc goes, and at the next shortage within the minute the editor goes with the second rustc. A minute
  later only the hog or the rustc would go. My own two-step text did the same, so this is my gap, not theirs.
  A small cure: when the new choice is all of the rest and gives F by itself, only that part goes and the others stay remembered. I tried it on a
  scratch copy (`cure.diff`): the editor lives in both cases, and also when its four helpers are restarted. It has no bound for an editor that
  restarts them for ever; that needs a count.
- **What I promised in my fourth report no longer holds (RUN).** A hog of 300 with a tool of 130, beside an idle editor of 350: the tool goes, then the
  idle editor. At 18a6f065e the rest, the hog, went second. This is the price of choosing anew. I think it is the better side of the trade, for a hog
  elsewhere is the likelier case.

**(c) The first program with forks alone: closed (RUN).** Python of 20 with workers of 100 and 90 loses the larger worker only. The neighbours:

- One fork and one started program: the larger of the two goes, either way round.
- Forks of forks: the one that gives most by itself goes.
- The first program itself the largest (600): the run ends, but a tool of 140 under it goes first. Both as the text says.
- **An edge:** python of 126 with eight workers of 200 loses one worker; python of 130 loses the whole run. The text says so. It is harsh for
  something typed at the prompt.
- READ: pages that the first program shares with its copies now count as its own. A first program with much shared memory reaches 128 MB
  sooner than before, and then its run ends where a small helper went. The text says this too.

**(d) A kill by hand: closed (RUN).** A hand-killed program that is stuck no longer counts as a failed choice, and the disk is not blamed for it.
A kill of the rest, gone or stuck, takes it out of the choice. A kill of one of the first part during the wait changes nothing. READ: an asker
that ended itself and is stuck still counts as a failed choice, though nobody chose it.

## 2. The cells (RUN)

Still 0/0 on my 16 and 0/0 on their 28, with groups and without. Over all 58 cases the first choice is the same as my prototype's; the two that
differed last time now agree. The tables stop after the first part, so they cannot show what choosing anew changes. The text says that itself.

## 3. What I marked "as specified"

Nothing is weakened (READ, and RUN for the wait, the spared editor and the minute). Question, choice, marks and rest are still one masked step
under one lock, and the end of a run clears the rest under the same lock. One promise changed on purpose: the second step is no longer certain
to end the rest of the same branch.

`setpgid` is still open, as they say. It matters only when a program sets out to harm its neighbours.
