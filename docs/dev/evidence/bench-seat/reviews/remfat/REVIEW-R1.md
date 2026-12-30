REVIEW: FAIL

exec-remfat, `git diff 7012d3d8b..80db53d5a` (code tip 9f3737330). Read-only, every file read by sha. Copies are in
/home/pmes/src/github.com/pmes/exec/scratch/reviews/remfat/ (code.diff, ops.rs, ops.base.rs, tests.rs, DESIGN.md).
Nothing was built or run.

ONE blocker: item (8). The fixture can delete a person's files that it did not make, on every build. Everything else
is a condition. The two-press road itself holds: I found no road that deletes a card file with one press or with none.

## BLOCKER: `tests remtrash` deletes files it did not make (item 8)

- **It runs on every build, on the person's real card.** `ensure_volumes` registers it with `defer("remtrash", ..)`
  "on every build" (tests.rs:491), and the `tests` verb exists in shipping builds (lib.rs:72, `pub mod tests`). So
  typing `tests remtrash` runs it on whatever card is mounted, and on a tests-at-boot build it runs by itself at the
  first removable mount.
- **It deletes before it creates, and cleans up by name.**
  - Before writing each of its files, it UNLINKS that fixed name:
    - on the card: `RT1.TXT` (trash.rs `remtrash_selftest`), and `RT2.TXT`..`RT7.TXT` (ops.rs `remtrash_legs`, the
      `mk` closure: `t.unlink(&p, P)` then `put_file`);
    - in the person's home: `RTHOME.TXT` and `RTMIX.TXT`.
  - At the end it unlinks all of them again.
- **The result:** a person's own `RT2.TXT` on the card, or `RTHOME.TXT` in their home, is deleted, with no Trash
  (card) or permanently (home: `t.unlink`).
- **The fixture also crosses into the person's state.** It drives the real `card_press`, which deletes, and it sets
  `FIXTURE_SESSION` (see item 3).
- **Smallest fix (any one of these closes it):**
  - (a) Create each file exclusively: `t.create(.., File)` and stop with SKIP if the name exists. Never pre-unlink, and
    clean up only the names it created.
  - (b) Use names that cannot already be there, e.g. inside a fresh folder the fixture made with exclusive create, and
    remove only that folder.
  - (c) Compile `remtrash_legs` and the `defer` registration only under `tests-at-boot` or `witness`, so no shipping
    build can run it.
  - I recommend (a) or (b), plus (c) for `FIXTURE_SESSION`.

## (1) Roads to a delete on a card: sound

Every Quarry road that deletes a card path goes through `card_press`, which takes two presses:

- Menu Delete (`do_delete_item`): label kind 1 goes to `do_delete_card`, kind 2 to the read-only refusal, anything else
  to `do_trash`, where the card item is refused.
- Delete Permanently, Shift+Delete and `D` (`do_delete`): any card path in the selection goes to `do_delete_card`.
  A mixed home+card selection is then refused by `card_check` ("is not on a removable card"). Nothing is deleted.
- The Delete key (0x7F) goes to `do_trash`, which refuses card items.
- `op_delete`, `op_rename` and moves are home-only through `ns_check`. Drag-and-drop moves go through `op_rename`, so
  they are refused.

The other doors:

- Dock drop, dnd `deliver` and Facet all go through `trash::trash`, which refuses a card path before `trash_core`
  touches it.
- Empty Trash empties the home store only.
- Undo/redo: a redo of a batch that held a card item calls `trash` again, which is refused. An undo restores (writes)
  and never deletes on a card.
- The bus verbs are aarch64 only, where MOUNTED is always empty.
- Shell `rm` is a typed permanent delete on any path, as before (accepted in F-text). A ring-3 program's unlink is
  outside this design.
- No caller of `delete_tree` reaches a card except `card_press`'s second press. The other callers are `op_delete`
  (home only) and `op_copy`'s cleanup of its own half copy.

The held-key rule (`KEYUP_GEN`):

- **A held key cannot confirm.** Repeats inside 500 ms are "too-soon". Past 500 ms there was no release, so they are
  "repeat". The menu closes after a pick, so a held Return cannot pick again.
- **Click to arm, then a key to confirm:** the key's own key-down comes before any release. So a FRESH key press after
  a click-arm is refused once as "repeat", with "a held key does not confirm", which is false in that state.
  This fails safe; condition C3.
- **Two keys down:** releasing any other key moves `KEYUP_GEN`, so a still-held `D` (or Shift+Delete) repeat then
  counts as fresh and deletes. Example: hold `D`, tap and release Ctrl. Condition C2: count the release of the SAME key
  code that armed, or carry a repeat flag from `pal::typematic`.
- **Key releases anywhere:** `note_key_up` runs before the focus and glass gate in `live::key_route`, so it may count
  releases typed in other windows too. That is looser in the same way as two keys down. Covered by C2.
- **Focus changes between presses:** they do not let a repeat through, unless they come with releases (C2).
- **`PICK_POINTER`** is reset by every key road (`key_pre`, `menu_key`) and set only by `menu_press`. No other door
  reaches `run_item`. `Action` events (copy, paste, info, undo, redo) carry no delete.

## (2) CardArm (ops.rs:1834)

- **Sound:**
  - A changed selection never deletes: the path lists differ, so the press arms again (the `rearm` leg).
  - A rename of the shown file between presses changes its path, so it arms again.
  - Navigating away: the selection changes, so it arms again.
  - The card check runs again at the second press, and `c == card` is compared.
- **Gaps (condition C4):**
  - **Identity is the path list, not the files.** In the 5 s window, if another actor (the shell, a ring-3 program)
    renames or creates a DIFFERENT file at an armed path, the second press deletes that file. Store each armed path's
    first cluster and size, and compare them at the second press.
  - **Card identity is `(leaf, (BS_VolID, clusters), fs, read_only)`.** Cloned cards (a dd image written to two cards)
    share VolID, cluster count, label and so leaf. Pull A and insert clone B within 5 s, and it takes the same leaf
    back (DEPARTED is keyed by serial). The second press then deletes the same path on B.
  - Add a per-mount generation (a counter stamped on each MOUNTED entry), or `slot_id` + `num_blocks`, to `CardId`.

## (3) FIXTURE_SESSION (ops.rs:1843)

- **It is compiled into EVERY build.** It is a plain static with no cfg. It is set only inside `remtrash_legs`, which
  is reachable on shipping builds through `tests remtrash` (see the blocker).
- **It opens a window:** for those ~1.5 s, any `card_check` passes the session test without a session. A real press
  could ride it only with Quarry open and no session, plus someone at the shell. That is small, but it should not
  exist in a shipping build.
- **Must be scoped tighter (C1):** `cfg(any(feature = "tests-at-boot", feature = "witness"))`, or better, pass the
  stand-in as a parameter of the fixture-only entry (e.g. `card_press_as(paths, by_pointer, fixture_session)`) instead
  of a global.

## (4) Builds without `login`

`card_check` has no session test there. Anyone at the glass may delete from a card with two presses: the machine's
one session is root's (R63). State it in the design and the LEDGER row (C5).

## (5) Mixed selection: sound, with one gap

- `trash_paths`: the home items go in ONE undo batch. A card item is refused before `trash_core` (`NO_TRASH_REASON`),
  so nothing on the card changes. The notice is CARD_NOT_MOVED_MIXED, and the status line names the card items not
  deleted.
- The `mixed` leg reads `[trashed=1 refused=1 deleted=0]`.
- **Gap (C6):** when a card item AND a home item that failed (another refusal) are both present, the other refusal's
  notice is suppressed. If anything moved, the status line does not name it either. A home item left in place is not
  told.

## (6) Read-only and exFAT cards

- The menu row reads "The card is read-only", and pressing it refuses with "The card is read-only. Nothing was
  deleted."
- `D`, Shift+Delete and Delete Permanently are refused by `card_check` ("the card is read-only").
- **But the Delete key, a Dock drop and Facet** answer "...Delete Immediately in the menu deletes it." /
  "In Quarry, Delete Immediately deletes it." That is false on a read-only card (C3).

## (7) Sentences (C3)

These are untrue in some state:

- CARD_NOT_MOVED_ALL and the dock/facet toast on a read-only card (see 6).
- "a held key does not confirm" after a click-arm and a fresh key.
- The arm notice "Nothing is deleted until you choose Click again: Delete" when the road was `D` or Shift+Delete:
  pressing the key again also confirms. The status line "within 5 s" omits the 500 ms floor ("too soon" then
  explains it).
- **A partial folder delete:** `delete_tree` stops at the first error, after deleting some children. The toast then
  says "Not deleted: <e>" and the status line "not deleted (<e>)". That HIDES a partial deletion. Say "partly deleted:
  <e>".

The rest is true in the states it can appear in:

- "Deleted", "Deleted k of n" with no Undo;
- the card-root refusal;
- "the selection is on two cards";
- the Empty Trash lines.

## (8) The fixture moved to the first removable mount

- `remtrash_at_mount` is `cfg(tests-at-boot)` and runs once (`RAN`).
- Under tests-at-boot, `register` runs the fixture SYNCHRONOUSLY inside `removable::service()`, on the x86 main loop.
  It runs for seconds (two 600 ms waits, `yield_now`), so the desk freezes for that long. Test builds only.
  Condition C7: run it from a task.
- The shell verb remains on every build. That is the blocker above.

## (9) Guarded files

Untouched. The diff touches only fs/removable.rs, fs/trash.rs, tests.rs, video/dnd.rs, video/dock.rs, video/facet.rs,
video/quarry/live.rs, video/quarry/ops.rs, two specs and docs. player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite,
bandy, video/text.rs and audio_core are not in it.

## Evidence

`remtrash-lane-serial.log:4154` reads `:: REMTRASH: card=UNAOS ... -> PASS ::`. completion=complete, wall 301.1 s,
sha 9f373733. The `card-delete` armed, ignored and refused lines at 4129-4146 match the legs.

## Conditions

- **C1** `FIXTURE_SESSION` out of shipping builds (see 3).
- **C2** The held-key rule counts any release. Count the arming key's own release, or carry a repeat flag.
- **C3** The sentences in (6) and (7). The partial folder delete must be said.
- **C4** Bind the arm to each file (first cluster and size) and to the mount instance (a mount generation in
  `CardId`).
- **C5** State that a build without `login` lets anyone at the glass delete from a card.
- **C6** In a mixed selection, also say a home item's own refusal.
- **C7** Run the at-mount fixture off the x86 main loop.
