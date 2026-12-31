By reading, is "Saving is paused" on a stick boot a false alarm about a write that merely had to wait, or can something he did be lost: **CAN LOSE the disk's lock (its key and the 24 words), without a word on the screen.** About the write itself it is a FALSE ALARM: a save refused as Busy was never sent, and the disk holds the last good state. But the pause is real while it stands: changes are refused. If the key slot's write falls into it, the volume stays unkeyed and only the serial line says so.
**Why the boot log can pause the volume:** there is one mount and one root record, and the log's save ends in the same root write as everybody's (F2). **Is 8 a bound in time: NO.** It is a count. Between tries there is one `hlt`, at most 1 ms (none if the caller is masked, then microseconds). A USB command longer than about 10 ms makes every later try fail at once, so all 8 can be gone about 17 ms after that command began (F1).

Tree 79abb1720, by reading only; nothing was run. Paths are under `unaos/crates/kernel/src/`, `fs.rs` is `unaos/libs/fs/unafs/src/fs.rs`. `STICK-BUSY.txt` is NOT in 79abb1720 (`git show` says the path does not exist), so I have not read it; your message is my only source for the runs.
**Order of knowing:** the builder's account reached me after I had read the code for (1)-(6) but BEFORE I had written my answers down. So this is my own read, not a sealed one. Where the account added something I had not reached, I say so.

## Findings, HIGH first
**F1 HIGH, READ. The mount is the least patient user of the stick.** A save's last step (the root write) and every read under the mount run masked. A masked claim spins at most 10 ms, and only if the holder is a block command on another core (`drivers/block.rs:4330,4382-4422`); otherwise Busy at once (:4398). A holder that has waited 10 ms withdraws its mark (`drivers/xhci/mod.rs:11650,19457`; `block.rs:4815`), and from then on every masked claim is refused at once. Then 8 tries with one `hlt` between (`fs/unafs.rs:915,1079,1089`; tick 1 kHz, `arch/x86_64/apic.rs:162`). The 2 s budget there is only an upper cap. Unmasked callers of the same disk wait up to 6 s (`block.rs:5662`), and the driver itself allows one command 3 x 2 s (`xhci/mod.rs:1184`).
**F2 HIGH, READ. A write that was never sent is called "in doubt".** `commit_flip` arms the doubt before the write (`fs.rs:2564`) and marks any error `write_failed` (:2573). The block layer knows better (Busy = nothing sent, `fs/unafs.rs:308` and below), but the crate gets only text. The look-back (:5687, `look` :1101) runs in the same masked microseconds, meets the same holder, and one refused read is enough for Unknown. Even when a later look succeeds and shows a whole, valid root, the code only classifies and does not settle (:5701-5708). Then the mount is closed.
**F3 HIGH, READ. Keying that meets Busy or a pause fails silently.** `fs/users.rs:4091`: any failure gives one serial line (:4068), key dropped, no words. `video/login.rs:1187` then finds no words and opens the desktop. Nothing tries again.
**F4 MED, READ. The eight tries can be a result of the pause, not its cause.** Try 1 closes the mount; the disk is next asked after 1 s (`fs/unafs.rs:8212,8294`), so tries 2-8 are refused at the gate and restarted (:8347, :1008) within ms. "8 restarts used up" therefore does not mean that the disk was busy eight times.
**F5 MED, READ. One failed flush ends the boot log until restart.** `fs/bootlog.rs:179` sets FAILED and the task ends (:129). The rest of the boot is not on the disk, exactly when it is wanted.
**F6 MED, READ (narrow). Keyed, but words never shown.** If the slot's write answers an error after it landed, the first look-back is Busy and a later one finds the new bytes, the crate says Ok (`fs.rs:2246`). The Busy mark is still set and no commit was counted, so the closure runs again (`fs/unafs.rs:1008`), meets `AlreadyKeyed` (`fs.rs:2346`) and is reported as "slot-write". The words are dropped; the password does open the disk.

## (1) Who meets Busy from the stick
Busy comes only from the one controller loan (`block.rs:72`), never from the stick. Holders: any block command, the poll task each tick (`xhci/mod.rs:17845`), and the main loop's direct claims, which are unmarked and so refuse a masked caller at once (`main.rs:5933`, `pal.rs:2063`).

| Caller | On Busy | Right for a disk taking its turn? |
|---|---|---|
| Transaction's reads and block writes, no root landed | whole call again, 8 tries (`fs/unafs.rs:1008`) | right idea, bound too short |
| Same, when a root did land | not run again (:1029) | yes |
| Split save's block writes | wait up to 6 s, no mask (:4879) | yes |
| Root write | doubt, look-back, pause (`fs.rs:2564`) | **NO: "busy" taken as "unknown outcome"** |
| Look-back and clean-up reload | no wait; pause (`fs.rs:1101,5767`) | **NO** |
| Reopening | 1, 2, 4 ... 60 s; one Busy read fails it (:8294) | mostly |
| Key slot (block 0) | 3 looks, put back, then "at risk"; caller gives up (`fs.rs:2236-2265`) | **NO: "busy" taken as "failed"** |
| Boot log | gives up for the boot (`bootlog.rs:179`) | **NO** |
| Accounts | form says so; can be sent again (`users.rs:3298`) | yes |
| Flush, on USB | no command sent, never Busy (`block.rs:6207`) | see (6) |
| Installer's reads | up to 6 s each, 5 tries (`install/unafsmirror.rs:130`) | yes |

## (2) The road to the end
- **What is told apart (READ).** An error after sending arrives as Io, one before as Busy: the block layer separates them, the crate does not. "Settled" needs block 0, both root slots and every block of that commit read back.
- **"Until remount" is not true here (READ).** The kernel reopens by itself with no restart (:8294), then makes an empty save to prove it. It asks only when some call uses the volume. After 3 errors that are not Busy it goes read-only until restart. A restart cures both, since a mount takes the last valid root.
- **What was answered Ok is kept (READ),** apart from (6). What is refused meanwhile: accounts say so on the form, settings by notice (`prefs.rs:3382,3388`), the key and the log only on serial. I did not check every other program's save (NOT REACHED).
- **Why the third pause had no dialog (PARTLY READ: I did not list every caller).** Closing the mount owes no dialog. One is owed only when an ASK fails 5 s or more after the pause began (:8137,8322). The log's task has just ended (F5) and the installer never uses the mount while copying, so nobody asks: the pause can stand unseen. If the first ask succeeds, there is no dialog either.

## (3) What the copy carries
- **The disk, never the paused mount's memory (READ).** `clone_span` reads through its own device (`unafsmirror.rs:111`), so it carries the last root on the stick. For a root write that was never sent that is the old root, whole.
- **A truly doubtful slot is also harmless (READ).** It gives the old tree or the new, both valid. Stretches written meanwhile are copied again, and check and grow then run on the copy itself.
- **The user is in it (READ)** if the form said Ok.
- **The stick's pause can neither end the install nor spoil the check (READ),** once copying has begun: `install/` uses the mount only before the first write (`selfinstall.rs:292`). The copy's long reads do starve the log (F1).
- **The install does not look for a pause (READ).** On "refuse while paused": the reading gives no reason of safety for it, and it cannot catch a pause that starts during the copy. Better: let the volume reopen, bounded, and refuse only if it does not. What does deserve a check there is an UNKEYED volume (F3).

## (4) The boot log
Its own task, every 4,096 ms while there is anything new, the WHOLE log again each time, up to 256 KiB (`bootlog.rs:32,173`; `flight_recorder.rs:89`), then a truncate as a second transaction (:175). It is the only large regular writer I found, and the one most often at the root write; the other side of each collision is a read or a poll. "Main source" is therefore PARTLY READ. Settings, thumbnails and census in the first minute: NOT REACHED.

## (5) The dialogs
One on the glass, one waiting, further ones dropped (`video/dialog.rs:195-207`). The waiting one opens only when the first is answered or withdrawn (:454). `post` answers true for a QUEUED dialog, so `ending shown=1` (`selfinstall.rs:587`) means "taken", not "on the glass": READ. "Saving is paused" hides the ending until he presses OK or saving works. So can any other error there: "Two disks with UnaOS", "Storage read-only", "File not saved", "Accounts are read-only", the folder notices. If one of them is already waiting, the ending is lost (shown=0).

## The builder's six points
1. **CONFIRMED BY MY OWN READ.** `users.rs:3298,3300,4090-4094`, `login.rs:1187`. One addition: an account save that said "failed" may still be there at the next start, because `USERS.NEW` is adopted (`sysleaf.rs:152`, `users.rs:5569`).
2. **CONFIRMED.** F3; the copy of an unkeyed volume passes, `unafsmirror.rs:233`.
3. **CONFIRMED** (`fs.rs:2265`, `users.rs:4092`), only for an error AFTER sending; for a pure Busy the slot is not on the disk. The code also has a second way there: F6.
4. **CONFIRMED.** F2. It also says it when the look-back later succeeds (`fs.rs:5701`).
5. **CONFIRMED in substance, DIFFERENT in detail.** Refusal is not always at once: up to 10 ms of spinning if a marked holder runs on another core (`block.rs:4382`). A claim is per command, not per sector. Only the masked parts are affected.
6. **CONFIRMED.** `block.rs:6194,6207`; `fs/unafs.rs:422` says it on serial once.

## Every state after his first session
| Stick | How | Does he know | The install carries |
|---|---|---|---|
| Keyed, words seen | normal | yes | keyed copy; same password and words |
| Unkeyed | F3 | **no; only that no words came** | **the unkeyed copy, without a word; "This disk is locked" never comes** |
| Keyed, no words | builder's (3), F6 | **no**; the next start asks for the password, which works | same session: refused before the first write, "opens only with its key" (`selfinstall.rs:293`). While still paused memory says "unkeyed", so it starts, and fails at the check (`unafsmirror.rs:232`). **After a restart and password: a keyed copy, without a word that no words exist** |
| Unkeyed, holding 24 words | power lost early, below | **no: he believes it keyed** | **after a restart from that stick: the unkeyed copy, without a word** |
| Unkeyed and told | no such state in the code | - | - |

PARTLY READ: how `root_key` is filled after an unlock at start I take from pass 2.

**Pulling the stick or holding the power key right after the words: YES, it can leave a stick whose key slot never reached the medium.** READ for our side: the words are kept once the stick has TAKEN the write (`users.rs:4094`), and no command asks it to empty its cache, then or later. CANNOT TELL how long a real stick holds it. The account, written just before, has the same exposure. An install in the same session is not affected: it reads the stick while it still has power.
