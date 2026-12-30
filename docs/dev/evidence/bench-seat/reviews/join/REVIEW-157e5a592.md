# Review of the fix round on exec-join: 884f9699a..157e5a592

Read by sha only (`git show`, `git diff`). Nothing was built, booted or run; every statement below is a reading of the code.
Ten commits; the code ends at 8d9af4a73. Paths are under `unaos/crates/kernel/src/` unless they start with `unaos/`.

## Verdict

**The round can go forward. No new fault of high severity was found.**
Of the 21 old items, 18 are closed and 3 are partly closed (F1, F2, F11). None is open.
Eight new findings, F21 to F28. Fix **F21** (the accounts question does not ask every disk) and **F22** (the "read-only" accounts road
writes to a disk) before this round is called the end of CARDACCOUNTS, and **F23** (the wall's WITNESS row can be passed with one
`include!`) before more WITNESS rows are added. The rest can be queued.

## The old findings at 157e5a592

| Item | State | Where | Note |
|---|---|---|---|
| F1 | partly closed | `unaos/libs/fs/wholefile_core/src/seat.rs:757`, `:826`, `:908`; `fs/users.rs:775`, `:5628` | The case reported (SD card beside a root with no accounts) is closed. Disks outside the four places are still passed over: F21. |
| F2 | partly closed | `arch/x86_64/linuxabi/sys.rs:1138`; `vm.rs:602`, `:1072` | Closed for the caller's own mapped pages. Other programs' pages are the stated limit (SR10442). The SD card's held-back directory entry is F24. |
| F3 | closed | `shell.rs:2525`, `:2539` | History, variables and the walk go at Log Out. `redact` covers `adduser <name> <pw>` and `login`. The copies in `shelltask.rs:236` are of `session.history`, not of this list. |
| F4 | closed | `smolnet.rs:730`, `:741`, `:753` | A wait clears its own place only. |
| F5 | closed | `video/quarry/undo.rs:284`, `:527` | Leftover: `same()` (`:306`) still answers yes when the inode cannot be read; a top entry that never reads again blocks the older ones. |
| F6 | closed | `fs/vfs.rs:1965`, `:1977`, `:1997`, `:2099`, `:2128`, `:4946` | The comments at `:1977` and `:1997` cite SR10438; the row is SR10449. |
| F7 | closed | `smolnet.rs:1085`, `:2156`, `:2181` | `resolve` only. `sntp_sync_once` (`:1908`) has the same shape and still closes by slot number. |
| F8 | closed | `smolnet.rs:505`, `:537`, `:854` | A marked stack is dropped, the generations move on, the idle service builds the next one. |
| F9 | closed | `fs/users.rs:2230`, callers `:2275`, `:5012` | See hunt 2. |
| F10 | closed | `shell.rs:9497`, `:9571`; `fs/users.rs:1028` | The question has its login and goes at Log Out; the folder lives in the prompt. |
| F11 | partly closed | `fs/users.rs:3202`, `:3214`, `:3229` | Closed while the machine stays on. `FIRST_HALF` is in memory only: after a power cut or restart between row and password, the count is 1, the form does not come back, and the account has no password and is not administrator (the role is saved with the password). The machine then has no administrator. |
| F12 | closed | `prefs.rs:499`, `:3131`; `fs/pathauth.rs:1602`; `power.rs:339` | At most 2 s. The clock used moves with interrupts masked on both arches, so the loop ends. |
| F13 | closed | `fs/assoc.rs:84`; `fs/attrfacts.rs:507` | |
| F14 | closed | `fs/heldhome.rs:466`, `:812` | |
| F15 | closed | `fs/bootdisk.rs:1472`; `fs/mountcache.rs:405`; `fs/vfs.rs:6039` | |
| F16 | closed | `fs/heldhome.rs:1138`, `:1162`, `:1164` | 48 KiB on both arches. The builder's depth figure leaves out calls through pointers, and says so. |
| F17 | closed | `video/panicscreen.rs:302`, `:325`; `arch/x86_64/stackguard.rs:245`; `arch/x86_64/gdt.rs:79` | Leftovers in F27. |
| F18 | closed | `shell.rs:9618`, `:9622` | `fs/jobs.rs:640` has the same fault and is queued (JOBSLATELINE). New edge: F26. |
| F19 | closed | `net_sntp_client.rs:153`, `:171`, `:328` | One foreign datagram still ends the try (`:170`), the next try comes 1 to 60 minutes later. The x86 client (`smolnet.rs:1900`) checks neither sender nor mark. |
| F20 | closed | `fs/heldwit.rs:121` | |
| GENET | closed | `arch/aarch64/genet.rs:1457`, `:1475`, `:1540` | See hunt 5. |

## New findings

### F21. MEDIUM. The accounts question does not ask every disk

`fs/users.rs:5272` (`rung_source`) knows four places: the default block device, the SD card, **the first** SATA disk
(`ahci_port_at(0)`) and the NVMe disk. `elsewhere` (`seat.rs:757`) and `accounts_elsewhere` (`users.rs:5628`) ask those and only their
FAT root file. Not asked:

- a second SATA disk (elsewhere the kernel walks all of them, `fs/bootdisk.rs:2466`);
- a USB disk that is not the default device;
- the accounts file on a UnaFS volume that is not the bound root. The probe reads FAT only.

Scenario: a machine whose accounts are on its second SATA disk is started from a fresh stick. The form opens and the new person
becomes administrator, which is F1 again on another disk.

The ledger row (SR10438) says "every fixed disk answered". The code asks fewer fixed disks than that, and also asks the removable ones.

Fix: ask every enumerated disk, or write the limit in SR10438 and queue the rest.

### F22. LOW/MEDIUM. Accounts used "read-only" from another disk still cause writes, on whichever disk comes first

Native root without accounts, card with accounts: `seat.rs:828` gives `Pin::None`. `seat_adopt` sets `SEAT_FAT` (`users.rs:5582`),
pins nothing, and calls `store_settle_owed` (`:5597`). That asks `store_mount` (`:2789`), which without a pin falls back to the old
ladder (`:2783`): the first registered disk, usually the stick, not the card that was adopted. Then:

- `store_id_settle` (`:4484`) reads its mirror from that disk and, as the seat is not UnaFS, writes the **card's** store id into it;
- `heldhome::move_recover` (`:4529`) runs on it and may finish or undo a move there.

Every other `store_mount()` caller also reads that disk (`homeuid_*`, `store_volume()` at `:4956`). The comment at `seat.rs:823`
says that with a native root no FAT is written. Account saves are refused correctly (`store_mount_write`, `:5754`).

Fix: keep the adopted place and volume for reading, and skip `store_settle_owed`'s writes when `Pin::None`.

### F23. MEDIUM (gate only). One `include!` takes a WITNESS file into every kernel, and the wall stays green

`unaos/scripts/kernelwall-check.py:1573` looks for the file's name in the code **with string bodies blanked** (`lex2`, `:150`).
`include!("fs/heldwit.rs")` holds the name only in a string. `check_includes` (`:1747`) lets any literal inside the kernel folder
pass, because such files are counted elsewhere; a WITNESS file is not counted. The `#[path]` check (`:1566`) does not cover `include!`.

So a real kernel file can pass as a witness: a `mod` line under the witness, plus one `include!` from a file of every build. Its size
and its app names are then counted nowhere.

Fix: refuse any `include!` whose target has a WITNESS row, and add that plant to the self-test.

Related, not a hole in the script: "in no kernel that ships" depends on how images are built. `UNAOS_WITNESS=1` is honoured by every
verb, and the feature `xhcikbd` turns `witness` on (`unaos/crates/kernel/Cargo.toml:1057`). The two files registered today also need
`tests-at-boot`; the wall does not ask for that.

### F24. LOW/MEDIUM. `fsync` on the internal SD card answers 0 with the file's length not on the card

`fs/fat/replace.rs:339`: in a build with `sdhcblk` and `sdw`, a file that grows on the SD card has its directory entry (first cluster
and size) held back in memory. `sys.rs:1138` says "a `write` is written through" and never calls `fat::flush_pending_dirent`; nothing
under `linuxabi` does. A power cut after a good `fsync` can lose the file's new length. Older than this round; SR10442 does not name it.

Fix: flush the pending entry in the `fsync` arm.

### F25. LOW/MEDIUM. A built-in disk that keeps failing blocks the first setup for good

`seat.rs:762`: any place other than the root that answers `Failed` stops the first-user form, with no end. The advice
(`:1009`) is "Shut Down, remove the other disk", which nobody can follow for a soldered or built-in disk, and the screen does not
name the disk. A machine that has accounts on its own root is not affected (`:804`, `:915` return first).

The later check has a smaller form of this: `accounts_elsewhere` counts a disk that is only **busy** as holding accounts, and the
form says "Another disk may hold accounts. Restart." (`users.rs:3213`) where trying again would do.

Fix: name the disk; say "try again" for busy; the owner of the project decides whether a person may go on past a dead disk.

### F26. LOW. A `homes` job can act and say nothing

`shell.rs:9618`: `LineMark::enter` can fail while the login is still open (every place taken). Line `:9619` looks only at the login
generation, so the job runs; line `:9622` then drops the answer. The person sees nothing, though the folder was given or trashed.
The rule of `LineMark` (`fs/pathauth.rs:1447`) is that such a line is not to be run.

Fix: when `mark` is an error, do nothing and say its words.

### F27. LOW. Two edges of the panic road

- `under_way()` (`panicscreen.rs:319`) is true on **every** core between the first note and the seal. A task on another core that hits
  its guard in that moment calls `finish_out_of_stack`, which claims `FINISHING`; the real panic then finds itself "nested" and writes
  no log. The restart still comes.
- `LOG_STACK` (`:296`) has no guard page, and `caller_stack` (`fs/unafs.rs:5186`) measures the room against the task's own stack, not
  this one. If the volume is unbound at that moment, the choice between binding here and on the 64 KiB worker rests on two unrelated
  addresses. The builder's figure (19048 of 65536 bytes) does not say whether a bind is in it.

### F28. LOW. The disk-fixture turn is not given back by a fixture that is killed

`tests.rs:117`: the turn goes back in `Drop`. A `tests <name>` job ended by Ctrl-C never runs it, and each later disk fixture then waits
180 s (`:93`) and runs beside nothing. `sched` already clears the marks of a reaped job in other places; this needs the same.

## The six hunts

1. **F1's rule.** *Take-over:* a planted disk cannot replace accounts that exist. A native leaf with accounts returns first
   (`seat.rs:804`), and so does the root's own place (`:915`). It can win only on a machine with no accounts, where the person at the
   keyboard could fill in the form anyway. There it puts its own login in place of the form until it is taken out and the machine is
   restarted. *Lock-out:* F25, only before the first account; two holders give a refusal that says what to do. *"Fixed":* the code has
   no such test. Places 2 and 3 are marked internal, 0 and 1 removable (`users.rs:5287`), and all four count alike.
2. **F9's opener.** No caller builds a prompt by hand. `Prompt {` stands only at the type and at the idle constant
   (`users.rs:2110`, `:2133`); `live = true` only at `:2234`.
3. **The disk turn.** It is compiled into every build, with no `cfg` (`tests.rs:90`), and does something only when one of nine named
   fixtures runs. It cannot lock up: the same task passes, another waits at most 180 s and then runs. The boot list can be held that
   long. See F28.
4. **The mapped-page write.** The dirty bit is cleared, the translations are flushed, then the bytes are read (`vm.rs:633-645`). A store
   made during the write sets the bit again and is written next time. A failed page gets its bit back. The descriptor lock is dropped
   before the write (`sys.rs:1141`). The program's own lock is held across the disk wait, as `msync` already did. The builder's limit is
   stated truly. Not stated: a process with no captured user (`vm.rs:604`) is answered 0 without a look.
5. **The GENET rule.** A caller that is masked, preempt-off or off a task tries once (`genet.rs:1463`), so none can spin. `raw_tx` may
   sleep 20 ms while its caller holds `NET_SERVICE`; the only takers are the `net9` task (`:3154`) and the bring-up (`:3452`), so
   nobody spins on it.
6. **The WITNESS row.** F23. The bare line, `any(..)`, a second `mod` line, a `#[path]` and a naming in code are all refused.

## Looked for and not found

- An endless save loop at Log Out or Shut Down with interrupts masked: x86 `ms()` runs on the TSC, aarch64 on its counter.
- A logout step lost for want of a place: six modules register (settings, shell, shell task, Dock, export, screenshot), eight places.
- A difference between `bootdisk::live_table()` and the shell's table: the second is the first plus the shell's own stamp.
- `writeheal::tell` reaching the disk again: it posts a notice, after the attempt's lock is released.

## Not read

- `unaos/libs/fs/wholefile_core/src/seat_check.rs` beyond its diff; the fixtures' own verdict logic beyond the diffs.
- Every caller chain of the aarch64 strip press; the builder's statement that none is masked was not followed to its end.
- Object code: no stack depth was measured here.
- The scrollback of the shell window across a Log Out.
