# REVIEW: lockkeys-join.patch (03c08540e) against exec-join (b40186400)

Everything here is READ. Nothing was run, built, applied or booted. `K/` = `unaos/crates/kernel/src/` on exec-join.
`patch:keys.rs:N` = line N of the new file.

**Result.** The patch closes the reported fault on the desktop road (shell window, compositor armed). No HIGH finding.
Four MEDIUM: one is a remaining side road for a key meant for another window; three are about ending or losing track of a run.

The patch's base blobs (`f126df924` for linuxabi/mod.rs, `f336b198c` for main.rs) are byte for byte the files at exec-join's
tip, and `shelltask.rs` and `fs/users.rs` are the same at 185ba3001 (where it was type-checked) and at the tip. So the author's
x86_64 type check holds for exec-join as far as these files go.

## HIGH

None.

## MEDIUM

**M1. A key for another window can still reach the program when that window's ring is full.**
`K/arch/x86_64/syscall.rs:5639-5677`, `:5706`; `K/main.rs:6834-6859`; `patch: main.rs handle_key`.
`user_input_push` returns `false` when the focused ring-3 program has 32 unread events (`INPUT_RING_CAP`, `:4905`). Its comment
says "drop the newest", but `user_input_route` then hands the event back unchanged, and the render loop gives it to the shell
window: before the patch the shell's line, now `keys::offer`, so the Linux program. Mouse reports fill the same ring. A stalled
program with a password field and 32 events behind it would leak what is typed next. So the claim "a key for another window
never comes near it" is not true in this one case. Older than the patch; the patch narrows it and does not close it.
Cure: in `user_input_route`, when `USER_INPUT_ACTIVE != 0` and the event is `Key`, `KeyUp` or `Char`, return
`Event::Unknown` even if the push failed. The file is not guarded.

**M2. After 2 s without a look, the program's keys fall to the shell's command line.**
`patch:keys.rs:18-19, 29-31` (`STALE_MS`); `K/arch/x86_64/linuxabi/mod.rs:927-942`; `K/arch/x86_64/syscall.rs:287` (IF masked in syscalls).
Only the run loop stamps `SEEN_MS`. The program is pinned to the same core as that loop (`mod.rs:920`), and a syscall runs with
interrupts off, so one long call can hold the loop for more than 2 s. So can `drain_out` when the transcript is full
(`shelltask::out` waits up to 50 ms a line). In that gap `open()` is false: what the person types for the program goes to the
shell's line, Enter QUEUES it as a shell command that runs when the program ends, and Ctrl-C takes the old road that kills the
shell task (M3). No password leaks this way.
Cure: decide by whether the shell job that opened the keys is still alive, not by the clock (store the job's tid in `begin`;
`open()` = `OPEN` and that job is still the live one). If the clock stays, swallow the key while `OPEN` and stale.

**M3. Command+. and a second Ctrl-C still kill the shell task under the run, and no Linux program starts again until reboot.**
`K/console.rs:522` -> `K/shellux.rs:131` -> `K/shelltask.rs:487-514`; `K/arch/x86_64/linuxabi/mod.rs:739-744`.
Command+. arrives as `Action::Interrupt`, not as a key, so it never passes `handle_key` or `offer`. It asks for the shell job's
kill. A killed task runs no `Drop` and no clean-up: `ACTIVE` stays true, so every later `linux` answers "another Linux program is
running"; the program itself is left without its run loop or time limit; `Keys` is not dropped, so typed keys vanish for up to
2 s. A second Ctrl-C has the same effect, because the patch does `drop(keys)` BEFORE the teardown (settle, kill, free), and in
that gap byte 3 falls through to `interrupt`. Older than the patch, but plain Ctrl-C now works, which makes the others a trap.
Cure (a): in `shelltask::interrupt`, `if fg_interrupt() || linux_stop()`, with `linux_stop` calling `keys::stop()`. The author
already has this on exec-selfhost (03c08540e, `shelltask.rs:497, 517-522` and `keys.rs` `stop`); the join patch left it out.
Cure (b): move `drop(keys)` to after the teardown.

**M4. The program outlives its window, and `offer` does not ask which window or which login the run belongs to.**
`patch:keys.rs:34-44`; `K/main.rs:6961-6997`.
Close the shell window with a program running and it goes on. Open a new shell window and everything typed there goes, without
echo, to the hidden program until Ctrl-C or the 600 s limit. After a Log Out this is not reachable for the leaver's own program,
because `end_for` kills it. It is reachable for a program started with no session (principal `anon`), which `end_for` does not
match: the next person's shell keys would go to it. That needs a shell before sign-in, in practice the serial door
(`UNAOS_FTDIRX`, not in the image line given to me). Passwords stay gated in all these cases.
Cure: store `pathauth::session_gen()` in `begin` and have `open()` require it unchanged (sign-in and Log Out move it, a lock and
unlock does not: `K/fs/users.rs:924, 1050`; `K/video/login.rs:2031-2051`). Call `keys::window_closed()` in the `row_gone` arm;
exec-selfhost has that function too.

## LOW

- **L1. Allocation with interrupts off.** `patch:keys.rs:25, 41`: `VecDeque::push_back` grows under `without_interrupts` and the
  lock; an exhausted heap there is a panic on the render task. Bound 4096 bytes, silent drop when full.
  Cure: reserve `CAP` in `begin` (on the shell task); `clear()` keeps the capacity.
- **L2. The render task waits on a lock.** `IN.lock()` in `offer`. Every holder has interrupts off and does O(1) work, so the
  wait is very short and I see no deadlock (no second lock except the allocator's). If the rule is absolute: `try_lock` with a
  few tries.
- **L3. The bare-console road drops everything but keys.** `patch:keys.rs:79-88`: while a run holds the render task, `Char`
  events are lost, so a password with a layout character cannot be typed at a screen that is up, and `Action`s are lost, so
  Command+L does nothing. It also does not ask `instgui::consume_key`. Older than the patch, and not the desktop road.
- **L4. A contended dialog.** `K/video/dialog.rs:690, 1017` use `try_lock` and answer "not mine" when busy, so a Return meant for
  an alert could reach the program. Alerts take no text, so no secret is involved.
- **L5. The description is stronger than the code**: see M1. Correct the sentence when M1 is cured or not.

## The eight questions

1. **Readers**: table below. On both roads there is exactly one reader while a program runs. `on_shell_task()` compares
   `job_tid()` with `sched::current_id()`; both are the scheduler's id, and `spawn` and `job` store it before the verb runs. The
   verb is on `ROUTED` (`K/shelltask.rs:35`), so in the shell window it always runs on the shell task. No leftover
   `pump_and_poll` in the run; the one left is the bare-console branch of `keys.rs`, chosen at run time, not by a feature.
   INSTALLDEMO, AHCI, AHCI_WRITE, AHCIROOT and SELFHOST do not gate the changed code. WC gates `on_shell_task`, LOGIN gates
   the `screen_key` and `prompt_key` calls, LINUXABI gates the module and the call in main.rs. With WC and without LOGIN
   there is no lock screen to protect.
2. **Order**: right. `wc_route_event` gives keys, releases and characters to the screen first while it is up (`syscall.rs:7329`),
   then the window doors (Settings' password form takes all its keys: `settings.rs:1818-1826, 1935-1957`), then the focused ring;
   the render loop asks the installer and `screen_key` (`main.rs:6838-6840`); `handle_key` asks `prompt_key`, which returns on
   1 and 2; only then `offer`. No path gives one key to both. While a password check runs, `consume_key` still takes keys
   (`login.rs:987`). Releases and modifiers never reach `offer`. Repeats and pasted text are ordinary `Key` events in the same
   queue (`clipboard.rs:238`), so they are gated too. No pointer or clipboard road reaches the program.
3. **Focus and the lock race**: `offer` itself does not know the focus; it relies on being called only for keys that nothing
   else took (M1, M4). Command+L, the menu and the idle lock (`main.rs:7012`) act on the render task, in order with the keys (the lid and sleep
   locks' task I did not trace), so a key typed
   after the lock is asked at the screen. What waits in `IN` or in `edit` across a lock was typed before it, by the same person.
   `IN` is cleared at `begin` and at drop, not at the lock; that is harmless. At Log Out the program is killed, the loop
   ends, and `STDIN` is cleared (`mod.rs:1015`).
4. **Context**: only tasks touch the queue, never an interrupt handler; it is safe there anyway (interrupts off). See L1, L2.
5. **Regressions**: none found in line editing. The `match` in `pump_keys` is unchanged: Backspace, Enter, Ctrl-D, 1024-byte
   line, echo on Enter only. Arrows, Escape and Ctrl-Z were ignored before and are ignored now; there is no raw mode
   (`TCGETS` answers zeros). Tab may be taken by the window system, as before. Ctrl-C is better: before, two readers
   raced for it. On the bare console the program still gets keys, because `SCREEN_APP_ACTIVE` stands the input task down
   (`main.rs:6175`). Every boot test calls `run_path` with `interactive=false`, so none depends on the old road.
6. **Guarded files**: none touched. Three files: linuxabi/keys.rs, linuxabi/mod.rs, main.rs.
7. **Compile**: yes, as far as reading tells, on both arches. The main.rs call is under
   `all(feature = "linuxabi", target_arch = "x86_64")`, and `linuxabi` is a module of `arch/x86_64` only. The main.rs change stays
   on one line, so panic line numbers do not move.
8. **Trial**: below.

## Key-queue readers

| Reader (exec-join) | Runs | Before | After |
|---|---|---|---|
| `input_service` -> channel -> `x86_render_service` (`main.rs:6199`, `6833`) | desktop, always | reads, gated | same; the only live reader on the desktop |
| `pump_keys` (`linuxabi/mod.rs:767`) | while `linux` runs | **second reader, not gated** | gone; takes from `keys::IN` |
| `Keys::look`, bare-console branch | run held by the render task | (was `pump_keys`) | one reader (input task stands down), asks `screen_key` first |
| main loop without the split (`main.rs:1913`) | no-AP fallback | gated | same; stopped while a run holds it |
| `selftest` pager (`selftest.rs:381`) | "-- more --" | discards one key | same; gives nothing to a program |
| fixtures: `ptrdead`, `wmdirect`, `dragmouse`, `drain_and_route` (`syscall.rs`), `clipboard.rs:465, 492`, `termsel.rs:811, 847`, `dimidle.rs:240` | tests | drain or discard | same; give nothing to a program |
| `usbdebug` loop (`main.rs:1359`) | debug loop | prints, withholds secrets | same |
| aarch64 readers (`main.rs:2910, 2990, 3875, 4581, 4632, 8199`, `xusb_tegra.rs`) | other boards | no `linuxabi` there | same |

The serial door has its own console (`serialdoor.rs:169`), not this queue's program road: a program started there with no shell
window gets no typed input after the patch.

## The hardware trial

The steps do use the shell WINDOW road, and they would probably show the fault: the old pump spins while the input task sleeps
1 ms between passes, so it would win many letters, the password would be refused, and the letters would sit in front of `cd`.
Weak points: one try is a race, so one clean pass is weak evidence; `tcc -E` parses its input, so a leaked `#`, quote or
backslash may show as an error or not at all; and a leak would print a real password on the screen.

`/apps/TCC.LNX` is staged by `build_selfbuild_x86` (`unaos/arroyo:4053-4072`, called from `:3974`; builder `main.rs:1366`), under
no knob of its own. It is SKIPPED with only a log line if the fetch or the compiler is missing, and always on a Mac host.

Better steps:
1. In the image's build log, `SELFBUILD: staged=[...]` must name `TCC.LNX`.
2. Use a throwaway account whose password is letters only, 12 or more, for example a repeated pattern. Not a real password.
3. Shell window: `linux /apps/TCC.LNX -E -`, Enter; `ab`, Enter.
4. Three times: Command+L, password once, Enter. It must open at the first try each time. Once more with a WRONG password
   first, so that many keys pass. Once with the idle lock.
5. `cd`, Enter, Ctrl-D. Printed: `ab`, `cd` and `#` lines only.
6. If the serial log is captured, it is the better judge: the `[linux] sys=0 read ... a0=0x0` lines must end `-> 3`, `-> 3`,
   `-> 0`. A larger number is leaked keys, whatever tcc prints.
7. Start it again; Ctrl-C ONCE; the program ends and a new `linux` starts. (Settings' Change Password is not in the steps:
   I found no way to cancel that form with a key, so it would really change the password.)
8. Start it again; Log Out; sign in at the first try; open a shell; a new `linux` starts.
9. Until M3 is cured: do not press Command+., and press Ctrl-C only once.

All within 10 minutes per run (`mod.rs:1046`).

## Plain answers

**Apply this patch to the boot tree before a first boot on real hardware: YES.** As it stands it is better than the tree
without it on every road I read, and it adds no new leak. Take M3's cure (a) and (b) with it if there is time: a few lines,
partly written already on exec-selfhost. M1, M2 and M4 can follow. Before the boot, run the aarch64 type check and one with
the image's full features; neither has been done.

**Does the fault remain reachable after it, and where:** the reported fault (lock screen, sign-in, dialog, shell password
prompt): no path found, on the desktop or on the bare console. The wider fault, a key meant for another window: yes, in one place,
when the focused ring-3 program's 32-event ring is full (M1, `K/arch/x86_64/syscall.rs:5664-5713`).
