MEASURE: PASS
MEASURE: PASS
(First line is MOVEWIN-R2, second is REMFAT-R2. Both pass only with the conditions below.)

Both designs were read against exec-fatreplace @ 7012d3d8b, read-only and by sha. Nothing was built or run. The source dumps are in src2/ beside this file.

Most serious first: the core Quarry action in REMFAT-R2 deletes nothing as written (F1). In MOVEWIN-R2, the resolve can leave an owned file public (M1, M2).

==================== MOVEWIN-R2 ====================

Your questions, answered plainly:
- **Can the resolve lose data?** No bytes. Two live entries with the same first cluster and size read the same clusters, so they read the same bytes. This holds whether a move cut made them or another OS cross-linked them.
  - What is lost is the retired entry: its name, its folder, its long name and its own 21 bytes of fields.
  - The person sees one file where two names stood. When another OS cross-linked them, one of the two "files" was already lost before UnaOS saw the card; retiring its name adds no byte loss.
  - Folder pairs: the children stay reachable through the kept name.
  - On the EL0 volume the owner row can be lost or become looser (M1, M2, M4).
- **Can a hostile card make it retire a system file's name?**
  - Yes. Someone who can write the card on another machine can plant a second entry on a system file's chain at a lower (lba, off). The resolve then keeps the planted name and retires the real one; with the rule as written, the owner row follows to the planted name.
  - This gives nothing that write access to the card does not already give: that attacker can delete the name or cross-link the chain directly. Say so in the design.
- **A retire while a descriptor is open:** no interaction if the resolve runs before any EL0 task (descriptor rows and name_gone live in RAM, so none exist at boot), and if a removable volume is resolved before it enters MOUNTED. This needs M2 and M7.
- **Different owner rows (who wins, can someone gain a file):** with the design's rule, when both slots have rows, the kept slot's owner wins and the other row is cleared. Owner A would gain owner B's bytes. A real move pair under R2's order always has the same owner on both slots, so this state only comes from damage or a planted card. Leave it alone (M4).

Conditions:

M1. **Retire order on EL0.** The design marks `0xE5` first and moves the row after. A cut between them leaves the kept entry public, which is looser. Move the row to the kept slot first (`fat_acl_move`), then `0xE5` plus `lfn_retire_prior`, then `fat_acl_clear(retired)`. This is the same order as the move itself. Add this to the cut table:
- after the row move: rows on both slots (stricter);
- after `0xE5`: kept and owned;
- after the clear: done.

M2. **EL0 placement.** The design runs the resolve at main.rs:464, under cfg baremetal, which is before the owner rows exist.
- RAM rows are rebuilt later, by `atr_maybe_boot_rebuild` at the head of `u7_launcher` (aarch64 syscall.rs:16311 -> 18076).
- At main.rs:464, `owned_owner_ppid` reads NONE for every slot. So `fat_acl_move` answers "public, no I/O" and `fat_acl_clear` does nothing.
- The durable row then stays on the retired, freed slot, and the kept file comes back public after the rebuild.
- Run the resolve right after `atr_maybe_boot_rebuild()` and before the first EL0 spawn. I did not trace every spawn site.
- At main.rs:464 under cfg baremetal it would also never run on the QEMU raspi4b lane.

M3. **The design says "both arches" for removable volumes; it is x86 only.** `removable::bind` returns early off x86 (removable.rs:120), and nothing calls `service` on aarch64. Remove "both arches".

M4. **What counts as a pair.**
- Retire one name only if both slots' bytes 11..32 are equal, except the access date at 18..19. W2 now copies 11..32, and R1 builds the new short entry from `tmpl`, so a real UnaOS cut pair matches.
- On EL0, the owner rows must be equal, or exactly one slot has a row.
- Anything else is "left" and logged.
- Pairs left by older code (the stub's fresh times differ) then go to a checker. State that.

M5. **Folder `..` comparison.** A child of the root has `..` = 0 on FAT, while the FAT32 root's first cluster is `root_cluster`. Map 0 to the root before comparing. Also note: `move_entry` still refuses directories (fat.rs:3808), so UnaOS only makes same-parent folder pairs. For those, both names "match" and the lower (lba, off) wins.

M6. **Lock order.** The order is slot, then NAMESPACE, then DIR. Take NAMESPACE before DIR for each pair. The design lists "vol_lock, then DIR ... NAMESPACE per pair", which reads as the reverse order.

M7. **Removable resolve: where it runs.**
- It must finish before the volume goes into MOUNTED.
- It must not run on the x86 main loop: `service` must stay unmasked and lock-free, and the walk plus `vol_lock` (waits up to about 8 s) would stall it.
- Run it in a task, and publish the mount after it.

M8. **x86 Sdhc is wrong in the design.** It says "x86 Default/Sdhc: not run, R99". But x86 Sdhc is writable by default (R59; fs/fat.rs:711 `write_veto` Sdhc arm), and it is mounted by bootdisk, not `removable`. Either run the resolve at the first mount per boot of every writable non-removable FAT, or state it as a residual. I did not check whether the Ahci mounts are writable.

M9. **Withdrawing the stub after the row move.** If W2 fails after `acl_move`, clear the destination row as well (`fat_acl_clear(dlba, doff)`). Otherwise a row stays on a freed slot.

M10. **`move_entry_at` is not defined.** Spell it out for the executor: either a closure parameter on `move_entry` / `rename_lfn_in_dir` that runs between W1 (or the run write) and W2, with the slot passed in and false meaning unwind; or a split into stage and commit. Calling `native_persist_create` under NAMESPACE has a precedent: `acl_clear` already runs inside the hold in `FatBackend::rename`.

M11. **Missing legs.** Add three:
- `rowmismatch=left`: rows differ, nothing retired;
- a same-parent folder pair (relocating `rename_lfn_in_dir` cut): `rdir=one`;
- on aarch64, which is owed: a planted pair whose retired slot is owned. The owner must read on the kept slot after the boot resolve.

The go-reds M-R1..M-R3 are sound. Add M-R4: `0xE5` before the row move. The row then reads public.

M12. **Cut table.** Add the resolve's own cuts (M1). Fix the W1 stub row: today the stub is created with fresh times and only the attr, and W2 then overwrites them. The table is otherwise right.

Citations: all the line numbers I checked match at 7012d3d8b. The two wrong claims are M3 and M8 above.

What matched: the order built today (stub, then name, then retire); the copy of bytes 11..32 in the one compared write; the fix to the owner row on a cross-directory move (today `acl_clear` runs first, which loosens). The resolve frees nothing, and M-R1 guards that.

Not checked: whether autorepeat exists in the EL0 boot path; every EL0 spawn site against M2's placement; whether Ahci mounts are writable.

==================== REMFAT-R2 ====================

Conditions (F1 first):

F1. **Quarry's immediate delete is refused today.** `op_delete` (quarry ops.rs:133) calls `ns_check(path, false)`, and that refuses every path outside `/home/<user>`: "files are changed only under ..." (ops.rs DIRNS). So `do_delete_card` deletes nothing as written, and the `quarry=armed,deleted` leg would read `armed,kept`.
- The authority for the immediate delete has to be stated. Today it is ns_check (home only), and then the act runs as KERNEL_PRINCIPAL.
- Proposed rule: `do_delete_card` uses its own check. Every armed path is `on_removable` and has no `..`. A session is live (any user's) or the root session is live (the seat: kernel faces reach the stick in root). Once PATHAUTH design3 r2 lands, the card's bound principal must equal the session principal.
- Do NOT widen `ns_check` itself. That would also make Shift+Delete, `D` and Delete Permanently (ops.rs:691, 996, 998; `do_delete` is one press) into one-press permanent deletes on a card, past the two-press warning. Or route those to `do_delete_card` for card paths.

F2. **Bind the armed state to what was shown.**
- Today the arm stores only the time (the `EMPTY_ARMED` pattern). Between presses the selection can change (DRAGDROP2 marks and the row), and the second press would delete items never warned about.
- `CARD_ARMED` should store the exact path list and the card's identity (leaf plus `(BS_VolID, clusters)` from MOUNTED).
- The second press deletes only if the current selection equals that list, every path is still `on_removable`, and the card has the same identity.
- **Card pulled between the presses:** today the path answers -ENODEV, because the name is in DEPARTED (removable.rs). If the same stick comes back inside 5 s it takes the name back and the delete goes ahead, on the same card, which is acceptable. The identity check also covers that.
- A pull during the delete leaves a partly emptied tree, as the design states.

F3. **A stray second press.**
- The design routes only the menu item (ops.rs:690). The Delete key (0x7F, ops.rs:997) still goes to `do_trash`, so key repeat cannot fire the delete through that key. Keep it that way, and say it in the design.
- In the menu, Return activates the lit item. If Return autorepeats, holding it fires twice inside 5 s. The design reuses `uptime_secs`, which is seconds only and cannot tell them apart.
- Arm in milliseconds. Require at least 500 ms between presses and a fresh key-down (ignore repeats), or a pointer click.
- `Empty Trash` has the same exposure today; flag it. I did not check whether Quarry's key stream carries repeats.

F4. **Mixed selection.**
- With card items and disk items selected, the label stays "Move to Trash". Disk items under the home go to the Trash in one undo batch. Card items are refused and kept. Disk items outside the home are refused by trash_core, as today.
- The design's notice text for that case is wrong: "This will be deleted immediately. The card has no Trash. Use Delete Immediately." Nothing was deleted, and nothing will be unless the person acts.
- Use: "Not moved: the card has no Trash. Select only the card's items and use Delete Immediately."
- Today the status line says "moved k items to Trash" even when some were refused (ops.rs `do_trash`). It must also say "n on the card were not deleted".

F5. **`on_removable` and paths.**
- It is keyed by MOUNTED, case-insensitive, on `/volumes/<leaf>`.
- An unnormalised path (`/volumes//X`, or any `.`/`..`) must answer false. A wrong answer only changes the refusal text, except in F1's delete check, which must refuse `..` itself.
- FAT has no symlinks. I found no alias that mounts a stick anywhere but `/volumes/<leaf>`.
- An internal data disk mounted by bootdisk is not in MOUNTED, so it does not count as a card, as required. On x86, `owns()` (removable.rs:101-110) takes Usb/UsbN and only a Default source that is a USB unit.

F6. **Internal SD reader.** A card in the x86 internal SDHC reader is a card to the person. But it is mounted by bootdisk (Sdhc, writable since R59), not by `removable`, so `on_removable` says false and it keeps the old refusal. State it, or carry a `card` flag from the bootdisk Sdhc mount. The design's claim "a FAT disk that is not removable is the boot FAT and is read-only (R99)" is false for Sdhc.

F7. **exFAT.** An exFAT stick in MOUNTED is read-only. Offering "Delete Immediately" there leads to a second press that fails with Unsupported. Label it "The card is read-only" instead.

F8. **aarch64.** MOUNTED is always empty on aarch64 (removable.rs:120), so `on_removable` is always false there, and "tests remtrash runs there when a stick is attached" will always SKIP. Say so.

F9. **Test reach.**
- `Item::label` is private to quarry ops, so a fixture in fs/trash.rs cannot read it. Put the `label` and `quarry` legs in ops.rs, or add a pub(crate) hook.
- Check the lane knob: R15 used `UNAOS_USB2=sf`, R2 uses `UNAOS_USB2=1`. I did not check arroyo.
- Add these legs:
  - `mixed`: a card item and a home item; expect `trashed=1 refused=1 deleted=0`;
  - `rearm`: the selection changes between presses; expect `kept`;
  - `perm`: Delete Permanently on a card path, matching F1.

F10. **Log line format.** The design's `[trash] path=<p> -> refused card-no-trash` does not match the existing `log()` format (`[trash] store= op=trash path= ok=0 reason=...`, trash.rs:166-172). The early return in `trash()` also skips `log()` and the `TRASH_GEN` bump. Name one exact line.

F11. **Dock and facet.** Toast only, delete nothing, as designed. I did not read past dock.rs:4586 and facet.rs:1672 to check how each handles the error today.

Citations: all checked and matching at 7012d3d8b: trash.rs:185/249/284; trash_core 286/292-293; ops.rs 133/213/240-258/266-280/690/740; undo.rs:192; dock.rs:4586; facet.rs:1672; video/mod.rs:1258; vfs.rs:1539-1550; removable.rs:368/477; bootdisk.rs:1381-1398. The missing citation is ns_check (F1). The wrong claims are F6 (non-removable FAT read-only) and F8 (aarch64 run).

What matched: a card has no Trash, decided by the mount record rather than a name pattern; the refusal reason reaches every door; the shell `rm` text needs no change; internal disks do not count as cards; the wrong R15 claims are removed.

Not checked: Quarry key repeat; whether an a11y or bus door can activate Quarry menu items for a ring-3 program (that would make it a deputy for the kernel-principal delete); dock and facet error handling beyond the cited line.
