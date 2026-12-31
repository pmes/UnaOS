# PLAYBOOK — one session, start to close, with the commands (written 2026-09-12 from the session that ran every step)

There is ONE session at a time (Peter 2026-09-12: "there will only be the one session"). No seats, no peers, no
acks over ccd, no batons, no numbered sessions. The focus is what Peter says at the start.

The rules are in [LAWS.md](LAWS.md). The bench ritual is in `~/.claude/plans/unaos/metal/BENCH-PROCESS.md`.
The executor head is in [EXECUTOR-BRIEF.md](EXECUTOR-BRIEF.md). This file is the ORDER: what a session does,
in sequence, and the exact command at each step. Read it top to bottom on every session. Paths: trunk
worktree `../UnaOS` (main), tracks `../UnaOS-orin` (hw-jetson), `../UnaOS-hw-pi4` (hw-pi4), `../UnaOS-rmbp`
(hw-rmbp). Scratch is `~/unaos-bench/scratch/<something>/`, never `/tmp`.

## 0. Open (every session, ~5 minutes)
1. Peter names the focus (a platform, or trunk). Nothing else names it.
2. Read `docs/dev/LAWS.md`, `docs/dev/QUEUE.md` (main), `docs/dev/OS/<platform>-queue.md` (that track).
3. State, re-derived, never from memory:
   `for b in main hw-pi4 hw-jetson hw-rmbp; do echo "$b $(git rev-parse --short $b) origin=$(git rev-parse --short origin/$b) main...b=$(git rev-list --left-right --count main...$b)"; done`
   and `git status --short` in every worktree. Pushed = `git merge-base --is-ancestor <sha> origin/<b>`.
4. Metal session: `~/unaos-bench/tools/bench-state.sh` (ports, holders, staged media); the butler must hold the
   port (`flatpak-spawn --host lsof -t /dev/ttyACM0`); `cat ~/unaos-bench/capture/line-acm0/marks.txt | tail -3`.
5. Write the STATE block of the platform queue before doing anything else; commit it.

## 1. Work a queue item with an executor
1. Cut a branch and worktree from the track tip:
   `git -C ../UnaOS-orin worktree add ~/unaos-bench/scratch/<name> -b exec-<platform>-<name> <track-tip>`
2. Brief = the EXECUTOR-BRIEF head verbatim (fill track, tip, who, ledger id) + the BLUEPRINT SHEETS the arc
   touches (`docs/dev/blueprint/INDEX.md`; 1-3 sheets, the BP-ids it keeps and the ones it changes — the seat reads
   them first, the front gate, measure twice) + intent, invariants, anchors
   (file:line), the DONE gate as a numbered command list with `cmd > log 2>&1; echo rc=$?`, the files it may
   touch, the ledger row it opens (next free `A<n>` in the arch ledger or `SO<n>` in LEDGER.md — grep both
   branches first), and "report by final message: sha, parent, `git show --stat`, rc list, wire shape".
   Opus. Fable only for the one key task of the round. Never `pkill -f`.
   THE pre-commit leg, for the executor before every commit and for the seat before every fold commit:
   `./arroyo gates > gates.log 2>&1; echo rc=$?` from `unaos/` (GATE-GATEPATH, B471: every host gate, ~30 s, no
   cargo; one `gate=<name> rc=<n>` line each, `GATES: <n> run <n> green -> PASS|FAIL`, exit = the worst gate's rc).
   With the flight's knob line in front it also asks whether that build's banner can be certified.
3. An executor that ends its turn "waiting on its gates" is resumed with: "poll them yourself, commit, report".
4. Its report is a claim: read its logs (`~/unaos-bench/scratch/<name>-logs/`), not its summary.

## 2. Fold an executor branch into the track
1. `git merge --no-ff --no-commit exec-<...>`; conflicts are almost always ledger rows. Resolve by UNION:
   keep every id once; when both sides carry the same id, keep the newer text (the executor's for its own
   row). Count markers = 0. Never resolve a `.rs` conflict blind: rebuild from both versions and gate.
2. `bash unaos/scripts/ledger-check.sh` rc=0 (an unpushed sha in a `fixed-unflown` row reds it: cite by name).
   `bash unaos/scripts/line-neutral.sh <track-tip> exec-<...>` (GATE-LINENEUTRAL, B94): a `.rs` file reported MOVED with
   panic-bearing sites below it means `./arroyo knoboff <knob>` is OWED for any knob that claims byte identity on it.
   `./arroyo gates` rc=0 on the merged tree (GATE-GATEPATH), the fold's knob line in front of it.
   `./arroyo foldleg` rc=0 on the merged tree (FOLDBUILD, B517): the x86 kernel + loader built under
   `unaos/scripts/image-line.env`, a fold leg beside the compile legs; the STATE cites the line as `image-line.env @<sha>`.
   `./arroyo twoboot` on the merged tree beside `foldleg` (TWOBOOT, B526): the image line BOOTED twice under QEMU — boot 1
   on a fresh volume through the first-user form to `[desktop] built` + services, boot 2 of the same image on the same
   volume to the login screen; quote its `TWOBOOT: … -> PASS|FAIL` line (a FAIL quotes the last serial line) in the merge.
3. Commit the merge with a message that carries the executor's rc list. One fold gate on the WHOLE fold
   before any card (R38), not one per branch.

## 3. The fold gate (from `unaos/`, each into its own log; artifact build LAST — test-arm rebuilds it)
```
UNAOS_TEGRA=1 UNAOS_LEDGER_STRICT=1 UNAOS_K8REACH_STRICT=1 ./arroyo check   # tegra polarity
UNAOS_LEDGER_STRICT=1 UNAOS_K8REACH_STRICT=1 ./arroyo check                 # plain
UNAOS_WC=1 ./arroyo test                                                     # x86 compositor (shared video/)
./arroyo test-arm                                                            # virt
<knob line> ./arroyo esp-jetson                                              # the flight image, LAST
<knob line> ./arroyo esp-jetson-img                                          # the whole-card image
```
Then certify the artifact, never the diff: `LC_ALL=C grep -a -o -F '<witness>' target/aarch64_esp/kernel.elf | wc -l`
for every family the flight needs, and a control string that must be 0.
The rMBP panel on x86 QEMU (ZOOMPANEL B842): `UNAOS_FBW=2880 UNAOS_FBH=1800` arm the default VGA at that size (`xres`/`yres`/`edid`/`vgamem_mb`)
and the loader picks it when OVMF offers it; `UNAOS_PPI=221` is the ppi the scale is taken from (2.0). The leg: those three plus
`UNAOS_WC=1 UNAOS_FACET=1 UNAOS_QUARRY=1 UNAOS_FTDIRX=1 UNAOS_QEMU_FULL=1 ./arroyo test 240`, scored by `scripts/specs/x86-panel.spec`.
The Pi desktop (PIDESK-SPEC B878): `./arroyo kernel8-test --desk 300` (= `UNAOS_PIDESK=1`) is scored by `scripts/specs/pi4-regression.spec`, then
`scripts/specs/pi4-desktop.spec` (the armed desktop's REQUIREs); a new `desktop_firmware` line goes OPTIONAL+FORBID in the first and REQUIRE in the second.

## 4. Stage and card (Orin)
1. Stage the tree (never a `target/` path to Peter):
   `UNAOS_SEAT="<who — the tool still calls it a seat>" ~/unaos-bench/tools/stage-orin.sh unaos/target/aarch64_esp <prefix> <sha40> <branch> "<KNOBS>" "<effective-features from the banner>" "<one-line header>"`
   → `~/unaos-bench/flash/orin/<prefix>-<UTC>-<sha7>/` + MANIFEST + `max_vaddr` (the boot's identity).
2. The whole-card image goes BESIDE the staged dir as `<name>.card.img` (NEVER inside it — `--src` copies the
   whole tree onto a 127 MiB FAT), with its sha appended to `~/unaos-bench/flash/orin/MANIFEST`;
   `python3 ~/unaos-bench/tools/validate-manifest.py ~/unaos-bench/flash/orin/MANIFEST --quiet`.
3. Before it is a card: parse the image's FAT boot sector and assert clusters ≥ 65,525 (A58). Dry-run both
   writer modes (`media-writer.sh --image <img> --target /dev/mmcblk0` and `--src <name> --target /dev/mmcblk0`);
   readability needs sudo, everything else must PASS.
4. Playbook: overwrite `~/unaos-bench/PLAYBOOK-orin.md` (watch list FIRST, then the card lines, then
   known/expected), `SendUserFile` it. Mark: append to `~/unaos-bench/capture/line-acm0/marks.txt`
   (`MARK <name> <sha7> boot1 staged-armed card=<name> elfmax=<max_vaddr> … raw=<bytes> orin=<bytes>`).
5. Waker: edit `~/unaos-bench/tools/waker.conf` (OWNER, `A_ANCHOR`/`B_ANCHOR` = current byte sizes of
   orin.log/raw.log, `A_PAT=` empty for growth first), start `sh ~/unaos-bench/tools/waker.sh` in the
   background. It exits on the first event; re-anchor and restart it after every fire. The idle port drips
   single NUL bytes, so a growth wake can be one byte.
6. Two lines to Peter, in order, and nothing else:
   `sudo ~/unaos-bench/tools/media-writer.sh --image <path>.card.img --target /dev/mmcblk0 --write --erase-target`
   `sudo ~/unaos-bench/tools/media-writer.sh --src <name> --target /dev/mmcblk0 --write`
   The second writes the FLIGHTID; score every boot by `KELF min=0x0 max=<max_vaddr>` and the boot volume
   serial FIRST. The Orin boots our MBR card from the native microSD slot only when the FAT32 is FAT32 by
   cluster count; from a USB reader it always did.
7. The list (BOOTLIST B817, R132; BOOTLISTARM B874): the flight's fixtures ride every board's card as `TESTS.LIST` (ONE file,
   `unaos/fixtures/TESTS.LIST`, staged verbatim by `esp-x86`, `esp-arm`, `esp-jetson[-img]` and `kernel8` before each card image is
   built; the QEMU lanes never stage it; `UNAOS_BOOTLIST=0` on the verb leaves it off, for a card whose first act is an install:
   `set -a; . unaos/scripts/image-line.env; set +a; UNAOS_BOOTLIST=0 ./arroyo esp-x86`, and the boot says
   `[bootlist] list=absent path=/boot/TESTS.LIST (nothing runs)`; `TESTS.HEAVY` = `boot2` moves the HEAVY tier to boot 2); the kernel runs it at `[desktop] built`
   on the rMBP, the Pi and the Orin. Grammar, one fixture per line: `[tests] <verb> [<one arg>] [@<n>[s]] [@<board> …]` — `@<n>` the
   budget in seconds (default 60, max 3600; an overrun is ABANDONED: `:: <VERB>: -> SKIP(budget <n>s) ::` + `[bootlist] abandoned …`,
   a later return `[bootlist] late … late=<n>`); `@<board>` (a letter first: `rmbp12`, `pi4`, `orin` = the kernel's `boot::OLDEST`)
   limits the line to those boards (several tags = any of them; untagged = every board; a line for another board is counted `other=`);
   `#` starts a comment; `HEAVY:` puts every later line in the heavy tier. Nobody types fixtures over the door: the seat edits the list
   before staging and reads `:: BOOTLIST: ran= pass= fail= skip= heavy= ms= ::`, `[bootlist] tally abandoned= late=` and the per-fixture
   lines off the wire.

## 5. Read the wire
`LC_ALL=C tail -c +<mark byte+1> ~/unaos-bench/capture/line-acm0/raw.log | tr -d '\000' > <scratch>/wire.txt`,
then `awk 'index($0,"<token>")'` — never bare grep. Faults: awk for `PANIC|[Pp]anic|SError|EXCEPTION|RAS Uncorrectable|-> FAIL`
and READ the hits (register names contain EXC; instruments say "panic-fallback"). GPU rung verdicts:
`docs/dev/evidence/orin27/scorer-ga10b4.sh <log> 4a|4b|4c`. The capture goes into
`docs/dev/evidence/<round>/` with its KELF line in it (the ledger gate refuses an unanchored excerpt).

## 6. Ledger and queues, the turn it happens
Every finding: one row (arch ledger `A<n>` / shared `SO|SP|SR<n>`), 7 cells, no literal `|`, no scratch
paths, no unpushed shas. Every job or fact: the platform queue if it needs that metal, `docs/dev/QUEUE.md`
otherwise, and the OTHER platform's queue when it touches it. Commit as you go; nothing waits for close.

## 7. Land a track into main
1. Fold trunk into the track first: `git -C <track> merge --no-ff main` (conflicts by union; arroyo cfg
   lists by union of features — check no feature vanished from any leg).
2. Review panel: one Opus agent, READ-ONLY, scoped `main..<track>`, told NOT to run check/test if your gate
   already is; it reports ACK/OBJECT with findings per commit. Every OBJECT item is answered in code or
   ledgered before the merge; the merge message lists them. The panel IS the review — there is no peer.
3. `git merge-tree --write-tree main <track>` rc=0, then in `../UnaOS`: `git merge --no-ff <track> -F <msg>`;
   shape: `git log --pretty=%p -1` shows two parents; `bash unaos/scripts/ledger-check.sh` rc=0;
   `UNAOS_LEDGER_STRICT=1 UNAOS_K8REACH_STRICT=1 ./arroyo check` rc=0 (and `test`/`test-arm` when code moved).
4. Level the others: `git -C <other track> merge --ff-only main`. Record in QUEUE.md STATE.

## 8. Close
The queues say everything (state, what flew, what is open, what may be wrong, the push line). No file
outside git. Never push: Peter pushes. Say the push line once.

## The RESCUE BATTERY (end of day, Peter's machine)

On the pushed tip, once: `cd unaos && ./arroyo check` (both arches), `./arroyo gates`, `./arroyo foldleg`, then with `scripts/image-line-pi.env` sourced `./arroyo kernel8`, and `./arroyo esp-jetson` on the Orin line. A red is a fold that was not measured (LAWS §8): the seat fixes it the next morning before any new arc is cut. Nothing in this section runs on the cloud (R113 holds for the seat: compile legs and doc gates only, and after 2026-10-19 the compile legs run once per fold batch, not per fold). OPTIONAL (PANELBATTERY, rmbp-ledger B867, the seat's call): the §3 x86 panel leg, scored by `scripts/specs/x86-panel.spec` — its result is reported and a red does not block, until flight 38 reads the panel lane on metal.
