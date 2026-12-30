# una-lane: UnaOS-shaped Linux

Runs a Linux program on a Linux host with the answers UnaOS's Linux ABI layer (`unaos/crates/kernel/src/arch/x86_64/linuxabi`)
gives, so that what a build would meet there is met here first. For the self-hosting work (ROADMAP 1c, SH-5).

    una-lane table                                  what the layer answers, call by call, with file:line
    una-lane table --linuxabi <dir>                 the same for another copy of the layer
    una-lane table --linuxabi <dir> --hand tools/una-lane/hand-bench.tsv     the bench's copy (branch exec-selfhost at 9c41ff594)
    una-lane run --home <dir> -- rustc hello.rs     a program under those answers; it may write under <dir> alone
    una-lane run --home <dir> --set rung7 -- ...    with the bench's next rung taken as cured
    una-lane run --home <dir> --off -- ...          nothing shaped, the same counts

Root, and Linux 5.19 or later. The program sees no network: loopback at most.

- **The table is read from the source at every start.** Nothing generated is kept. What a source reader cannot derive (what the
  body of a served call answers) is one line each in `hand.tsv`, with the function's fingerprint. When a function changes, a
  number is added or an arm has a form the reader does not know, the lane stops with exit 3 and names every such place at once.
- **A hand file goes with a copy.** `hand.tsv` is this tree's, `hand-bench.tsv` the bench's; `--hand` chooses, and a wrong pair stops by its fingerprints.
  An arm with a condition (`72 if ..`) wants a line of its own, `72-if`.
- **The filter stands in the host's kernel** (seccomp, with a supervisor outside the program), so a static program meets the same
  answers as any other. No `LD_PRELOAD`, no ptrace.
- **Every answer that differs from Linux's has a name.** `--waive ioctl.FIONBIO` lets Linux answer that one, and counts it.
- **What cannot be shown is counted** under UNSHAPED, and on the last line of every run.

The line `./arroyo` would take: `lane) (cd "$WORKSPACE_DIR/.." && cargo run -q --release -p una-lane -- "${@:2}") || exit $? ;;`

The measurements made with it: `docs/dev/evidence/selfhost-cloud/lane/`.
