# advmem2, fourth read: the rule as built

**The built rule IS NOT quite the tabled rule.** It is on all 49 cases I can run (same row: 1 wrong, 3 innocents on my 22; 0, 0 on 27 of their 28),
but code and text differ in five places (D1 to D5), and the second step does two things no table tried (R1, R2). R2 should be cured before a boot,
R1 before anybody relies on the rule.

Read at `18a6f065e`: VICTIM-RULE.md, `linuxabi/`, `sched.rs`. **RUN** = my model from the text (`model4.py`, committed as `c1c569a3a` before I opened
the code), and THEIR `choice.rs` and `holders.rs`, unchanged, over stand-ins for the table (`choice4-test.rs.txt`). **READ**, **PAPER** as before.

## 1. Code against text

What agrees (READ): the question, the choice, all marks and the memory of the rest are one masked step under `REST`; parents before children, and
the table is looked at again; an ending program is neither chosen nor in a sum; the heap is not counted; 31 s for each, longer while it
writes; two choices that come to nothing end the asker alone. *Not quite as told to me:* it is not the same lock as the one-step check of fork
and clone, which is the table's and the process's own. It holds because all of it is masked on one core. The text claims no more than that.

| | the text | the code |
|---|---|---|
| **D1** RUN `p1` | the first program holds less than F: the largest of its branches **and own copies** goes, however small | only if it has started at least one other program. `choice.rs:155`: the loop is not entered without a branch. A typed python of 60 with eight equal copies of 150: the text ends one copy, the code ends **all, and the run**. With one small helper beside them (`p2`) one copy ends |
| **D2** RUN case 14 | several groups: the largest ends alone, **nobody is next** | groups are asked only where no child holds F (`:175-183`). The notebook of 139 ends as a "deepest part", and the notebook server with the other two stays remembered: next page within a minute, the run is over |
| **D3** RUN `w1` | "holds less than F by itself" | pages the first program shares with its own copies count for nobody (`:158`). A typed server of 300 with six workers that share it "holds" 0, so a small helper ends for it, then the workers one by one, each giving its page tables |
| **D4** READ | recorded "when 128 MB were left", and the line says `at_128_left_mib` | a quarter of the reserve (`oom.rs:45`): about 183 MB in a 6 GB guest |
| **D5** READ | nothing | an asker whose wait has been begun again 3 times (10 while files are written) ends itself, though nobody was chosen (`oom.rs`, end of `again`). In a build something is always ending, so this can be a small innocent one. The bound is right; the text should have it |

**R1. The rest goes without a new choice (READ, and RUN for what a new one would say).** The rest is ended if a page is lacking within a minute after the
first part came back, whoever took that memory. The helpers of an editor of 100 end and give 312 MB; a hog of 500 elsewhere takes them in
a second; the editor ends. A new choice at that moment picks the hog (`r1`). In the table each case stopped after the first part, so its
"0 wrong" says nothing about the rest. It is the same fault as the second asker, a little later. *Missing:* before the rest goes, choose
anew, and take the rest only if that lands in the same branch.

**R2. The rest outlives its run (READ).** `REST` is a list of pids and nothing resets it: `reset_session` starts the pids at 1 again and does not touch
`oom.rs`. A second run that fills memory within a minute of the first one's last ending loses whoever now has those pids, unchosen. Two
runs of the same test one after the other are enough, so **this will confuse the first boot**.

**R3. "The deepest part" can be the hog's helper (RUN `h1`).** A hog of 1,500 has started a program of 200: the helper goes first, the hog only if
a page is lacking within the minute. This is the price of the cure for 13 and 20, and I would pay it. But it belongs in "What it does not know".

## 2. My cases under the built rule

Still wrong: **17**, ten orphans of 100 beside a build of three rustc. The three rustc end, cargo is the rest. **Forgiven**: the build says so and is
started again; I said the same last time.
**13** and **20**: the server of 550 and the solver of 650 end; the editor of 600 and python of 700 live. That is what I asked for. But they are the
rest for a minute (R1): if anything takes those 550 MB in that time, the editor goes after all, and I would not forgive that one.

## 3. The restated tests and the two probes

The four restatements are in `linuxmem-host`, which I may not open, so I rule on the shapes. RUN, with a shell as process 1: a03 ends the hog, a05 the
family, a11 the mapper; cargo lives in each. That is what I asserted. Each restatement is faithful if it keeps **both** halves: the guilty one ends AND
`!asked(cargo)`; for a04 also that the hog is gone, all its memory with it, and no thread was made.

As written they are red, but not all for the reason given. RUN on the shapes: in a03 (and a04, the same shape) the run ends. In **a05 cargo ends**
for a family of 300 whose head is process 1: that is D3. In **a11 cargo of 200 ends** for the mapper of 300: that is R3. So a03 and a04 are a
consequence I accept: the first program is the hog, and its end is the end of the run under any rule. a04 turning red as written is no loss, its cure
is tested under the shell. **a05 and a11 as written are true failures and should stay in the tree, red, with these reasons**, not "the run ends".

**The two probes** I cannot name from the sources I may read; I take them to be in `linuxmem-host`, and I did not open it. For the one that is green with
two tasks only: a rule that needs a second task to look again is right if the kernel always has one, and it has (the run's own loop sweeps).
I give no ruling on the other.

## 4. The `execve` hook

**It closes the road I found (READ).** `thread::begin` asks after the lock is taken and before the call, and the ended thread goes. Three small ways into
the new program are left, each needs a thread that waits just then:
- `exit` of a thread does not go through `begin`: `clear_tid_wake` takes the lock and writes 4 zero bytes at the old address. pthreads always asks
  for that, so a thread that ends while another loads a program does it. It misses when nothing is mapped there.
- `signal::deliver` takes the lock with `lk` and writes a frame of some hundred bytes at the old stack. The rest of a broken sleep (`mod.rs:301`): 16 bytes.
- A thread asked to end while it stands in ring 3 is dropped only when it is switched OUT (`sched.rs:6544`), so it may run up to one time slice at
  its old address in the new program. That one is old, and the widest.
Missing: the same question in the first two; for the third, ask it when a task is switched in.

## 5. What a boot must show first

Cure R2 first, or wait over a minute between runs. Two things are missing in the log for reading any of this: **the name**, and **whether it was the
first part or the rest** (the terminal has the name; the serial line has only pid, `held_mib`, `free_mib`, `disk`).

1. **A Linux shell; in it a quiet program of 100 and a hog.** The simplest truth. `pid=` is the hog's; `<hog> gave back N MB` is near its `alone_mib`;
   `free_mib` rises by it; the quiet one lives; exactly ONE `ended` line.
2. **In the same shell, `setpgid` seen or not** (section 6): an inner shell that holds a few MB starts three jobs with `&`, of 110, 110 and 125, and
   memory is filled. One `ended` line: groups are in force. Three: they are not. It decides whether point 5 of the rule exists on this machine.
3. **The real build with a real hog beside it**, both under one `sh`. Who ends first, and **what follows within the minute**: a second `ended` with a pid
   from the build or the shell's other jobs is R1. `unknown_frames=` must be 0 or small; `sets=` far below 4,096.
4. **A build alone that is too large** (one rustc of 3 GB in 6). The large rustc ends, cargo says so and leaves by itself. `ten_s_ago_mib` against
   `at_128_left_mib` against `alone_mib`: the grower's numbers rise, the others stand still. This is the first real evidence for growth: keep every record.
5. **A slow grower beside an idle one of 150** (the known hole): the idle one ends. Its three numbers must be equal and the grower's not. If the record
   shows that clearly here and in 3 and 4, growth can be judged at last.
6. **A hog with changed file pages on a slow stick.** No second program ends while the first still writes; `disk=1` only if the stick is pulled.

## 6. Process groups on this system

**The assumption does not hold today for a shell's jobs (READ for the kernel, PAPER for the shells).**
- UnaOS's own shell runs one Linux program at a time (`run_path`, "one session at a time"), as process 1 in a group of its own. Nothing typed there
  stands beside anything. "Programs typed one by one in one shell" exist only inside a Linux shell.
- What sets a group: `setpgid` (109) and `setsid` (112), when a program calls them; a fork inherits.
- A Linux shell calls `setpgid` for its jobs only with job control, and that needs the terminal's group. `TIOCGPGRP` answers ENOTTY here (`sys.rs`,
  ioctl: only TCGETS and TIOCGWINSZ on the console), and there is no `/dev/tty` (`dev.rs`). As I know busybox's ash and bash, both then say that job
  control is off and leave all jobs in the shell's group.
- RUN, their code with no groups at all: my 22 give **2 wrong, 6 innocents** instead of 1 and 3; case 22 is wrong again (four jobs of an inner shell end
  for one). The 28 stay at 0. So until the ioctl is there, the row that is in force is "(g2)", not "(g2), groups". Nothing gets worse than (g2).
- It does hold for programs that ask for themselves: a notebook server (`setsid` for each kernel). It also holds for `timeout`, which takes a group of its
  own: a swarm of `timeout 60 job` is then no swarm but many single jobs. PAPER.
- Least cure: answer `TIOCGPGRP` and `TIOCSPGRP` on the console. But then Ctrl-C has to go by it too, so it is not one line.

## Not checked

The harness 16. `Wait::renew` (outside the paths I may read). Real shells and editors. My stand-in sets the nodes by hand as `table.rs` does; `table.rs` itself
I only read. Nothing ran in time: neither the minute nor the 31 s.
Slip: my shell again made and removed one empty file in `/tmp`.
