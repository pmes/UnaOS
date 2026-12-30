REVIEW: PASS WITH CONDITIONS

exec-platform at 09a788d57 (code 245dcf9a7), against d20f456d0. Read by sha only: no build, no run.
Scope: 9a72f75e6 (numbered submits), and fe0e56c2a with the Log Out drops of 22d546cce. Nothing else in the range was reviewed.
Paths are under unaos/crates/kernel/src/.

## Short answer

- I found no road by which a wrong password, a late worker, two fast submits or a cancel opens the wrong person's session, or leaves a session open that nobody closes.
- The claim is atomic against the form giving up.
- A Log Out that lands while an UNLOCK or a password change is on the worker is not covered: the old outcome is applied after the Log Out and takes the login screen down (C1).
- Machine alerts that are said once per boot are lost if Log Out drops them unseen (C2).
- The password copy of a dropped submit is not wiped (C3).

## Conditions, worst first

### C1. An outcome that lands after a Log Out removes the login screen
`login.rs:775-789` (`reopen_after_logout`) does not touch `LIVE`, `WORK`, `DONE` or `BUSY`. So a submit begun before the Log Out is still live after it, and `submit_drain` applies it (`login.rs:2647-2649`).

A road that reaches it:
1. The person picks Log Out. The confirm is up with its 60 s countdown (`dialog.rs`, `power_confirm_at`).
2. The screen locks. `lock::enter` (`lock.rs:277`) and `login::lock_screen` do not end the dialog, and `dialog::service` goes on counting while locked.
3. The person types the password. The Unlock job goes to the worker.
4. The countdown expires while the worker computes. `answer(Expired)` runs `power_fire(3)`, then `reopen_after_logout`: the session closes and the login screen opens.
5. The outcome `Unlock { verified: true }` lands. `apply_unlock` (`login.rs:2022-2038`) asks nothing about the session: `take_down()`, then `State::Session`.

Result: no login screen, nobody logged in, the desktop already swept. `heal_if_row_gone` does not repair it, because the state is `Session`.

The same holds for the password form opened from Settings (`login_after: false`): `apply_setpw` (`login.rs:1100-1103`) calls `take_down()` and sets `State::Closed`.

With `lumen`, the Unlock worker can also run `keyring::ring_login` after `users::logout()` has emptied the door (`login.rs:2490`, `keyring.rs:598-665`). The leaver's ring key then lies in `DOOR` until the next login overwrites it. `door_take` refuses it to any other uid, so it is residue, not a leak to the next person.

The window is the length of the worker's computation, so it is narrow. It is not another person's session, but it is the login screen gone.

Fix, small:
- `reopen_after_logout` gives the live number up: `LIVE` to 0, the waiting `Work` taken and wiped, `DONE` emptied, `BUSY` down. If the worker has claimed, its outcome is then dropped by the existing `live()` test.
- `apply_unlock` also asks that the screen is still locked and that `whoami` is the name in the outcome. `users::SESSION_GEN` taken at dispatch and compared at apply would serve every job.
- After `ring_login` in the Unlock job, wipe the door if that session is gone.
- One leg: Log Out with an Unlock held on the worker; the login screen must still be up.

Not settled: where keys go in that state (nobody logged in, no screen). If they reach the console shell, this is worse than a lost screen. Worth asking in the same leg.

### C2. Alerts said once per boot are lost when Log Out drops them unseen
`dialog::session_end` (`dialog.rs:409`) drops the dialog on the glass and the one waiting, whoever they belong to. What each producer does afterwards:

| Alert | Said again? |
|---|---|
| "Storage read-only" (`pathauth.rs:500-520`) | No. `SHOWN` is set as soon as the notice is queued. The next person's writes are refused with no words until a restart. |
| "System folder set aside" (`pathauth.rs:336-341`) | No. The note leaves `HELD_NOTES` when queued. |
| "Home folder set aside" (`users.rs`, `delete_unpark_home`) | No. It is the only text on screen that says where an account's files are. |
| "Files set aside" (`users.rs:~3347`) | No, but it is the leaver's own. The next person should not see it; the leaver should at their next login. |
| "File not opened" (`pathauth.rs`, `say_doubt`) | Not for the same file this boot (last 16 kept). |
| "Card in use" (`volbind.rs:~153`) | Yes: the mark is per session. Dropping it is right. |
| "Home closed" | Yes, at each failing login. Dropping it is right. |
| Previous session stopped (`panicscreen.rs:541`) | The dialog no; a quiet post is also made. |

"Wrong system disk" does not exist at this tip.

"Storage read-only" is the one that matters: a standing fault of the machine, which the next person needs.

Fix: keep a dialog across Log Out when it is the machine's: a flag on `Dlg` set by those producers (storage, system folder, home aside), not a guess from `Act::None`, since "Quarry" and refusal alerts also have `Act::None`. Move it back to `pend` for the next session. A narrower repair would do: clear `SHOWN` when that dialog is ended by Log Out, and put the held note back.

### C3. The password of a dropped submit is not wiped
- Give-up: `let _ = WORK.lock().take();` (`login.rs:2629`). `take()` marks the slot empty and drops a copy; `Work` has no wiping `Drop`. The typed password (and the old one, for a change) can stay in the static until the next submit writes over it.
- The worker's own `take()` (`login.rs:2581`) leaves the same bytes behind, on every ordinary sign-in too.
- The worker's and the inline path's wipes (`login.rs:2585-2586`, `2559-2560`) are plain stores to a value not read again. The compiler may remove them. Only dispatch's local copy is wiped with a volatile write (`login.rs:2549`).
- Volume unlock: the give-up drops the parked key (`kb_released`), and `VolumeKey` wipes itself. But a worker still computing parks its key AFTER that (`unafs.rs:3572`), and its dropped outcome never clears it. The key stays in `KB_PENDING` until the next unlock attempt. It opens nothing.

Some of this is older than the commit. Fix: a volatile wipe in `Drop for Work`, the slot overwritten in place under the lock at both takes, and `kb_released()` on the worker's "came late" branch for `VolUnlock`.

C3 may be a row in QUEUE if the lane is to close today. C1 and C2 should land first.

## The questions, one by one

**Is the claim atomic against giving up?** Yes. Both sides use compare-exchange on the same word: `n<<1` to `n<<1|1` (`login.rs:2429`) against `n<<1` to 0 (`login.rs:2623`). One wins. If the worker loses, `open_verified` is not reached.

**Wrong password?** A User job opens a session only after `verify` AND `claim` (`login.rs:2485`). `open_verified` has two callers: that line, and `login`, which checks first (`users.rs:869`).

**A late worker?** Its claim fails. Its outcome is refused twice: `live()` under the `DONE` lock, and the filter in the drain. A starved worker that wakes to find the next submit's `Work` computes that one under that one's number, which is right.

**Two fast submits for two accounts?** The second returns at once while `BUSY` (`login.rs:2534`), and keys are swallowed. After a give-up the number is new, so the old outcome cannot answer it.

**A cancel?** There is none while busy: keys are taken and dropped, and the button does nothing. A press on another user's row changes the name on the form only; the submit carries its own copy.

**A Log Out racing a claim?** For a sign-in there is no session to log out of, and I found no road to Log Out from the login form. For an unlock or a password change, see C1.

**The departure (a begun submit is waited for past 15 s).** Right for identity: the alternative is a session that opens behind a released form. Its cost is that a worker stuck after its claim, for example on a volume that does not answer, leaves "Working..." up with no bound. The power row still takes a click then (keys do not), so Restart is reachable. Acceptable; worth a QUEUE row.

**Inline path (`n = 0`).** `claim` always says yes. Safe while the render task computes and applies in one go, as it does now.

**Does anything answered still run after Log Out as the next person?**
- Empty Trash answered but not started: dropped (`dock.rs`, `session_end`).
- Empty Trash already running: `usage()` and `empty()` each ask for the home folder anew (`fs/trash.rs`, `empty_counted`), and `acting()` asks who is logged in at each step, turning into the kernel with nobody logged in. I did not establish that the service pass and Log Out always share a task. Taking folder and person once at the start would remove the question. Advice, not a condition.
- "Open" or "Copy to Apps" answered, not done: `apptrust::take_pending` is called. It uses `try_lock`; a held lock at that instant would leave it. Small.
- A Restart or Log Out countdown: dropped, right.
- A question's asker hears `false` with no button. I read the hooks for microphone, camera, Open With, network and Empty Trash: none grants or keeps anything on that answer. Network records a refusal for that run of that program only.
- Not read: an eject, a format or the installer answered and still owed.

## Evidence

`x86.txt` shows the slow leg and `ELESSAR-LOGIN ... PASS`; `gored.txt` shows `slow=fail` with `live` and `claim` forced to yes. By its own list, `dialogs`, and an Empty Trash or a file dropped at Log Out, were never seen red. No leg covers C1.

## Fit to close?

Yes for my old item 3 as it was written. Close the lane after C1 and C2; C3 can be a row.
