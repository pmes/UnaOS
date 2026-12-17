# SR1548 SCHEDULE-NOT-YET — design (executor striafollow, branch exec-rmbp-striafollow at f0a67b5e1)

ALIGN:
(a) CODEX §2 Stria (A/V, the editor "Premiere"): the editor CLI `nle` and the face are Stria's faces.
(b) BP-shape-2 / BP-handlers-4 / R104: the walking is demux_core's (`Demuxer::walk`, no_std, linked by host stria and
    by user-stria's ELF); the schedule is timeline_core's (no_std). Nothing new goes into a core. The one change is a
    face line: WHEN to walk is the face's (nle/walk.rs charter), through the existing `Sources::walk_range`.
(c) BP-handlers-6 (the NOCUES clause: "a batch walks its range first") kept and extended to the CLI's print;
    BP-handlers-14 kept (timeline_core untouched).
(d) LAWS §3 (one arc, no adjacent work), §5 (a measure from execution; go-red by mutation).

CENSUS (product readers of `schedule` / `picture_times` outside `nle::render`; render walks first unless its sink is the preview):
| reader | site | what it reads of a step | over an unwalked cue-less reel | ruling |
|---|---|---|---|---|
| `nle schedule` print | tools/nle/src/main.rs:160 | every step's src_t, printed | the grid's times printed as the reel's (wrong) | WALK FIRST, as export: `sources.walk_range(&tl, &range, stop)` before `schedule`; bounded by the range's end (walks only what the range lays); stop asked before each step (never true in the CLI: Ctrl-C is its cancel); a walk that cannot go on dies by name. Meanwhile stderr reads `nle: walking <reel> <t> s of <d> s` once per reel (`Walking::words`, export's line); stdout prints only the walked schedule |
| `mix_format` | stria nle/blocks.rs:1336 (asked by nle_face.rs:19642 and tools/nle main.rs:204 before an AAC export) | step identities + reel facts (`format_walk`) | the same answer (the grid names the same reels) | NO walk (the export walks first right after); the stray "not walked yet" log line it causes is kept |
| `range_sources` | nle_face.rs:11794 (export staleness) | step identities | the same answer | NO walk |
| `audio_sources` | nle_face.rs:13313 | audio runs only (no `picture_times`) | unaffected | NO walk |
timeline_core: `schedule` is the only consumer of `picture_times` (render.rs forwards it). The face's preview never walks
(SR1536's tick + `waiting: walking`), unchanged.

BUILD (one file + a test): tools/nle/src/main.rs, the `"schedule"` arm: `walk_range` first, its stderr line, die on a
stopped walk. Test tools/nle tests: the 10 s cue-less fixture as a media EDL, `nle schedule` printed equal to the same
file opened whole (bytes door); go-red: the walk line removed -> the printed src_t differ.

WALK-LOADS-BY-TIME's miss, measured (release, the SR1535 measure re-run with a per-call print, reverted):
166 walk calls of the far seek on the 2 h 8 Mb/s testkit WebM: 226 us a Cluster, 43-45 loads a call, p50 9.87 ms,
p90 10.02 ms, max 10.54 ms (19 of 166 over 10 ms). The first call after the seek: 4 loads, 0.9 ms. Every Cluster of
that film is the same size (about 857 KB). So: NOT one large Cluster and NOT the first load after a seek. The cause is
the control: loads = share / the last time per Cluster aims every call AT the share, so noise lands half the calls over
it (+5.4% idle); 14.59 ms was the same spread on a loaded box (another executor running).
Recommendation: (1) aim below the share (80% of it: the idle max would have been about 8.4 ms); (2) measure per BYTE,
not per Cluster, and bound a call by bytes as well: Clusters of unequal size (a 10 s Cluster after 1 s ones) overshoot
by their size ratio under a per-Cluster estimate. A byte bound needs the core's walk to take a budget
(`Demuxer::walk(to_ns, loads, max_bytes)`: stop after the Cluster that reaches it; one Cluster is read whole, so the
overshoot is at most one Cluster). Neither is built in SR1548; proposed for SR1550 (WALK-LOADS-BY-BYTES).
