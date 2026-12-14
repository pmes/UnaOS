# REMFAT R2: a removable card has no Trash; deleting on it is a delete, and every door says so

Status: BUILT on `exec-remfat` (LEDGER SR10272) with the measure's conditions F1-F11, which override this text where
they differ; see "Executor notes" at the end. The text below is the design as measured (REMFAT-R2.md, 151 lines),
with the measure's two wrong claims corrected in place and marked `[F6]` / `[F8]`. Was: DESIGN ONLY, per SEAT-DECISIONS.md (2026-12-15). It replaces `trash-door-security.md` (R15, REMFATSESSION).
Line numbers are at branch `exec-fatreplace` 7012d3d8b. File paths are under `unaos/crates/kernel/src/` unless
named.

## Scope

In this design:
- A path on a removable volume is never moved to a Trash, by any door.
- Quarry's Delete on such a path is an immediate delete. It takes two presses, and Quarry shows the sentence:
  **"This will be deleted immediately. The card has no Trash."**
- Every other Trash door answers the same refusal reason and deletes nothing.

NOT in this design, each decided elsewhere:
- **Who may write a stick.** One rule for ALL doors, from PATHAUTH design3 round 2: a removable volume is bound to
  the session principal present at mount, reads follow the same gate, and re-inserting rebinds. This design adds no
  `authorize_write` branch and no Trash-specific rule.
- **FAT-home Trash.** Its own small arc (see "FAT-home Trash" at the end). Its base is the PATHAUTH line (the boot-FAT
  posture).

Unchanged:
- Root's programs stay refused on a stick: uid 0 reads as `anon` (x86 arch/x86_64/syscall.rs:29862-29866,
  `attrsurf_principal`).
- In the root session a stick is reachable through the kernel's own faces only (Quarry, the console shell), which
  act as `KERNEL_PRINCIPAL`.

## Today

- `fs::trash::trash` (fs/trash.rs:185) hands every path to `trash_core::trash` (libs/fs/trash_core/src/lib.rs:286).
  That refuses a path outside the home with `files are trashed only under <home>` (lib.rs:292-293).
- So a stick file in Quarry ("Move to Trash", video/quarry/ops.rs:248 -> `do_trash` 740 -> `undo::trash`,
  video/quarry/undo.rs:192) answers "trash refused (files are trashed only under ...)". It does not say what the
  person can do instead.
- The Dock's Trash tile (`dnd_drop`, video/dock.rs:4586) and facet's Delete (video/facet.rs:1672) answer the same
  string.
- The shell's `rm` (`rm_to_trash`, fs/trash.rs:249) prints `not deleted (<reason>); rm -P <p> deletes it now`
  (fs/trash.rs:284).

## What changes

1. **`removable::on_removable(path: &str) -> bool`** is new, appended at the tail of fs/removable.rs.
   - `true` iff `path` is `/volumes/<leaf>` or below, and `<leaf>` is in `MOUNTED`. Case-insensitive, the same list
     as `mounted_names`, removable.rs:368.
   - Decided by the mount record, never by a name pattern.
   - An exFAT stick in `MOUNTED` counts too.
2. **`fs::trash::trash`** (fs/trash.rs:185): first line
   `if crate::fs::removable::on_removable(path) { return Err(String::from(NO_TRASH_REASON)); }`
   with `pub const NO_TRASH_REASON: &str = "the card has no Trash";` beside it.
   - trash_core is unchanged.
   - `restore` is unchanged: nothing on a card is ever in a Trash.
3. **Quarry's Delete on a card** (video/quarry/ops.rs):
   - `Item::label` (240-258): when `self == Item::Delete` and every selected path is `on_removable`, the label is
     `Delete Immediately`. A mixed selection keeps `Move to Trash`: the card items are refused by 2, and the person
     is told by 4.
   - `Item::Delete` dispatch (690) goes to a new `do_delete_card()` when the label rule above holds. Otherwise
     `do_trash` as today.
   - `do_delete_card` is two presses, the pattern `Empty Trash` uses (`EMPTY_ARMED`, 266-280):
     - First press: `CARD_ARMED` = uptime + 1, `refuse_notice("This will be deleted immediately. The card has no
       Trash.")` (213), and the label becomes `Click again: Delete`.
     - A second press within `EMPTY_WINDOW_S` (5 s) calls `op_delete` (133) for each selected path. It logs with
       `log_op("delete", ..)` and `refresh(None)`.
     - No undo entry, and the toast says `Deleted` without `Undo`.
4. **Every other door shows the reason.** Nothing is deleted from a drop or a key that meant "Trash".
   - **Quarry `do_trash`** (740): when `refused == Some(NO_TRASH_REASON)`, the notice is the sentence above plus
     `Use Delete Immediately.` instead of `trash refused (...)`.
   - **Dock** (`dnd_drop`, video/dock.rs:4586): on `Err(NO_TRASH_REASON)`, one toast through `crate::video::notify`
     (video/mod.rs:1258): app `dock`, title `The card has no Trash`, line `Delete it in Quarry: it will be deleted
     immediately.`
   - **facet** (video/facet.rs:1672): the same toast, app `facet`. The viewer stays open.
   - **Shell `rm`:** no code change. It already prints
     `rm: <p>: not deleted (the card has no Trash); rm -P <p> deletes it now`.

## On-disk states after a cut at each write (the immediate delete, one file)

The delete is today's `FatBackend::unlink` (fs/vfs.rs:1539-1550) under the volume lock. On the card, the first
write of the mount has already cleared FAT[1]'s clean bit (UNPLUG B703, removable.rs:477).

| Cut after | Directory | FAT | Next mount here | A foreign OS |
|---|---|---|---|---|
| nothing | file live | unchanged | nothing | the file |
| clean-bit clear (first write of the mount) | file live | FAT[1] clean bit clear | `came_dirty`: MOVEWIN-R2's resolve runs and frees nothing | "not cleanly unmounted": a check is offered |
| `0xE5` (compared: name and head) | file gone | the chain still allocated, named by nothing | lost clusters stay; UnaOS frees no unnamed chain | a checker saves or frees the lost chain; either is what delete meant |
| FAT free, copy 0 partly | gone | some clusters free in copy 0 | as above | the copies disagree; a checker repairs |
| FAT free, all copies | gone | free | nothing | clean after unmount |

Folders: `op_delete` -> `delete_tree` deletes the children first, then the folder. A cut leaves a valid, partly
emptied tree. Every remaining name is whole.

## Test (x86 lane with a removable FAT stick; aarch64 compile-only)

Lane: `UNAOS_USB2=1 UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`. With `USB2=1`, the second stick is
`builder/fat.img`, mounted by `fs::removable` under `/volumes/<leaf>`. [F9, as built: the lane ran is
`UNAOS_LOGIN=1 UNAOS_USB2=sf UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`; see Executor notes.] The verdict reads `SKIP reason=no-card` when
`mounted_names()` is empty, and a SKIP is not a pass.

New `tests remtrash` (fs/trash.rs, appended at the tail; the fixture runs as `KERNEL_PRINCIPAL`):

| Field | Steps | Expect |
|---|---|---|
| `trash` | `put_file /volumes/<leaf>/RT1.TXT`; `fs::trash::trash` on it | `Err(NO_TRASH_REASON)` and the file still stats: `refused,kept` |
| `label` | select RT1.TXT in a Quarry model built over the card folder (`columns` test harness); read `Item::Delete.label()` | `immediate` |
| `quarry` | first `do_delete_card`: the file must still stat, and `CARD_ARMED != 0`. Second: the file must not stat | `armed,deleted` |
| `dock` | `dock::dnd_drop` on a second card file RT2.TXT | `Err(NO_TRASH_REASON)`, the file still stats: `refused` |
| `home` | the same `trash` on a home file (when a home exists, else `skip`) | `trashed`, then restored |

Line: `:: REMTRASH: trash=refused,kept label=immediate quarry=armed,deleted dock=refused home=<trashed|skip> -> PASS ::`.
x86-fat.spec gets a REQUIRE on that line and a FORBID on `:: REMTRASH: .* -> FAIL`. The lane's spec runs it in the
`USB2=1` configuration only (its own spec line, as STORSLOT does).

**Go-red (one commit each, reverted after the red capture):**
- M1: drop the `on_removable` check in `fs::trash::trash`. trash_core answers `files are trashed only under`, so the
  leg reads `trash=refused-other,kept`: FAIL. The reason is the point.
- M2: `do_delete_card` deletes on the first press. Expected `quarry=unarmed`: FAIL.
- M3: `on_removable` matches a name pattern (`/volumes/` prefix) instead of `MOUNTED`. A planted `/volumes/NOTCARD`
  leaf (a mount-table dir that is not removable) reads `trash=refused,kept` where `home`-style handling was expected.
  Add leg `notcard=passthrough`: FAIL.

aarch64: it compiles. [F8: `tests remtrash` always SKIPs on aarch64 (`card=- -> SKIP`): MOUNTED is empty there,
because `removable::bind` returns early off x86 (removable.rs:120) and nothing calls `removable::service` on aarch64.
Attaching a stick does not change that; no aarch64 run of the legs is possible until aarch64 mounts removables
through `fs::removable`.]

## Kernel lines (serial, read with awk)

- `[trash] path=<p> -> refused card-no-trash` (fs/trash.rs `log`, the existing trash line with this reason).
- `[quarry] card-delete armed n=<k> path=<first>` and `[quarry] op=delete src=<p> dst=- ok=<0|1> reason=<..>`
  (`log_op`, existing).
- `[dock] drop path=<p> -> refused card-no-trash` and `[facet] trash path=<p> -> refused the card has no Trash`
  (existing facet line, new reason).

## Wrong claims removed from R15

- **"Ring 3 cannot present the kernel principal."** False. The Linux ABI writes as `KERNEL_PRINCIPAL` under
  `may_write`'s prefix check (arch/x86_64/linuxabi/sys.rs:82, 215-229). That door is PATHAUTH's to close, not this
  design's.
- **"aarch64 applies with no further change."** False. aarch64 mounts USB disks through `bootdisk`'s `new_source`
  (fs/bootdisk.rs:1381-1398), not only through `removable::bind` (removable.rs:127). `on_removable` reads `MOUNTED`,
  so a disk mounted only by bootdisk is NOT treated as a card. It keeps whatever its mount allows. [F6: the
  claim that stood here, "a FAT disk that is not removable is the boot FAT and is read-only (R99)", is false: a card
  in the x86 internal SD reader is mounted by bootdisk (Sdhc), which is writable since R59 (fs/fat.rs `write_veto`'s
  Sdhc arm). Such a card is a card to the person but not to `on_removable`, so it keeps today's Trash refusal
  ("files are trashed only under ..."). RESIDUAL, QUEUE row SDREADERCARD.]
- The REMFATSESSION admission rule (`principal == session_principal()` in `authorize_write`) is withdrawn here. Stick
  access is PATHAUTH design3 round 2's single rule.

## FAT-home Trash (its own arc, not built by this design)

Recorded so nothing is lost. It is the seat's decision (1), with no open choice. Base: the PATHAUTH line.
- **The mount record a FAT home gets.** Today a FAT home is mounted with `new_source` (not `removable`), so
  `trash_core` (home-only) is reached, but bus verbs 30/31 on it answer -EACCES. The fix is in the record the home's
  mount is built with.
- **Every `MtAs` mutator except the index append runs as the CALLER** (rename, `set_attr`, `remove_attr`), with the
  session epoch re-checked at authorize.
- **una-abi (GUARDED) lines** for verbs 30/31: insert after crates/una-abi/src/lib.rs:3646 (after
  `BUS_VERB_PREF_UNSET`'s const assert), add their const assert, and add both to `bus.rs` `verb_valid`
  (crates/kernel/src/bus.rs:85-88).

## Executor notes (exec-remfat, 2026-12-14)

Built on `exec-remfat` from 7012d3d8b, conditions F1-F11 (CONDITIONS-R2.md) binding. Commits, in order:
cda7285b3 removable, 771070c52 trash, 0fc9d0b59 quarry, 52e3131da dock/dnd/facet, 86fd1fbd1 fixture and specs,
c9ecf1202 login cfg, 11c8d133c fixture at first mount, 0b524b44f nosession leg, 9f3737330 home leg retry; then the
records commit. Paths below are under `unaos/crates/kernel/src/`.

**Where each condition sits.**
- F1: `video/quarry/ops.rs` `card_check` (the CARDPRINCIPAL comment sits on it). It does not call `ns_check`, and
  `ns_check` is unchanged. Every path must be on a card by `card_of`, with no empty, `.` or `..` part, not the card
  root, on one card that takes writes. With `login`, a session must be live (a user's, or the root session).
  Shift+Delete (`do_delete`), the menu's Delete (`do_delete_item`) and Delete Permanently on a card path
  (`delete_perm_press`) all go through `card_press`.
- F2: `CardArm` stores the exact path list, the `CardId` (leaf plus `(BS_VolID, clusters)`), the arm time in ms, and
  the key-release count. The second press deletes only if the selection equals that list, `card_check` passes again,
  and the identity is unchanged. Otherwise it says "the card was changed since the first press" and deletes nothing.
- F3: `ARM_MIN_MS` = 500 and `ARM_WINDOW_MS` = 5000 (`second_press`). A key press confirms only if a key release came
  after the arming press (`KEYUP_GEN`, bumped by `note_key_up` from `video/quarry/live.rs` `key_route`). **Finding:
  Quarry's key stream does carry repeats.** pal's typematic sends a held key as repeated `Event::Key` with no `KeyUp`
  between them (DELAY_MS 400, RATE_MS 40), and on x86 the `KeyUp` reaches `key_route` through `wc_route_event`.
  A pointer click on the menu row (`PICK_POINTER`) confirms without a release. The Delete key (0x7F) still goes to
  `do_trash`. Empty Trash follows the same rule (`do_empty_trash`, a few lines), so no EMPTYTRASHREPEAT row.
- F4: `trash_paths` and `do_trash`. On a mixed selection the label stays "Move to Trash", the home items go to the
  Trash in one undo batch, the card items are kept with the CARD_NOT_MOVED_MIXED notice, and the status line ends
  "n on the card were not deleted".
- F5: `fs/removable.rs` `card_leaf` refuses an empty, `.` or `..` part and a trailing `/`, so `on_removable` (and
  `card_of`) answer false for any unnormalised path. The `norm` leg reads four spellings.
- F6: residual, corrected in place above; QUEUE row SDREADERCARD.
- F7: `card_of` sets `read_only` for exFAT or a write veto. The label is then "The card is read-only" and a press
  says "The card is read-only. Nothing was deleted."
- F8: stated in the Test section. `tests remtrash` always SKIPs on aarch64. aarch64 was compile-checked only.
- F9: the label and Quarry legs are in `video/quarry/ops.rs` `remtrash_legs`, where `Item::label` is reachable. The
  lane knob is `UNAOS_USB2=sf` (the documented knob of x86-usb2.spec), not `=1`. Legs `mixed` (`[trashed=1 refused=1
  deleted=0]`), `rearm` (kept) and `perm` (armed) are in.
- F10: `fs/trash.rs` `log` prints `[trash] store=<s> op=trash path=<p> ok=0 reason=card-no-trash core=-`.
  `TRASH_GEN` is still bumped on the refusal, as on every trash op, so the Dock re-reads a Trash that did not change.
- F11: `video/dock.rs` `dnd_drop` calls `card_no_trash` (toast plus `[dock] drop path=<p> -> refused card-no-trash`).
  `video/dnd.rs` `deliver` shows one toast per drop. `video/facet.rs` keeps its log line, adds the same toast (app
  `facet`), and the viewer stays open. None of them deletes anything.
- a11y door (asked, QUEUE only): no door found by which a ring-3 program activates Quarry's menu items. Bus verb 25
  (`BUS_VERB_A11Y_TREE`) is read-only, and no bus verb or syscall injects pointer or key events. This was a scoped
  search (una-abi's verb and syscall list, and the x86 `wc_route_event` chain), recorded in the CARDPRINCIPAL row.

**Changed from the design, and why.**
- The lane is `UNAOS_LOGIN=1 UNAOS_USB2=sf UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`.
  `quarry` is needed for the Quarry legs and is not implied by `wc`. `login` is needed because a `wc` image without
  it stops at banner-cert before QEMU: `[wc-x] activate bare` is dead code when `boot::phase()` is the constant
  Desktop. That is a base defect (QUEUE row WCBARENOLOGIN). x86-usb2.spec's own RUN-BY hits it.
- The fixture runs once, at the first removable mount (`fs/removable.rs` `remtrash_at_mount`, tests-at-boot builds
  only), and not beside `tests trash`. On the lane the second stick is published about 50 s into the boot, after
  every boot fixture has run, so the first placement only ever printed `card=- -> SKIP`. The shell verb is
  `defer`red on every build.
- On the `login` lane no session is open when the fixture runs. The new first leg `nosession` reads the F1 refusal:
  nothing is armed and the file is kept. For the remaining legs, `FIXTURE_SESSION` (set and cleared only inside
  `remtrash_legs`) stands in for a session. While it is set, a real press in Quarry would also pass the session test.
  That window is the length of the fixture, once per boot, on tests-at-boot builds only.
- The `home` leg makes its file up to three times. On one run a put to `/home` was lost while the base FATREPLACE
  fixture was injecting lost writes on the same root FAT. That run read `home=BAD`; a file that never exists now
  reads `home=unmade`, which is a FAIL.
- `notcard` uses the path `/volumes/NOTCARD/RT1.TXT` without planting a mount: `on_removable` must answer false,
  and `trash` must not answer NO_TRASH_REASON (trash_core gives its own "files are trashed only under" refusal).
- The card root is refused in `trash_paths` with CARD_ROOT_NOT_MOVED ("Use Eject in the sidebar") and is never
  armed for delete.
- The toast line is "Not moved, nothing deleted. In Quarry, Delete Immediately deletes it." It is not the design's
  "Delete it in Quarry: it will be deleted immediately.", which read as if something had already been deleted.
- The `[trash]` line keeps the existing `store= op= path= ok= reason= core=` shape (F10), not the design's
  `[trash] path=<p> -> refused card-no-trash`.
- BP-bar-11: the card refusal lives in `fs/trash.rs` `trash`, ahead of trash_core, as the design places it. trash_core
  is unchanged.
- Base, not touched: `fs/fat.rs:7109` fails to type-check on x86 builds without the features that import
  `AtomicU32` (the plain `x86min` check and `wc,ehcihid`).

**Runs.** Type-checks: x86 (`wc,quarry,facet,login,witness,tests-at-boot,ehcihid`, and the same without `login`)
and aarch64 (`desktop_firmware,quarry,baremetal,pi,login`) rc=0 at 9f3737330. The lane ran six times. Each of the
first five found a fault in the build, the knobs or the fixture, fixed in the commit named:
1. c9ecf1202's parent: did not build (`fs::users` is `login`-gated). No QEMU boot.
2. c9ecf1202, no `login`: banner-cert red (`feature=wc ... -> MISSING`). No QEMU boot.
3. c9ecf1202 with `UNAOS_LOGIN=1`: `:: REMTRASH: card=- -> SKIP ::` before the card was mounted.
4. 11c8d133c: `quarry=unarmed,kept soon=BAD ...` (no session open) -> FAIL.
5. 0b524b44f: every leg read its word except `home=BAD` (the lost put above) -> FAIL.
6. 9f3737330: PASS, below. Run complete (`completion=complete`, full wall 301.1 s of a 300 s cap).

`:: REMTRASH: card=UNAOS trash=refused,kept norm=refused notcard=passthrough nosession=refused label=immediate quarry=armed,deleted soon=kept repeat=ignored,deleted rearm=kept perm=armed dock=refused mixed=[trashed=1 refused=1 deleted=0] home=trashed -> PASS ::`

The lane's overall rc is 1. The base's own FAIL lines on a `login`+`wc` image are unchanged and are not REMFAT's
(among them VERDICTS, HELPVERB, TSTE vfsroute.refuse, X86BIND, TESTF, SETTINGS*, PREFS*, DOCK*). An x86-usb2.spec
replay finds the REMTRASH REQUIRE (1 hit) and no REMTRASH FORBID hit. Its volid, resurvey and X86BIND REQUIREs are
short, because the root was not bound on this boot. Serial log: `remtrash-lane-serial.log` (and `.run`) beside this
file.

**Go-red mutations at 9f3737330, one lane run each, the tree restored after each (`git apply -R`; no code diff
left).** Each run completed (`completion=complete`, full wall ~301 s).
- M1 (`fs::trash::trash` without the `on_removable` check):
  `:: REMTRASH: card=UNAOS trash=refused-other,kept norm=refused notcard=passthrough nosession=refused label=immediate quarry=armed,deleted soon=kept repeat=ignored,deleted rearm=kept perm=armed dock=BAD mixed=[trashed=1 refused=0 deleted=0] home=trashed -> FAIL ::`
  The trash, dock and mixed legs all go red: trash_core refuses with its own reason, so the card's reason is lost.
- M2 (the first press in `card_press` also deletes):
  `:: REMTRASH: card=UNAOS trash=refused,kept norm=refused notcard=passthrough nosession=refused label=immediate quarry=unarmed,kept soon=BAD repeat=BAD,kept rearm=BAD perm=BAD dock=refused mixed=[trashed=1 refused=1 deleted=0] home=trashed -> FAIL ::`
- M3 (`on_removable` = the `/volumes/` prefix instead of MOUNTED):
  `:: REMTRASH: card=UNAOS trash=refused,kept norm=accepted notcard=refused nosession=refused label=immediate quarry=armed,deleted soon=kept repeat=ignored,deleted rearm=kept perm=armed dock=refused mixed=[trashed=1 refused=1 deleted=0] home=trashed -> FAIL ::`
  Both `notcard` and `norm` go red. The prefix also accepts the unnormalised spellings that F5 refuses.

## Executor notes, round 2 (review R1, 2026-12-14)

REVIEW-R1 found the two-press road sound. It found one blocker and seven conditions. `exec-fatreplace` was merged
first (eb343a7f3; it carries the `fs/fat.rs` AtomicU32 compile fix), and the plain x86 default set now type-checks.

- **Blocker: the fixture deleted files it did not make.** At 9f3737330, `remtrash_legs` made each of `RT2.TXT`..
  `RT7.TXT` on the card by unlinking that name first and then calling `put_file` (ops.rs:2078), and unlinked them all
  again at the end (:2151). `remtrash_selftest` did the same to `RT1.TXT` on the card (trash.rs:544, :590) and to
  `RTHOME.TXT` in the home (:566, :581). `RTMIX.TXT` in the home was handled the same way (ops.rs:2135, :2144). So a
  person's own file of any of those names was deleted: with no Trash on the card, and with no Trash in the home
  (`unlink`). Now (73675b1e4):
  - The fixture works only inside its own folder `RMTRSHFX`, which it makes with an exclusive create, on the card and
    in the home. If the card's folder name is taken, the fixture SKIPs, says so, and leaves the folder alone. If the
    home's is taken, the home legs read `skip`.
  - Every file is made by `fs::trash::fixture_new`: an exclusive create, then the bytes. It never uses `put_file`,
    which unlinks first. Nothing is unlinked before it is made. At the end the fixture removes only the names it
    made, then its folders. A folder that something else wrote into is left, and its name is logged.
  - New leg `clobber=refused`: inside its own folder the fixture makes `RTC.TXT`, then tries to make it again. The
    second create must be refused, and the file must still hold its first bytes.
  - Trashing the home file creates the home's `.Trash` folder if it is not there. The fixture leaves that folder: it
    adds to the person's home there, and deletes nothing.
- **C1:** `remtrash_selftest`, `FIXTURE_DIR`, `fixture_new`, `remtrash_legs`, `card_disarm` and the `tests.rs`
  `defer("remtrash")` compile only under `tests-at-boot` or `witness`. The static `FIXTURE_SESSION` is gone. The
  stand-in is now the `fixture_session` parameter of `card_press_in`/`card_check`. Only the fixture passes `true`.
  On shipping builds the parameter is always `false`.
- **C2:** `KEY_HELD[256]` marks a key held from its own key-down to its own key-up, using the byte that
  `Event::Key`/`Event::KeyUp` carry. Every key-down is noted before the focus gate in `live::key_route`. A press of a
  key already held is a repeat (`KEY_REPEAT`); no other key's release counts. `KEYUP_GEN` and `EMPTY_KEYUP` are gone,
  and Empty Trash uses the same rule. If a key-up is lost, that key keeps reading held: it cannot confirm until it is
  released again. A click still confirms. pal.rs was not touched. A repeat flag from pal would have needed nothing
  guarded, but the per-key bit was enough.
- **C3:** the sentences, listed below.
- **C4:** `CardArm.keys` stores each armed path's entry (first cluster and size), read from the card's FAT by
  `removable::card_file_key`. `CardId.mount_gen` is a number every removable mount takes. At the second press, a
  different card identity or a different entry makes the press arm again (`Armed { changed: true }`), and nothing is
  deleted. New leg `swap=rearmed,kept`. Nothing simulates a clone card. That case is covered by `mount_gen` alone.
- **C5:** without `login`, `card_check` has no session to ask. The machine's one session is root's (R63), so
  anyone at the glass can delete from a card with two presses. This is stated in the code, here, and in LEDGER SR10272.
- **C6:** the notice (`trash_notice`) and the status line also say a home item's own refusal ("Also not moved: <e>."
  / "...; trash refused (<e>)").
- **C7:** `remtrash_at_mount` spawns the fixture on a worker core (`[tests] remtrash on=task cpu=3` on the lane).
  With no worker core it runs inline and says `on=inline reason=no-worker-core`.

Sentences changed in this round (every sentence that changed):
- The arm notice: "{This will be deleted immediately. | These {n} items will be deleted immediately.} The card has no
  Trash. Nothing is deleted until you {choose Click again: Delete | press the key again or choose Click again:
  Delete}, from half a second to 5 seconds after this press."
  - When armed again after a change, it begins: "The card or a selected item changed since the first press, so
    nothing was deleted. "
- Status after arming: "nothing deleted yet: press again from half a second to 5 seconds after this press".
- Too soon: "nothing deleted: the second press came under half a second after the first; press again".
- Toast title: "Partly deleted" when a folder was stopped part way; otherwise "Deleted", "Deleted {ok} of {n}" (when
  0 < ok < n), or "Not deleted" (when ok = 0).
- Toast line when a folder was stopped part way: "Partly deleted: <name>. Some items inside were deleted before the
  error: <e>."
- Status after a delete: "deleted {n} item(s) from the card" / "deleted {ok} of {n} item(s) from the card" / "no item
  was deleted whole", followed by "; <name> partly deleted (<e>)" and/or "; not deleted (<e>)".
- New notice CARD_NOT_MOVED_RO: "Not moved: the card has no Trash, and it is read-only. Nothing on it was deleted."
- Joined to other notices: "Also not moved: <e>." Status addition: "; trash refused (<e>)".
- Dock and Facet toast line (`fs::trash::card_refusal_line`): "Not moved, nothing deleted. In Quarry, Delete
  Immediately deletes it." (writable card), "Not moved, nothing deleted. The card is read-only." (read-only card), or
  "Not moved, nothing deleted. A card is removed with Eject." (the card's own root).
- Not changed, base code: the shell `rm` line "not deleted (the card has no Trash); `rm -P <p>` deletes it now"
  (`fs/trash.rs` about line 290) is false on a read-only card, where `rm -P` deletes nothing. It is QUEUE row
  RMREADONLYLINE, and is not fixed here.

Runs, round 2:
- Type-checks at 73675b1e4, all rc=0: x86 plain default; x86 `wc,quarry,facet,login` (a shipping set: no
  `tests-at-boot`, no `witness`); x86 with the lane's set `wc,quarry,facet,login,witness,tests-at-boot,ehcihid`;
  aarch64 `desktop_firmware,quarry,baremetal,pi,login`, with and without `tests-at-boot`.
- One lane run at 73675b1e4: `UNAOS_LOGIN=1 UNAOS_USB2=sf UNAOS_WC=1 UNAOS_QUARRY=1 UNAOS_QEMU_FULL=1 ./arroyo test-fat
  sf 300`. The run completed (`completion=complete`, wall 301.1 s). Serial log: `remtrash-r1-lane-serial.log`.

`:: REMTRASH: card=UNAOS clobber=refused trash=refused,kept norm=refused notcard=passthrough nosession=refused label=immediate quarry=armed,deleted soon=kept repeat=ignored,deleted clickkey=deleted swap=rearmed,kept rearm=kept perm=armed dock=refused mixed=[trashed=1 refused=1 deleted=0] home=trashed -> PASS ::`

Go-red for the blocker, one lane run at 73675b1e4 with `fixture_new` put back to the old make (`put_file`: unlink what
is there, then write). The tree was restored afterwards with `git apply -R`. The fixture's second make of its own
`RTC.TXT` then overwrote it, so a file already at the name would be lost. The run completed (wall 301.0 s):

`:: REMTRASH: card=UNAOS clobber=BAD trash=refused,kept norm=refused notcard=passthrough nosession=refused label=immediate quarry=armed,deleted soon=kept repeat=ignored,deleted clickkey=deleted swap=rearmed,kept rearm=kept perm=armed dock=refused mixed=[trashed=1 refused=1 deleted=0] home=trashed -> FAIL ::`

The old code's deleting is shown by reading, at the lines cited above (9f3737330). No run was made of the old code
over a planted file.

## Executor notes, round 3 (review R2, 2026-12-14)

REVIEW-R2 passed the branch with conditions and closed the blocker. This round carries the three conditions, in commit
39c3a9a98:
- **C2a:** `live::key_route` now notes every key down and up at its top (`ops::note_key_event`), before every door
  inside it. The first key-down after Quarry got the keyboard back counts as held until its own key-up: a
  `PressState`'s `seen_focused` is cleared by a key event Quarry sees while it does not hold the keyboard. The
  status line for that case is "nothing deleted: the first key after Quarry got the keyboard back does not confirm;
  release it and press again". New leg `focus=kept`: click-arm; a key released elsewhere; `E` pressed where Quarry
  does not see its down; then `E`'s repeat arrives in Quarry. It is ignored (`reason=focus`) and the file is kept.
  This was done inside Quarry's code; no router file and no guarded file was touched. **Residue:** if the keyboard
  leaves Quarry and comes back with no key event reaching Quarry's router in between (focus moved by the pointer
  alone), and a key's down was taken by a door ahead of Quarry in the x86 router (`launcher`, `appswitch`,
  `shortcuts`, `shotsel`, `softy` in `wc_route_event`), that key's first repeat in Quarry reads fresh. Closing it
  needs either a note in the router before those doors (arch/x86_64/syscall.rs, not guarded, but outside Quarry) or
  a focus-change count in wm.
- **C3a:** on the menu's Return road (`PICK_MENU_KEY`), the arm notice says "choose Click again: Delete" only. It
  says "press the key again or choose Click again: Delete" only for a key verb (`D`, Shift+Delete).
- **C7a:** the fixture no longer calls `removable::service`; it only reads what the main loop mounted. The arm and
  key state is a `PressState`. The real presses use `LIVE`. The fixture's legs make their own instance and no longer
  write `MENU_DEL`: the `label` leg asks `label_for(del_kind(..), ..)`, the same function `Item::label` uses. The
  fixture still shares the undo journal (the `mixed` leg's one batch) and posts toasts, on test builds only.
- The four C4 gaps the reviewer lists are written at `CardArm`: the 8.3 alias spelling, files added inside an armed
  folder, empty files sharing the key (0, 0), and a same-size replacement that reuses the cluster within 5 s.

Runs at 39c3a9a98, all type-checks rc=0:
- x86 shipping set `wc,quarry,facet,login`;
- x86 lane set `wc,quarry,facet,login,witness,tests-at-boot,ehcihid`;
- aarch64 `desktop_firmware,quarry,baremetal,pi,login`.

There was one lane run. It completed (`completion=complete`, wall 301.2 s), and the fixture ran on a task
(`[tests] remtrash on=task cpu=2`). Serial log: `remtrash-r2-lane-serial.log`.

`:: REMTRASH: card=UNAOS clobber=refused trash=refused,kept norm=refused notcard=passthrough nosession=refused label=immediate quarry=armed,deleted soon=kept repeat=ignored,deleted clickkey=deleted focus=kept swap=rearmed,kept rearm=kept perm=armed dock=refused mixed=[trashed=1 refused=1 deleted=0] home=trashed -> PASS ::`
