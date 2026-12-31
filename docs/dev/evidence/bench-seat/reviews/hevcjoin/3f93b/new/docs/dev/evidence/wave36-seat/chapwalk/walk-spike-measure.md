# WALK-SPIKE-MEASURE (LEDGER SR1557): the walk call's spikes over its share, attributed

MEASURE: PASS — a measure: the walk call's time under load (single calls of 10.94 and 12.40 ms against a 10 ms share) attributed.

No product change: the measure shows none is right (below).

## Method

SR1550's far seek (stria tests/nocues_player.rs `measure_the_players_open_and_far_seek_on_the_two_hour_films`, release,
the 2-hour 8 Mb/s testkit WebM, a seek to 1 s before its end) run four times at 31b654f61 with a TEMPORARY per-call
instrument around the gate's one walk call (media/walkgate.rs `walk_gate`; logs/sr1557-instrument.diff), reverted after
and the file sha256-checked equal. Per call: wall (`Instant`), the thread's CPU time (`clock_gettime`
`CLOCK_THREAD_CPUTIME_ID`, declared against the libc std links: no dependency), the thread's involuntary and voluntary
context switches and minor / major page faults (`/proc/thread-self/status`, `/stat`), the bytes and Clusters walked.
`/proc/thread-self/schedstat` reads `0 0 1` on this kernel (schedstats off), so run-queue wait is not read directly.
The box: 4 vCPUs (a Firecracker VM), another executor running, load 1.2 to 2.8.

The three candidates:
- a page-cache miss in the read: the testkit film's bytes are GENERATED in `read_at` (demux_core testkit.rs `Webm`): no
  file, no page cache. Major faults: 0 in all 869 calls; minor faults 1 to 9 a call.
- work in the call: the call's own CPU time.
- the box: wall time beyond the thread's CPU time.

## Figures (logs/sr1557-walk-calls-run1..4.txt)

| run | calls | wall p50 / max ms | CPU p50 / max ms | calls wall > 10 ms | calls CPU > 10 ms | involuntary switches (all calls) |
|---|---|---|---|---|---|---|
| 1 | 217 | 7.86 / 10.63 | 7.85 / 8.86 | 1 | 0 | 4 |
| 2 | 218 | 7.85 / 9.85 | 7.85 / 9.88 | 0 | 0 | 3 |
| 3 | 219 | 7.87 / 12.21 | 7.87 / 9.16 | 1 | 0 | 6 |
| 4 | 215 | 7.91 / 10.84 | 7.92 / 9.72 | 1 | 0 | 5 |

The three calls over the share:

| run, call | wall ms | CPU ms | wall - CPU ms | invol. / vol. switches | faults min / maj | bytes | Clusters |
|---|---|---|---|---|---|---|---|
| 1, 8 | 10.63 | 8.27 | 2.36 | 0 / 0 | 9 / 0 | 34,033,898 | 34 |
| 3, 91 | 12.21 | 9.16 | 3.04 | 0 / 0 | 4 / 0 | 34,033,898 | 34 |
| 4, 100 | 10.84 | 8.18 | 2.66 | 0 / 0 | 3 / 0 | 33,032,901 | 33 |

## Attribution

It is the box. Every call's CPU time is under the 10 ms share (869 of 869; the most 9.88 ms); each call over it has its
usual CPU time (8.18 to 9.16 ms for its 33-34 Clusters, 240-270 ps a byte against the 234 median) and 2.4 to 3.0 ms of
wall beyond it, with NO context switch in the guest and no major fault: time the vCPU did not run the thread while the
guest kernel counted nothing against it. This VM accrues steal and softirq time (logs/sr1557-steal.txt: steal +17 and
softirq +21 ticks across 4 vCPUs in 10 s, read between the runs), which is that shape. Not a page-cache miss (no file; 0 major faults);
not the call's work (its CPU is the same as its neighbours').

THE BOUND IS ON CPU TIME: the walk call's CPU time stays inside its share (p50 7.85-7.92 ms against the 8 ms aim, max
9.88 ms); wall time on a shared box can pass it by what the hypervisor takes, which no choice of loads or bytes bounds.
The gate's measure stays on wall time on purpose (a slow tick makes the next call smaller: up at once, down by a quarter).

The CPU spread itself (7.5 to 9.9 ms for equal bytes, 234 to 303 ps a byte) is the same box (shared caches and memory
bandwidth with the other executor): it stays under the share because the aim is 80% of it (SR1550).
