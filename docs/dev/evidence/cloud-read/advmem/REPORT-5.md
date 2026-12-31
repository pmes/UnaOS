# advmem, fifth read: the built rule at 18a6f065e

**(1) The built rule IS the tabled rule in every tabled case I could run, but it IS NOT the text in one place that matters: a first program
that has only forks loses the whole run.** Cure that before the first boot. Smaller differences are in section 1.

RUN = on the host. This time the BUILT files ran (`choice`, `oom`, `holders`, `table` and their neighbours). I took them one by one with
`git show` into my scratch folder and compiled them in my own harness; nothing was checked out. READ = the source. PAPER = argued.
Probe and output: `probe5/`. Nothing was booted.

## 1. Code against text

**A. The defect (RUN, `choice.rs:155`).** The text says of the first program: "While it holds less than F by itself, the largest of its
branches and of its own copies goes, however small." The code asks for the copies only inside a loop that needs a branch to begin.

- Python of 20 as the first program, with forked workers of 100 and 90: **everything ends**, python too. The text ends the worker of 100.
- A shell with three forked jobs of 140, 130 and 120: everything ends, the shell too.
- The first case with a tool of 5 started beside it: right, only the worker of 100 goes.

Anything typed at UnaOS's own prompt is a first program, so this is an ordinary case. No table has it. Cure: ask for the largest copy also when
there is no branch.

**B. The rest leaves behind what it has started since (RUN).** An editor's four helpers end, and the editor starts them again at once. At the next
shortage only the editor ends. The four new helpers stay as a swarm without a starter, and the choice after that ends an innocent of 90. The
rest is remembered by process number (`oom.rs:217`). My own prototype did the same, so this is a gap in what I asked for. Cure: the rest is what
was remembered and all that hangs under it now.

**C. "Two choices that come to nothing" counts a `kill` by hand (RUN).** With one hand-killed program stuck and one choice stuck, the next
asker ended alone. The terminal blamed the disk, which was not at fault. `all_coming` compares times, and 0 (nobody chose it) counts as one of them.
READ: this state lasts until a stuck program goes, so small innocent programs can end one by one while a hog sits idle.

**D. An end that the text does not name (READ, `oom.rs:182-188`).** An asker whose wait has been renewed 3 times (10 while files are written) ends
itself, though others are still ending. That is about 2 minutes, or 5.5. Bounded is right; the text should say it.

**E. Smaller (READ).**
- The log column `at_128_left_mib` is taken at a quarter of the reserve: 183 MB in a pool of 5,872 MB, not 128. Rename it.
- The line that says who ended has `held_mib`, which includes shared pages. What came back is only in the terminal ("gave back N MB").
- Groups are asked only when no single branch gives F. The text does not say so. The code is the better of the two.
- A fork that has started a program and then calls `execve` itself keeps its old forks in its node.

**What I asked for and found as asked:**

| Point | How |
|---|---|
| Question, choice, marks and rest in one masked step under one lock | READ |
| Parents marked first, then the table looked at again | READ |
| Wait until the page tables are gone, 31 s for each program, begun anew with each write that reaches the disk | READ |
| Four helpers that never go: the editor is spared, another is chosen at 31 s | RUN |
| A stuck, killed program is not chosen again and is in no sum | RUN (choice), READ (sums) |
| Who forked whom in its own record, kept when the maker ends | READ |
| Kernel heap not counted | READ |
| `fill()` printed at each choice, in the line before the names | READ |
| The rest forgotten after a minute | RUN |

## 2. The cells (RUN)

I compared the built choice, through the kernel's own `oom::again`, with my prototype, which I wrote from the text:

| set | built, groups on | built, groups off |
|---|---|---|
| my 16 | 0/0 | 0/0 |
| their 28 | 0/0 | 0/0 |

- **Their row for my 16 is confirmed.** I had seen the row in your message, so it is a check and not a blind one.
- Built and prototype differ only in the two cases of A, out of 58 cases.
- **The other set:** the text still gives no list of the 22. I ran the four further cases it states with sizes (editor with helpers of 127 and of
  128, editor with server, python with solver). All came out as its table says.
- **A swarm whose starter has gone (8 of 60), beside a build:** the three rustc go, with groups or without. Not cured, as they say.
- **Three of like size in an inner shell:** with groups only the largest goes. Without groups all three go. Section 4 says which holds today.

## 3. The two probes

I cannot identify them. Neither `VICTIM-RULE.md` nor the sources I may read name them, and they are probably in a folder I may not open. No
ruling. Send me the two texts without results and I will rule on them.

## 4. Process groups, judged cold

**The cases' assumption does not hold for this system's own shells today.**

- READ: UnaOS's prompt gives a run one group, and children inherit it. Only `setpgid` and `setsid` change it.
- READ: the console answers -ENOTTY to every terminal question but two, so a program cannot ask which group is in the foreground. I found no
  pseudo-terminals.
- PAPER, from what I know of them: `bash`, `dash` and busybox `ash` then turn job control off, and give their jobs no groups. A terminal server
  cannot open its terminals.

So for programs started from a shell here, the column that counts is **g2 without groups: 2/6 on the 22, not 1/3**. That was the winner too, so
the pick stands. Groups do no harm in the cases. PAPER: they help where programs call `setsid` for their children, as notebook servers do.

**Can a program use them to get a neighbour ended? Yes (RUN for the choice, READ for the call).** `setpgid` checks nothing: any program may put
any other into any group. In an inner shell a wild one of 118 sat beside an editor of 60 and a server of 62. It put the server into the editor's group,
and the editor and the server ended instead of it. Cure: as on Linux, only oneself or one's own child that has not called `execve`, and only into
a group that exists in the session.

**Can a program dodge with them? Yes (RUN).** A starter kept six workers of 60. In one group, all six went and then the starter. With each in a group
of its own, one worker went at each choice, six times out of six, and the starter lived on. It harmed nobody in that run, but each choice gave less than F.

**Ruling:** keep groups, cure `setpgid` first, and do not count them as the cure for the inner shell until a boot shows a shell that sets them.

## 5. What a boot must show, in this order

Log lines: `memory full: sets= unknown_frames=`; then up to eight rows `pid= alone_mib= ten_s_ago_mib= at_128_left_mib=`; then `pid= ended,
held_mib= ... disk=`. In the terminal: "X was stopped" and "X gave back N MB".

1. **The build, with a hog beside it, both under one shell.** Only the hog is ended. "Gave back" is close to its `alone_mib`. `disk=0`. The hog's row
   has grown over ten seconds and the others hardly. `unknown_frames` is 0 or small. The build finishes and its program runs.
2. **The books after it.** The kernel's own `LINUXMEM` test says `books=ok`, and its log line `wrong=0`. If not, no choice above can be trusted.
3. **The build alone, too large.** One rustc is ended, not cargo and not the shell. Cargo reports it.
4. **A first program with forks alone,** typed at the prompt: only the largest fork goes. Before the cure of A it ends the run.
5. **Many ask at once:** an editor with four helpers. One set of "ended" lines, then "gave back" for each, and no other "ended" between them.
6. **A victim that must write a large mapped file home to a busy disk.** Seconds from "ended" to "gave back", and nobody else ended meanwhile. This
   tests the 31 s, which no host run can.
7. **Ctrl-C in the shell window,** in a silent program and in one that prints without end (`yes`). The prompt comes back, and the next Linux
   program starts. "Another Linux program is running" means the old fault is still there. READ: the loop now takes a bounded piece of output
   at each turn and sees that it was asked to end. Whether the window keeps up is only seen in a boot.
8. **Groups:** start two background jobs in the shell and print their groups. The same number twice confirms section 4.

Run 7 early if the session is to go on by hand: a failure there costs all Linux programs until the next boot.
