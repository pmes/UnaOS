# REVIEW: PASS WITH CONDITIONS

SHELLPLAT "Elessar" after the review of ced2eab78: ced2eab78..d20f456d0 (code 265d78dc3).
By reading only, by sha. No build, no run. Paths are under `unaos/crates/kernel/src/` at d20f456d0 unless they say otherwise.

**Fit to land?** Yes, after A1 and A2. Ten of my eleven items are built as asked; item 1 has one road left open (A1).
B1 is an older fault in the sign-in path that this branch did not make but touched; it needs its own row now.

## A. Before landing

### A1. A screenshot that finishes after Log Out becomes the next person's post (question a)
- `video/postbox.rs:164`: a post gets its person from WHO **when it is queued**, not when the person asked for it.
- A capture is encoded and saved by a kernel task (`video/prtscr.rs:2791 capture_worker`), which Log Out does not end. It posts
  at the end (`prtscr.rs:611` → `:2540`).
- After `session_closed` (`video/login.rs:780`) WHO is 0, so that post is "the machine's". `forget_all_but` (`postbox.rs:429`)
  keeps posts with `who == 0` and gives them to the next person.
- So: A presses the key and logs out while it saves. B gets the card "Screenshot saved", `~/Desktop/<name>`. Open is refused to B
  now (item 2), but the post is A's and it names A's file.
- Fix: take `session_key()` when the capture is requested, carry it in the job, and post with it. Any other kernel task that
  outlives a session and posts about a person's file needs the same.

### A2. The two privacy rules have no leg that could fail
- `tests elessar-login` signs in as `una` both times (`video/elessarapp.rs`, `login_selftest`). The filter for another person
  (`postbox.rs:429`) is therefore never asked, and `kept`, `logout` and `relogin` were never red.
- Condition 2 has no leg at all: nothing in the tree opens another person's file through `Eye::person` or `ACT_OPEN_FILE`.
- POSTBOX `answer` guards "an answer never reaches another program" and was never red.
- Needed, all cheap:
  - in `tests postbox`: posts of person 1, person 2 and nobody, then `session_open(2)`: only 2's and nobody's stay. Red with the
    `n.who == w` test removed;
  - `kept` or `logout` red with the body of `session_end` (`postbox.rs:415`) removed;
  - `answer` red with the comparison in `dialog.rs reply` removed;
  - one leg where a stored open-file action names a file that is not the person's, and is refused.

## B. Not this branch's, but file now

### B1. An abandoned sign-in can still open its session (question c)
- **86f1a2bd6 itself is right and safe.** It removes one line: a worker that finds no work no longer clears BUSY. It cannot
  accept a wrong password, change the account or open a session. If no worker ever answers, the 15 s bound in `submit_drain`
  (`login.rs:2498`) still frees the form.
- **The path around it is not safe, and was not at the base either.** Two faults, same cause: a submit has no number.
  1. The worker opens the session itself: `compute` calls `users::login` (`login.rs:2388`; also :2369, :2377). If the form has
     given up ("Could not finish - try again"), the late worker still opens A's session behind a form that says it failed. If B
     has signed in meanwhile, A's late login replaces B's session under B's desktop.
  2. The late outcome is stored in DONE (`login.rs:2485`) with nothing to say whose it is. `dispatch` empties DONE once
     (`:2443`), but a worker that finishes after that has its outcome taken as the answer to the **newer** submit (`:2494`).
     A's right password, given up on, then answers B's wrong one: the form closes into A's desktop.
- It needs a worker that already took its work and runs past 15 s. The branch's own x86 lane shows two submits past 15 s
  (x86.txt, lines 6479 and 6567). There the worker had not got a turn, which is the harmless case, but it is the same stall.
- Fix: number each submit in `Work` and `Done`; drop an outcome with the wrong number; open the session only when the render
  task applies an outcome that still counts. Before any flight with two accounts.

## C. Queue rows

- **C1.** `Eye::person` (`facet.rs:2353`) and `ACT_OPEN_DIR` (`postbox.rs:708`) fall back to the kernel's authority when nobody is
  logged in. `facet::PENDING` is not cleared at Log Out, so an open asked for just before it would be read as the kernel. The
  window is one service pass. In a `login` build "nobody" should mean "refused", and Log Out should drop the latch.
- **C2.** The viewer's Delete goes to `trash::trash` with no person (`facet.rs:1672`): someone who may read a picture but not write
  it can still trash it. The path is reachable from "Screenshot saved / Open", then browsing.
- **C3.** `begin` over a live session calls `end("session")`, which does not clear Settings' owed choices or the owed alerts
  (`wmcap.rs:424` does so for "logout" only). Clear them whenever the person changes.
- **C4.** A dialog that is up or pending is not cleared at Log Out: `close_all_furniture` closes the row, and I found nothing that
  empties `dialog::ST`. A pending one can open for the next person; one that was up may block later dialogs. Older on x86; since
  f83c08c04 it is also the Pi's and the Orin's. By reading only; worth one look.
- **C5.** A `POPUP` layer is told of, and spends, every press beside it (`layers.rs:265`) without an opaque pixel of its own. The
  file's own rule says a layer nobody can see takes no press. Only the pinned program can ask, and the hang watch ends it.
- **C6.** With no desktop program, Settings shows no notification switches, so a stored Do Not Disturb cannot be turned off.
- **C7.** `Note.arg` holds 64 bytes (`postbox.rs:37`). A long user name makes the screenshot's path longer, it is cut, and Open fails.

## The conditions, as built

| Item | Built? | Where |
|---|---|---|
| 1 journal, queue, owed action at Log Out | yes, except A1 | `postbox.rs:410-454`, `:559`, `:577`; `wmcap.rs:407`, `:424`; a session closed by another road is caught at `wmcap.rs:481` |
| 2 open as the person | yes, no leg (A2) | `facet.rs:2347-2380`, `:1410`, `:1197`; GIF and raw roads take the same `Eye`; `postbox.rs:708` |
| 3 answer to the asker only | yes | `postbox.rs:216`, `:224`, `:737`; dialogs and sheets too (`dialog.rs`, `tenancy` and `reply`) |
| 4 places for the kernel | yes | `postbox.rs:115`, `:132`, `:166`; a program is never filed under `system` (`:212`) |
| 5 legs seen red, clean run | mostly, see A2 | gored.txt first part, one mutation per kernel; x86.txt: real login, start, Log Out, second login |
| 6 longer start-up | yes, 30 s until READY | `wmcap.rs:330` |
| 7 holder first, every restart ends | yes | `wmcap.rs:659-670`: 20 asks, half a second apart; `:557`: ten exits in a row, each under five minutes |
| 8 no Pi flight before the stack branch | recorded | QUEUE.md:229 |
| 9 lost behaviour | yes | alert sound without the program (`postbox.rs:571`), wire lines, rule and hover legs, "Choice not saved" |
| 10 session epoch | yes | `wmcap.rs:107`, `:721` |
| 11 policy out of ring 0 | yes | Center's place, text size, outside press and rules are in `notice_core` |

The two layer fixes read right: a release whose layer has closed is told to the holder (`layers.rs:249`), and a reused window
number no longer inherits a press or a hover (`:108`). A press beside a popup does not count as presence for POST_ACT.

## The questions

- **(a)** One road: A1. The others are closed by reading: a post taken from the queue before the change is compared again under
  the journal's lock (`postbox.rs:559`); an owed action is cleared and compared; an answer is tied to the slot's generation; a
  start that crosses Log Out is ended. Person numbers are never reused. **There is no notification journal on disk**: it is in
  memory only, and Quarry's undo journal is too, cleared at teardown. "Previous session stopped" goes to the next person by
  design, and its log is read as that person.
- **(b)** From a stored action:
  - open file: reads as the person, neighbours included. Not Quick Look, not the wallpaper;
  - show log: as the person;
  - open folder: the folder is checked as the person, then Quarry lists it as the kernel, so a name hidden from them inside a
    folder they may enter would show. Only "Disk full / Open Trash" stores one. This goes with Quarry's own row;
  - undo: Quarry's own journal, with Quarry's authority.
- **(c)** B1.
- **(d)** Yes, the interface is now defined in two crates. The hazard is small: both sides compile the same constants, only the
  holder can speak them, and the pin ties the program to its kernel. What is weak is the check (`wmcap.rs:33-34`): it compares
  with today's last una-abi words, so it would not notice una-abi growing to 64. The reason given is the task's limit, not a
  technical one. Move the words to una-abi's tail at the next change there. Not a blocker.
- **(e)** Hands: it draws the program's table, passes a choice on, stores it, and says when the store fails. Two small rules are
  left. `stored_sound` (`notifypane.rs:100`) decides the alert sound with no program, and it ignores the quiet hours. `choose`
  applies a choice to the kernel's copy before the program answers. Both may stay until Settings moves.
- **(f)** Acceptable for both. WMCAP `pin` is the accept side; the refusals `flip` and `nopin` were red. `reserve` protects
  delivery of the system's notices, not a secret; one mutation (`n.program = true` removed) is worth adding with A2. The
  never-red fields that do matter are `answer`, `logout` and `kept`: A2.

## Not settled

- x86 names that fail at the tip and not at the base: DOCKGONE, DOCKRUN, PUMPWEDGE, LOGINFURN. The builder explains the last two;
  I did not check the first two. One BIGWIN red is unexplained.
- C4 was not followed through `wm::close`. Quarry's own reads and the undo road's authority were not reviewed.
- Every figure and result quoted here is the builder's.
