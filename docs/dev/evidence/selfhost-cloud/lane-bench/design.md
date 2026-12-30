# LANEBENCH: the lane reads the bench's copy

ALIGN. (a) Host tool of the self-hosting work (ROADMAP 1c, SH-5), seam: none in the kernel; it reads `linuxabi` source and runs host programs.
(b) No capability of UnaOS is built here, so no `no_std` core and no second face. (c) No blueprint row is changed or named by the tool.
(d) LAWS 3 (branches of the bench are read by sha), 5 (execution, not reading, where a run can show it), HEAD rules 19 and 22.

| file | change |
|---|---|
| read.rs | an arm with a condition (`72 if ..`) is recorded with its condition and wants a hand line `72-if`; the tables are followed from one last arm to the next, not a fixed list of three files; `fd_ioctl`'s switch; execve's one budget for both lists (`ARG_BYTES`); a `/dev` path that a hand line `path:/dev/null` explains |
| report.rs | the conditions, and the new form of the execve bound; a copy without them prints as before |
| shape.rs | new shapes beside the old ones, chosen by the hand file alone |
| hand-bench.tsv | the bench's copy; `hand.tsv` stays ours |

How the lane chooses: `--hand FILE`, which was there already. `una-lane table --linuxabi DIR --hand tools/una-lane/hand-bench.tsv`. A wrong pair stops with exit 3 by its fingerprints, so nothing more is needed.

Ours before and after the reader change: byte-equal (`una-lane table`, sha256 001d4eda2734...).
