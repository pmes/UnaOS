REVIEW: PASS WITH CONDITIONS

exec-remfat round 2. I read `git diff 80db53d5a..4c1d65106` by sha. Code tip is 73675b1e4; eb343a7f3 is the fatreplace merge. The two
non-merge commits read are 4cd9dcb1c and 73675b1e4. Notes and copies are in reviews/remfat/r2/ (code.diff, ops.diff, ops.rs, removable.rs, fat.rs).
Nothing was built or run.

## Blocker: closed

The fixture now deletes only what it made, on every path.

- **Card folder.** `remtrash_selftest` (trash.rs) makes `<card>/RMTRSHFX` with `t.create(.., Dir)`.
  - FatBackend `create` refuses an existing name (`locate_in_dir` Ok -> `Backend("exists")`, vfs.rs:1458). UnaFS/mem backends do the same (vfs.rs:3095).
  - If the folder is not made, the fixture SKIPs before touching anything. The spec FORBIDs that SKIP on the lane.
- **Files.** Every file goes through `fixture_new` (exclusive create, then `write_all_at`), and only a successful create is pushed on `made`.
  - No unlink comes before any make. The old `put_file` / pre-unlink is gone from both `remtrash_selftest` and `remtrash_legs`.
- **Deletes during the legs.** They are all inside the fixture's own folders:
  - `card_press_in` second presses on RT2/RT3/RT8;
  - the `swap` leg's `t.unlink(&r9)`;
  - the `rearm`/`perm` legs, which only arm.
  - If a make failed, the legs still press on that path, but inside RMTRSHFX. Only a concurrent foreign writer into the fresh folder could have put anything there.
- **Cleanup.** It unlinks only `made` entries that still stat, then `remove_dir` on the two folders. A non-empty folder is left and named.
  - The home is created only if absent (`made_base`) and removed only if it is then empty.
- **Early returns.** None after the card folder is made, in either function.
  - If a create succeeds and the write then fails, the file is not in `made`: it leaks, and its folder stays. Nothing is deleted.
- **The home `.Trash`.** `trash()` of the fixture's home file may create the home `.Trash` folder and rewrites its index. `restore` renames the file back.
  - trash_core's `trash` never evicts or purges, so the person's Trash items are untouched.
  - The folder and index rewrite stay. This is an addition, not a deletion, and it is disclosed in DESIGN.
- **Go-red.** `clobber=BAD -> FAIL` with `fixture_new` reverted to `put_file`. That shows the leg reads the overwrite.

### Shipping feature sets

Shipping builds have no fixture, no `tests remtrash` verb and no session stand-in.

- **What is gated.** These compile only under `any(tests-at-boot, witness)`:
  - `remtrash_selftest`, `FIXTURE_DIR`, `fixture_new`;
  - `remtrash_legs`, `card_disarm`;
  - the `defer("remtrash")` in tests.rs:491.
- **`remtrash_at_mount`** is `cfg(tests-at-boot)`.
- **`witness` is off for the shipping media.** arroyo arms `witness` only for the battery verbs (test/test-fat/test-arm/kernel8-test/test-install). esp-x86/esp-arm/esp-jetson/kernel8/x86/arm leave it off (arroyo:45-61).
- **`FIXTURE_SESSION` is gone.** The builder reports a type-check of x86 `wc,quarry,facet,login` (no witness, no tests-at-boot) at rc=0.

### Can a non-fixture caller pass `fixture_session = true`?

No.

- `card_press_in` and `card_check` are private `fn`s in ops.rs.
- The only callers:
  - `do_delete_card` (ops.rs:2089) passes the literal `false`;
  - the fixture's `click`/`key` closures pass it inside the cfg-gated `remtrash_legs`.
- `delete_perm_press` and the public `card_press` were removed.

## C1: closed

See the shipping feature sets above.

## C2 (KEY_HELD): closed for the reviewed case, one residue

- **The case from R1 is fixed.** A key is held from its own down to its own up. Another key's release no longer counts: the `other` leg holds `D`, presses and releases `x`, and `D` still reads "repeat".
- **Click-arm then a fresh key confirms** (`clickkey` leg). Empty Trash uses the same rule.
- **Keys above 255.** `Event::Key`/`KeyUp` carry a `u8`, so `KEY_HELD[c as usize]` cannot index out of range. A key code above 255 is not representable.
- **Modifiers.** They only matter if the router sends them as `Event::Key`. Then they are tracked like any key, and a held Shift's repeats cannot confirm anything.
- **A lost or mismatched KeyUp** leaves the key reading held. That is the safe side: the key cannot confirm and a click still can. Example: a release delivered as `d` after Shift came up first, while the press was `D`.
  - The status then says "a held key does not confirm; release it and press again", which stays false until the key is released where Quarry sees it.
  - Minor.

**Residue (condition C2a): the key's down is seen only if no earlier door took it.**

- `note_key_down`/`note_key_up` run in `live::key_route` "before the focus gate". But key_route is reached only after the earlier doors have declined the event:
  - x86 syscall.rs:7319 (`launcher::key_door || appswitch::key_door || ... || quarry::key_route`);
  - inside key_route itself, `dnd::key`, `fileview`, `player`, `textedit`, `settings`, `activity`, `facet` ... (live.rs:2129-2135).
- **What can happen.** A key pressed while another window's door consumes it is never marked held. If focus then moves to Quarry while that key is still held, its first typematic repeat reads FRESH.
  - Sequence: arm Delete Immediately by click; click into a text editor; press and hold `D`; click back into Quarry within 5 s. The repeat deletes.
- **Why it is a condition, not a FAIL.** It is a multi-step sequence by the person, with a real key-down, so it is not a one-press or no-press delete.
- **The fix.** Note down/up at the router before any door, or treat the first key-down Quarry sees after a focus change to Quarry as held. Either way, a key whose down Quarry did not see cannot confirm.

## C4 (CardArm keys, mount_gen): closed in substance, with notes

- **`mount_gen`.** It comes from `MOUNT_SEQ` per `RemVol` push (both the FAT and exFAT arms) and is part of `CardId` equality. A pull+reinsert or a clone card always differs.
- **`card_file_key`.** It walks from the root with `e.name().eq_ignore_ascii_case(c)`. `name()` is the decoded LFN when present (fat.rs:178), so a long-name entry spelled by its long name, as Quarry's paths are, is found.
  - A path spelled by its 8.3 alias would not match `name()` (fat's own `eq_name` accepts both). It returns `None` at both presses, so the comparison is vacuous, which is the R1 behaviour.
  - Quarry never builds alias paths, so this is a note only.
- **Folders.** The key is (the folder's first cluster, 0). Replacing the folder is caught.
  - Entries added inside the folder during the window are deleted with it. That is what deleting a folder means, and the notice says the folder.
- **Zero-length files.** Their key is `(0, 0)`, so two different empty files compare equal, and a swap of one empty file for another is not seen.
  - Does it matter? No data can be lost: the deleted file has no bytes. Only its name/entry goes, which is the armed name.
  - The other cases are caught: an empty file replaced by a non-empty one, or one that grows.
  - Not a condition. Could be stated in the comment.
- **Same-size swap reusing the freed cluster** (unlink, then a new file of identical size whose first cluster is the one just freed): not seen.
  - The armed name and size are the same, and the bytes may differ. This needs another actor within 5 s.
  - Accepted residue. State it beside `card_file_key`.
- **A second read path.** `card_file_key` opens a fresh `fat::mount_source` without the volume lock. A torn read during a concurrent write gives a mismatch (re-arm, safe) or a `None`/`None` vacuous match.
  - Note only.

## C3: sentences as now written

Every sentence is true in every state it can appear in, except one (condition C3a).

**C3a, the arm notice on the menu-Return road.**

- The text is "Nothing is deleted until you press the key again or choose Click again: Delete ...".
- `menu_key`'s Return sets `PICK_POINTER = false` (ops.rs:1511), so `by_key` is true. But after a pick the menu is closed, and pressing Return again in the list does not delete (it opens or does nothing).
- For a Return pick the text must be "choose Click again: Delete". It is only true for `D` and Shift+Delete.
- The fix: pass the road (key verb vs menu Return), not just `!PICK_POINTER`.

**The rest checks out:**

- **Changed prefix:** "The card or a selected item changed since the first press, so nothing was deleted." It is true: the changed branch deletes nothing and re-arms.
- **"from half a second to 5 seconds after this press":** matches `ARM_MIN_MS`/`ARM_WINDOW_MS` (age < 500 too-soon, > 5000 expired).
- **The `deleted_lines` titles:**
  - "Partly deleted" appears only when `removed > 0` before the error.
  - "Not deleted" appears when ok = 0 and nothing is partial.
  - The partial line names the item and the error and says some items inside were deleted. That is true: `removed` counts unlinks and rmdirs that succeeded.
  - A multi-item press with a partial and other failures lists both in the status.
  - Edge: `ok == 0` and `partial` set gives "Partly deleted" plus "no item was deleted whole; X partly deleted (e)". That is true.
- **`CARD_NOT_MOVED_RO`:** true. Mixed RO + writable card items cannot happen, because one press goes to one notice and all card items in a Trash verb are refused alike.
  - If a selection spans an RO card and a writable card, the RO sentence wins: "it is read-only. Nothing on it was deleted." That is true of both cards, but it under-informs about the writable one. Minor.
- **`card_refusal_line`:** root / read-only / writable, each true.
- **"Also not moved: <e>."** and "; trash refused (<e>)" are true.
- **The shell `rm` line on a read-only card** is false, as the builder found. It is QUEUE RMREADONLYLINE. Fine as a row.

## C5: stated

It is stated in the code comment, DESIGN and LEDGER SR10272.

## C6: closed

`trash_notice` lists every kind left in place; the status line appends "; trash refused (e)" after a move count.

## C7: closed, with one race (condition C7a)

The fixture runs on a worker task (lane: `[tests] remtrash on=task cpu=3`). With no worker core it runs inline and says so.

**C7a, the fixture calls `removable::service()` itself.**

- `remtrash_selftest`'s first loop iteration calls `crate::fs::removable::service()` before `unplug_target()`. That now runs on cpu 3 while the main loop runs `service()` too.
- `service()` is documented as "the main-loop half". `reconcile` checks `held` and pushes into MOUNTED in separate lock holds.
- Two concurrent reconciles, which happen if `usb_publish_gen` changes between the two `SEEN_GEN` swaps (a pull or second insert at that instant), can:
  - mount one device twice, with two `VolState`s, two independent writers on one card;
  - or depart it twice.
- **Exposure is small.**
  - It is limited to tests-at-boot builds.
  - It is one call at task start: the at-mount path already knows a card is mounted, so the loop exits on the first check.
  - It needs a publish change in that instant.
- **The fix.** Do not call `service()` from the fixture when it runs off the main loop (the at-mount entry). Or keep the call only for the shell verb on the main loop.
- **The fixture also drives Quarry state from cpu 3:** CARD_ARMED, KEY_HELD (`note_key_down(b'D')`), MENU_DEL, the undo batch, and notifications.
  - On a lane nobody is at the glass. On a tests-at-boot build used by a person, a real press during the ~3 s fixture could interleave with the fixture's arm, and the fixture can leave `KEY_HELD[D]` set.
  - Test builds only. Note it in the fixture header.

## Guarded files: untouched

The non-merge diff touches only fs/removable.rs, fs/trash.rs, tests.rs, video/dock.rs, video/facet.rs, video/quarry/live.rs, video/quarry/ops.rs, x86-usb2.spec and docs. The fat.rs line in the range is the merged fatreplace fix (a99848f93).

## Evidence

- `remtrash-r1-lane-serial.log`: `:: REMTRASH: card=UNAOS clobber=refused ... clickkey=deleted swap=rearmed,kept ... -> PASS ::`.
  - The run file reads `sha=73675b1e`, `completion=complete`, wall 301.1.
  - The `card-delete` lines match the legs: by=click/key, two "repeat", "rearmed reason=changed".
- Go-red: `clobber=BAD -> FAIL`.
- The spec now FORBIDs any REMTRASH SKIP.

## Conditions

- **C2a:** a key whose down another door consumed reads fresh on its first repeat in Quarry. Note keys at the router before the doors, or treat the first key seen after focus arrives as held.
- **C3a:** the arm notice's "press the key again" is false on the menu-Return road.
- **C7a:** the at-mount fixture calls `removable::service()` concurrently with the main loop. Drop that call off the main loop.
- **Notes for comments (no code owed):**
  - `card_file_key`: the 8.3-alias spelling gives a vacuous match; an empty file's key is (0,0); a same-size cluster-reuse swap is unseen.
  - The fixture touches Quarry's global key/arm state from a worker core on test builds.
