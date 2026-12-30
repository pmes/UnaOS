# REVIEW: PASS WITH CONDITIONS

SHELLPLAT Cut 1 "Elessar" (SR10297), exec-platform at ced2eab78 (code 4f0fa5173), against 1077e7560.

By reading only, by sha. No build, no run. Statements about behaviour are what the code says, not something I watched.
Paths are under `unaos/crates/kernel/src/` at ced2eab78 unless they say otherwise.

**Fit to land?** Yes, after A1 to A5. The capability itself is sound by reading. What is not ready is the state that outlives
a session (the journal), one stale address (the toast answer), one lost separation (the shared queue), and the legs that would
show the first of these.

- A = before landing. B = before a metal flight. C = queue rows.

## A. Before landing

### A1. The next person gets the last person's posts, as cards (check 2)
- `video/postbox.rs:234` JOURNAL is one list for the whole boot. `Note` carries no session. `list` (:433) returns every row.
- `video/wmcap.rs:365` `end("logout")` clears the badge (`said_exit`, :384) and nothing else: not JOURNAL, not INQ (:116),
  not ACT_OWED (:325).
- `unaos/libs/sys/notice_core/src/model.rs:95-111` `sync`: at the first start of a session, a post that is neither SHOWN nor
  READ becomes a card. A post held by Do Not Disturb, still waiting for a place, or posted while the program was stopped is
  exactly that.
- So: A logs out with posts not yet shown; B logs in and sees A's titles, lines and file names as cards, with sound.
- The base also kept its ring across Log Out, but only inside the Center. The cards are new.
- "Screenshot saved / Open" (`video/prtscr.rs:2540`) stores the full path. Pressed by B it goes `postbox.rs:567` →
  `facet.rs:1095` → `facet.rs:1408 open_inner`, which stats the path with no principal. B can be shown A's private picture.
- Fix: at `end("logout")` empty JOURNAL, INQ and ACT_OWED; or stamp each post with the session and filter in `list`, `icon`,
  `mark` and `act`. Posts made before any login (e.g. "Previous session stopped") must still reach the first person.
  Open the file as the session's principal in either case.

### A2. A toast's answer goes to a slot, not to the program that asked (check 2)
- `postbox.rs:585` `answer_arg` stores owner key, token, button. No slot generation.
- `video/dialog.rs:788` `reply` pushes `INPUT_EV_DIALOG_ANSWER` to whatever program has that owner key now.
- A card or Center row outlives its poster, so a recycled slot can receive an answer to a question it never asked. The token is
  one byte. The base had this too; here the row lives in a journal the person can press much later.
- Fix: store the generation at post time (`arg` has room: 13 of 64 bytes used) and answer nobody on a mismatch.

### A3. A program can crowd out the system's own notices (check 5, a regression)
- Base: programs' toasts had their own queue (`toast.rs` TQ), kernel posts another (`notify.rs:161`, 8).
- Now one queue of 12 (`postbox.rs:109`), and `enqueue` (:119) drops when it is full. A program looping `BUS_VERB_TOAST` can
  keep it full between service passes, and "disk full" (:164) is then dropped with only a counter.
- A title that names no known program is filed under `system`, so such posts also use up `system`'s share of the journal.
- Fix: keep some slots only for kernel posters, and file unknown programs under a name of their own.

### A4. Security rules with no red (check 7)
`gored.txt` lists what was never red, and says the Log Out order has no leg.

| Field | Guards security? | Must be red before landing? |
|---|---|---|
| ELESSAR `end` | yes: the program ends with the session | **yes** |
| LAYERS `closed` | yes: a dead program leaves no layer or input area | **yes** |
| WMCAP `control` | yes, indirectly: without it the EACCES legs could pass because everything is refused | **yes** |
| WMCAP `pin`, ELESSAR `pin` | the refusals are `flip` and `nopin`, both seen red; `pin` is the accept side | no |
| ELESSAR `gone` | partly: covered if `closed` and `end` are red | no |
| ELESSAR `holder` | liveness; the refusal side is `others` | no |
| POSTBOX `named` | attribution of a post, not authority | no, but see A3 |
| ELESSAR `flicker` | drawing only | no |

Legs that do not exist and should:
- **Log Out**: program ended, layers gone, holder empty, next session lists none of the first one's posts (A1).
- **Holder record cleared with the slot**: remove `wmcap::forget` at x86 `syscall.rs:15028` and aarch64 `syscall.rs:4448`.
  This is the mutation CONDITIONS-R3 names as 4; it is not in gored.txt's list.
- **Refusals in `op_for_holder`** (`wmcap.rs:203`): locked (three ops), and POST_ACT without a recent press (:262).

### A5. No clean tip run shows a real login starting the program (check 7)
- `x86-base.txt`: the four clean tip runs have `una=0 built=0`. Only the mutated kernel built a desktop. `tests elessar` opens
  its own session, so the road login → `desktopbuild.rs:99` → `wmcap::begin` → start was not seen at the clean tip.
- The base's one run did build. The builder says it is not known whether this branch made the login rarer. Agreed: open.
- Needed: one clean run with real login, start line, Log Out with `exit cause=logout`, second login.

## B. Before a metal flight

### B1. The hang watch covers start-up (check 1)
- `wmcap.rs:291-293`: watched from READY or 1500 ms after birth, killed after a further 2000 ms with a frame owed. `start`
  sends SESSION at once, so a frame is owed from birth.
- `user-elessar/src/main.rs:386-391` loads the font before READY and before the first receive; `text.rs` reads up to 4 MiB with
  retries.
- On a slow stick that can be a kill at about 3.5 s, three times, then "Notifications are paused". Not measured.
- Fix: load the font after the first receive, or give start-up its own longer bound.

### B2. The restart loop has two unbounded roads (check 1)
- Bounded: three exits inside 60 s stop it for the session (`wmcap.rs:464-478`), with delays up to 4 s. The person sees the
  kernel dialog "Notifications are paused"; for a bad or missing image, "Notifications are off".
- Not bounded: a program that dies a little slower than every 30 s restarts for the whole session, each time re-reading and
  re-hashing the image.
- Not bounded: `start` (:559) reads and hashes the image, and only then asks `holder().is_some()` (:598), retrying every 500 ms
  for ever. A slot that never clears means a full read twice a second. Ask first, and give up with the same dialog.

### B3. Pi kernel stack (check 4). Do not fly the Pi before the larger-stack branch is in
- **Is `headroom=0` this branch's?** By reading, older. The tree already records it: aarch64 `syscall.rs:7819`
  (`shell-run headroom=0`) and :16357 (`after:wcb headroom=0`), both present before this branch.
- **The deep frame**: I cannot name one frame by reading; that needs a disassembly. Recorded there for the launcher task:
  `u7_launcher`'s own frame at 5952 bytes. For a spawn from a program the likely chain is `sys_spawn_path` (:26678) →
  `spawn_path_checked` (:26742) → the PATHAUTH read → `spawn_user_image_bg_piped` → `map_image_into_slot` (:7715), whose first
  call is `prefs::stamp_machine_store`, a volume write on the caller's 16 KiB stack once per boot. This branch adds a path
  compare and one log line there.
- **This branch's own risk**: QUEUE.md:233 has Elessar's kernel stack at 14304 of 16384 in QEMU. The comment at :16364 puts the
  metal-only USB path at about 5.5 KiB more. If that path runs under Elessar's calls, it does not fit.

## C. Queue rows

- **C1. Lost behaviour the builder did not list (check 5).**
  - The alert sound is latched for the program (`dialog.rs:199`), so with no program (login screen, stopped) there is none.
  - The wire lines for card show, queue, close, Center open and dismiss, and bezel show and fade, are gone. A flight log no
    longer says what was on the glass.
  - On-device legs for allow, center-only, sound and Do Not Disturb, hover pause and the waiting card are gone. Host tests
    cover the model; the program's PREF_GET road (`main.rs:95-122`) has no leg, and falls back to "allowed" on any failure.
  - Settings' choice lives in `notifypane` and the program reads the store. If the store write fails, Settings shows a choice
    that is not obeyed. At base the live cell was obeyed.
  - The wheel over a card is swallowed (`layers.rs:256`).
- **C2. Small capability gaps.** `is_holder` (`wmcap.rs:104`) checks owner and generation but not the stored epoch, which
  nothing reads outside the file. A start in flight across Log Out and a new login is adopted, because only `l.open` is re-read
  (:559-633). The Log Out sweep and the slot stamp limit the harm; comparing the session epoch in both closes it.
- **C3. `finish` (:379) drops `bg_kill`'s answer**, and `end` prints the exit line even when the kill is only armed. The sweep
  in `users::logout` follows, so this is a log line that can be wrong.
- **C4. A grab begun before a lock** still reports to the program until the button is released (`layers.rs:176-194`).
- **C5. Desktop policy still in ring 0** (below).

## The seven checks

1. **Capability.**
   - Holder: only the slot bound by `spawn_desktop`; `sys_shell` (`wmcap.rs:58`) asks who before it reads the op.
     Another program gets EACCES on every op. A normal spawn of the image is refused, and even one that got through would not
     be bound.
   - Other people's notifications: no program but the holder can list them; across people, A1.
   - Fake overlay or login card: ordinary programs cannot make a layer. Elessar's layers are clamped below the menu bar, and
     while locked `lock_veiled` (`wm.rs:31314`) hides every row but the login window.
   - Input swallowing: needs a named rectangle and an opaque pixel (`layers.rs:176-206`), so an invisible layer takes nothing.
   - A layer after Log Out: none, by reading (`wmcap::end` at `login.rs:780` runs before `users::logout`, and both sweeps
     cover the slot). No leg, A4.
   - Pin: SHA-256 fixed at build. `image` → `judge` → `spawn_desktop` use the same bytes, at every start and restart, so there
     is no gap between check and use. A replaced file is refused at the next start.
   - Restart bound and what the person sees: B2.
2. **postbox.** Five actions: show log, open folder, answer, undo, open file. Programs can store only "answer", so no program
   can plant a path. The holder names a post by number, never an action or path, and needs a press on its layer in the last 2 s.
   A stale undo is refused (`desktopbuild.rs:138`). Remaining abuse: A1 and A2. Reading the last person's journal: yes, A1.
3. **Layers and input.** Layers are asked before the desktop's own arms on both arches (x86 `syscall.rs:7455`, :7487; aarch64
   :14312). An x86 secondary press goes to the dock or Quarry under the card, as at base; aarch64 gives it to the layer. The two
   should agree. After the program dies, a grab eats events only until the button is released.
4. **Syscall arms.** Copies are bounded and go through the arch's checked copy: 32 KiB list, 256-pixel icon, a rectangle count
   checked before the slice. The largest stack use is LAYER_INPUT's fixed arrays, two of `RECTS * 16` bytes. Stack: B3.
5. **Lost behaviour.** C1 and A3. Kept: 5 s cards, stack of three, hover pause and x, Center groups, dismiss, clear and age,
   Softy placement, one-press switch with status menus, bezel glyphs and 1.5 s. The builder's own departures list stands.
6. **C9 missed.** Most of what stayed is kernel-proper: authority, queue, journal, layer rows, input. Fixtures are over 260
   lines of the difference. Policy still in ring 0: the Center's seat and text size (`postbox.rs:508 display`), "a press outside
   closes the Center" (`postbox.rs:366 bell_press_at`), and the rule cell `notifypane.rs`, which leaves with Settings.
   Not a reason to hold the cut; name them in the ledger row.
7. **Never-red fields.** A4.

## Not read, or not settled

- exec-pathauth's own changes; of the merge resolutions only the first part (about 260 lines of the combined diff). There,
  `spawn_path_checked` keeps both sides' rules.
- `user_input_push_owner` on x86.
- Whether folder opening in Quarry checks the session's principal (`postbox.rs:557`).
- SOCK-2 and the extra PUMPWEDGE lines at the tip: the builder gives no cause, and I found none.
- No timing or stack figure here is mine; they are the builder's or the tree's own.
