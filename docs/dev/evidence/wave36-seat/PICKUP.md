# What waits behind the self-hosting push (cloud seat, written 2026-12-30)

The owner turned both seats to the core system and self-hosting on 2026-12-30. On the same day the cloud seat's container was
replaced and its disk lost. This file is the list of what to pick up afterwards, kept in the tree so that it survives the next loss.
Everything named by sha is on the remote.

## 1. Host Aether: nine cures that were made and LOST, to be made again
Branch `exec-rmbp-aetherimg` stands at 14a60924b (on trunk). An executor then cured the faults below on that branch; none was pushed and
the code is gone. The designs were measured against Chromium, passed by the seat, and accepted where they touched the bench. In order:
- SR2042 a blob: address is its maker's alone, by every use (js/host.rs local_script, api/subdocument.rs).
- SR2045 every road that sends another window elsewhere asks windows::may_navigate (seven setters, open by name); an auxiliary
  window's opener may send it; cross-origin frames were to be measured and pinned first.
- SR2041 `__proto__` in js/broadcast.rs `de` case 'O' defines an own property; Map, Set, arrays, Error.
- SR2043 frames_windows.rs MAKER: the other traps of HTML 7.2.3 for cross-origin window and location.
- SR2048 isSecureContext: one `secure` answer in frame_identity::Identity; data: false, blob: by its origin, a secure frame in a
  plain-http page loses caches, locks, service workers; workers get the name.
- SR2102 Cross-Origin-Resource-Policy on pictures, script-added sheets and film: one question added to gneiss_pal api/hops.rs
  (`answer(url, fields)`, default yes), put to final and cached answers.
- SR2103 a page keeps the policies it came with (found on the way).
- SR2047 COEP require-corp and credentialless for frames, pictures, scripts, sheets, fetch, workers; crossOriginIsolated stays absent.
- SR2101 generic `serif`, `cursive`, `fantasy` fall to the generic itself when the named face is refused; `monospace` pinned.
- SR2126 (designed, not finished) nested dispatch depth: a count of 44 in `invoke`, and `stack_floor` in js_core's Vm (default 0 =
  today's behaviour) as ONE commit of its own, which the bench has agreed to keep at the join; holes (a) run_classic and (b)
  custom-element reactions of an element that changes itself.
Still open and never started: SR2096, SR2098, SR2099, SR2100, SR2117, SR2079, SR2021, SR2023, SR2050, SR2054, SR2095, SR690 (bold in
a variable web font), the walks of HOST-WALKS (js/dom.rs clone_node, node_equals, namespace lookups, XMLSerializer; js/range.rs
extract_or_clone; js/html.rs innerText; dom/mod.rs import_subtree), AETHER-DEPTH-HOST-LEFT (needs the bench's cores), the bench's rows
HOSTADDRESS, HOSTMIXED, HOSTSAMESITE, and wpt_apis / wpt_dom printing passed for 48 tests that judge nothing.

## 2. CAD and FEA
On trunk: the fifth ten parts and CAD limits (exec-rmbp-cadjoin 5b73b8c58), warm studies and materials (exec-rmbp-feamulti 2de0578d9).
Parked, each at its last pushed commit; uncommitted files in both worktrees were lost with the disk:
- `exec-rmbp-vugmesh` 0ef88f85e (the mesher; 4 files were uncommitted).
- `exec-rmbp-thumbmore` 4d489e886 (thumbnails; 13 files were uncommitted).
Open rows: SR2105 (three roundings in one corner), SR1993, SR1994, SR2121 (callers meshing with no stop; face_choices 18.7 s a mesh;
a design is wanted first), SR2122 (one nearly flat ellipse sets the mesh step), SR2123 (opening runs on the window's thread; the
slowest kept document takes 5.0 s). For the owner to look at: frames feathread 05, 06, 08 and feawarm 01 would read otherwise if
re-made; drill sizes 6.8, 8.8 and 10.8 mm are recalled, not looked up.

## 3. Readers and media
The one hevc_core is the bench's exec-hevcjoin (b263cd1fc and a further sha to come); the cloud's verdict is ACCEPT WITH NAMED CHANGES
(exec-rmbp-hevcaccept 78440f32e). At the trunk join: gneiss_pal dsp/image.rs is merged three ways and keeps SR1680, 1698, 1699, 1788,
1830, 1834; our budget.rs goes; mesh_core, step_core and still_core move to budget_core (frozen at ee738cd63). The cloud runs its six
hevc test files and the probes once more on the bench's final sha. Open, ours: SR2117 (no bound on one page's pictures together).

## 4. Seat debts
RULINGS.md rows not yet written: R140, R144, the owner's rulings of 2026-12-29 and 2026-12-30 (four executors; kernel compile at this
seat allowed for self-hosting; the musl toolchain may be downloaded; self-hosting only until further word). Six old worktrees were
never examined and are gone with the disk; their branches, if pushed, are on the remote: aetherfonthermetic, fatchainswap, join,
ledgergate, ledgerowner, sheets. The 20 tests that compile files of docs/dev/evidence in are the bench's to move.

## 5. How a lost container is survived
Every executor commit is pushed within minutes by a seat process. Notes for the owner and the bench are written inside the tree's
evidence folders, not only in scratch. Nothing that matters is left uncommitted across a hand-back.

## 6. What the large join must bring to our tree (added 2026-12-31)
Faults that are in OUR tree today, known, and not cured here because their source is the bench's. None is reached by a boot, since no boot
is made from our tree before the join. Each comes with the bench's side when the two trees are joined:
- **Lock-screen keys reach a running Linux program** (kernel, linuxabi key pump). Shown in a boot on the bench's tree: 14 of 14 keys of a
  typed password went to the program. Cure: bench's exec-selfhost, patch `lockkeys-join.patch` at 03c08540e; it does NOT apply to our
  older copy (linuxabi/mod.rs, main.rs conflict). Two older leaks beside it (a full event ring; a program outliving its window).
- **A HEIC or AVIF can ask for unbounded bytes** (`Heif::data`, demux_core heif.rs:230 in our tree has no cap; the bench's has).
- **A zero-filled H.265 sample counts no loss** and later pictures are decoded over a made-up reference and shown as good (hevc_core at
  6d0a670f3, which exec-rmbp-decjoin holds). Cure: bench's exec-hevchold (SR10879), which also holds the last good picture through a loss.
- **hevc_core's three seam files** (Cargo.toml, lib.rs, nal.rs) go back to the bench's when their h264_core comes whole (our SR2240); the
  kernel's video player stating its room is the owner's to allow (a guarded file).
- **A core that never takes its timer tick** while a Linux call waits by yielding with interrupts masked, so nothing asleep on that core
  wakes (the scheduler's run loop, if ours is as the bench's was). Cure: bench's exec-selfhost 42973db1a.
  CAUTION (bench note 125): that cure is TAKEN OUT of their first-boot tree: with the key patch beside it the keyboard stood
  still for 2.5 s in one boot of five while a password was typed. Take it only at the sha the bench names for it.
- **A card made by esp-x86 carries a test list the kernel runs by itself at the first desktop** (disk-full, trash, uninstall,
  lock-screen tests; two of ten minutes and more). A first-boot card beside an install is made WITHOUT it (the bench's new knob,
  default unchanged). Our card steps (exec-rmbp-decjoin) must take that knob before any card of ours goes near his machine.
- **A false dialog right after the first login** ("Notifications are off ... after the system is repaired", 5 of 18 boots on the
  bench), from a busy read taken for an unreadable program (video/deskprog.rs); and **after a cut install, a start from the stick
  took the half-copied volume for the computer's accounts.** Both cured on the bench's exec-storage-boot1.
- **fsck --repair freeing a live file's blocks** after one zeroed sector of an unsealed inode block (our design reader's probe,
  exec-rmbp-advcures REPORT-3.md); the bench cures it on exec-finetimes.
- **Our older Linux layer** as a whole: everything the lane and the readers found is cured, or being cured, on the bench's side only.
The tree that holds everything of ours is `exec-rmbp-decjoin`; `exec-rmbp-unite` is the same without the card steps and the decoder join.
