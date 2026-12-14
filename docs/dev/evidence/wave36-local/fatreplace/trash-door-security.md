# REMFATSESSION: a removable FAT volume admits the active session's user (design for measurement, R15)

Status: DESIGN ONLY. No code has been written for it. The seat's ruling on C: an independent measurer reads this
before any code. Line numbers are at branch `exec-fatreplace` 1bdb6fe2d.

## The ruling, restated

Facts:
- Homes, `/apps`, `/lib` and `/var` live on the UnaFS system volume (R94, R99).
- The boot FAT is read-only for every principal, root included (R99).
- What stays writable on FAT is REMOVABLE media, and the person's hardware is the person's (R130).

Rule:
- A removable FAT volume admits writes from the ACTIVE SESSION'S USER, that is the programs of the person who is
  logged in.
- It never admits `anon`, and never a principal outside the active session.
- The boot FAT is unchanged.

## Today (what the design changes)

- `FatBackend::authorize_write` (vfs.rs:1428) checks in this order:
  1. `bootfat::refuse(..)` or `read_only()` answers Unsupported;
  2. then `principal == self.principal || principal == KERNEL_PRINCIPAL`;
  3. else Denied.
- Every live FAT mount is built with `KERNEL_PRINCIPAL` as its principal. Among them is the removable one,
  `removable::bind` (removable.rs:127):
  `FatBackend::new_source(&v.name, KERNEL_PRINCIPAL, true, v.source())`, wrapped in `RemFat`, whose
  `authorize_write` (removable.rs:587) forwards to the inner backend.
- Result: on a removable stick, only the kernel principal is admitted. A ring-3 program's principal is
  `user:<name>#<uid>` or `anon`, so it is refused everywhere on FAT.
- Kernel-side callers (the console shell's verbs, Quarry's in-kernel file actions, the trash API's `Mt`) pass
  `KERNEL_PRINCIPAL` and are admitted.

## Who is admitted (after)

On a mount whose record says REMOVABLE, `authorize_write(rel, p)` admits exactly two kinds of principal:

1. **The kernel principal.**
   - Unchanged.
   - Kernel-side acts are the person at the machine acting through kernel UI (the console, Quarry), or the kernel's
     own bookkeeping.
   - Ring 3 cannot present it: every ring-3 door computes the principal from the caller's slot.
2. **`p == session_principal()`.**
   - That is the live session's user string, read at the moment of the check, and only when a user session is live.

Everything else is Denied (`-EACCES` at the syscall):
- `anon`;
- any other `user:` string (another user, or a user whose session ended);
- a program-name or image-hash principal (aarch64 `PRIN_PROGRAM_NAME`, `PRIN_IMAGE_SHA256`).

The checks before it are unchanged:
- `bootfat::refuse` and `read_only()` still answer first (Unsupported). R99's boot FAT is therefore refused to the
  session user too.
- `MountTable`'s `machine_store_wall` still runs before any backend.

The read side is unchanged: `world_readable` is true for removable mounts today.

## Where the principal comes from

It is the same per-slot principal SYS_OPEN checks:

- **x86.**
  - `attrsurf_principal(row)` (x86 syscall.rs:29862) answers `user:<SESSION_NAME>#<uid>` when
    `slot_user_live(row)` (syscall.rs:23955) is non-zero, else `anon`.
  - `slot_user_live` answers the slot's uid ONLY when `SLOT_EPOCH[row] == SESSION_EPOCH`, that is when the slot was
    stamped in the session that is live now.
  - SYS_OPEN's ACL refusal uses the same function (`rootacl::store_open_refused(.., &attrsurf_principal(row))`,
    syscall.rs:32570), as do SYS_PATH_READ/WRITE (30060) and the attr surface (29892).
  - `session_principal()` (new, x86): `user:<SESSION_NAME>#<SESSION_USER>` when `SESSION_USER` (syscall.rs:23814) is
    non-zero, else `None`. It is read under the same `without_interrupts` + `SESSION_NAME` lock that
    `attrsurf_principal` uses, so the two cannot spell one user two ways.
- **aarch64.**
  - `attrsurf_principal_of(&current_principal())` (aarch64 syscall.rs:25785, 17082). `current_principal` reads the
    slot stamp through `session_epoch_filter` (17076), which answers NONE for a stamp from a closed session. NONE
    becomes `anon`.
  - SYS_OPEN's ACL (aarch64 `sys_open`, 9012) reads the same `current_principal()`.
  - `session_principal()` (new, aarch64): `attrsurf_principal_of(&SESSION)` when `SESSION.kind == PRIN_USER`
    (`SESSION` is the record `session_name`, 24501, reads), else `None`.

One function, `fs::users::session_principal() -> Option<String>`, dispatches to the arch half. `vfs.rs` calls only
that.

## How "removable" is decided: the mount record, never a path or a name

- `FatBackend` gains one private field, `removable: bool`. It is false in every existing constructor.
- One new constructor, `FatBackend::new_removable(volume, source)`, sets it. Its only caller is `removable::bind`
  (removable.rs:127). That function builds mounts only from the reconciled list of USB volumes (`MOUNTED`), which
  the xHCI attach path fills.
- `authorize_write` reads `self.removable`. It never looks at:
  - `rel` or the mount point (`/volumes/...`);
  - the volume label;
  - the `BlockSource` variant. A `Usb`/`UsbN` source is also how the x86 boot stick is reached on some lanes, so
    the source is not the test.
- A volume is removable because the code that mounted it is the removable attach path.
- `RemFat::authorize_write` keeps forwarding to the inner backend, so the check lives in one place, vfs.rs.
- A grep gate in the change asserts that `new_removable(` has exactly one caller.

## Log out, and fast user change (R69: the old session's writes stop)

- **Log out.**
  - Order on x86: `session_logout_as` (x86 syscall.rs:23845):
    1. end the session's processes (`session_end_processes`);
    2. bump `SESSION_EPOCH`;
    3. zero `SESSION_USER`;
    4. clear `SESSION_NAME`.
  - Order on aarch64: `session_logout` (aarch64 24493) ends the processes, then bumps the epoch.
  - After that:
    - `session_principal()` is `None`. Every non-kernel principal is refused on removable FAT until the next login.
    - A slot that survived anyway (a straggler, or a task mid-exit) reads `anon` (the epoch check), so it is
      refused even after the next user logs in.
- **A call in flight.**
  - Each `FatBackend` mutator authorizes once, at its start, then runs to its end under the volume lock. A write
    that passed `authorize_write` before the logout completes that one call.
  - A composite (`put_file_atomic`, the trash move) authorizes each step. Its next step after the logout is
    refused.
  - The trash move leaves the state `trash_core` already documents for a failed step:
    - the index append fails and is undone ("never leave an unindexed item");
    - or the rename never happened.
  - Stated residual: one mutator call may complete after the logout's epoch bump.
- **The same user logs in again.**
  - `session_principal()` is that user's string again, but the old session's slots were ended, or read `anon` by
    epoch.
  - Only programs started in the new session are admitted.
- **Fast user change** does not exist today (no code path switches the live user without a logout).
  - When it lands, the switch MUST bump `SESSION_EPOCH` and replace `SESSION_USER`/`SESSION`. That requirement is
    added to multiuser.md with this change.
  - Then the background session's programs read `anon` (x86 epoch check) or NONE (aarch64 filter), and get
    `-EACCES` on removable FAT. This is the same as the "second user" case below.
  - If that later design keeps a background user's identity live for their OWN home, that is a separate ruling. On
    removable FAT the answer stays: only the ACTIVE session writes.

## A second user's background program

- Today there is one live session, so a "second user's program" is one stamped in an earlier session.
- It reads `anon`, so its write is Denied and SYS_* answers `-EACCES`.
- With fast user change, it is the same: its principal is not `session_principal()`. Even if its stamp kept a
  `user:` string, the string names another user, so it is Denied (`-EACCES`).

## Root

- On x86 the ROOT session's programs carry uid 0, and `attrsurf_principal` answers `anon` for uid 0.
- So root's ring-3 programs are refused on removable FAT by this rule.
- That matches "never anon". The measurer is asked to say whether root's programs should be admitted. If yes, the
  change is one line in `session_principal()`, and the ruling is Peter's.

## Both arches

- The check is arch-neutral (vfs.rs, `fs::users::session_principal`). The principal halves are named above.
- aarch64 mounts no removable FAT today: `removable::bind` returns early off x86 (removable.rs:120).
- So on aarch64:
  - the rule compiles;
  - `new_removable` has no live caller;
  - the aarch64 EL0 FAT volume (`BlockSource::Default`) keeps its own owner-row model unchanged.
- When removable mounts reach aarch64, the rule applies with no further change.

## The verbs (TRASH 30, RESTORE 31)

Free on this branch, on main 131d89584 and on every hw-*/seat branch (checked at the C pre-design). The una-abi
lines, verbatim, additive, after `BUS_VERB_PREF_UNSET` (lib.rs:3645):

```rust
/// Bus verb: move a path under the caller's home into the Trash, as the CALLER's principal (REMFATSESSION).
pub const BUS_VERB_TRASH: u8 = 30; // 29 is BUS_VERB_PREF_UNSET; 40..=42 are the AUDIO_SOURCE verbs
/// Bus verb: restore a trashed name to its recorded path, as the CALLER's principal.
pub const BUS_VERB_RESTORE: u8 = 31;
```

- Like AUDIO 40-42, they are not added to `BUS_VERB_ALL` in the same commit (the precedent for a new verb pair).
- They are dispatched in `bus.rs`'s verb match (bus.rs:87) and in the two arch dispatchers (x86 syscall.rs ~25036,
  aarch64 ~23099).
- Body: the path, UTF-8, at most `BUS_BODY_MAX` (una-abi lib.rs:635) bytes. The answer is 0, or `-EACCES`, `-ENOENT`, `-EINVAL` or `-EIO`.
- Fulfilment:
  - `trash_core::trash` over a new `MtAs { mt, who }` seam. The MOVE (`rename`) runs as `who`, the caller's
    principal.
  - The index append runs as the kernel, as the seat ruled earlier.
  - `who` comes from the same function SYS_OPEN uses (above).
- On a removable FAT volume, the move then passes only for the active session's user, through the rule above.
- On the UnaFS home, the native ACL decides, unchanged.
- On the boot FAT: Unsupported (R99).

## Tests (named; positive and negative; both arches compile; x86 runs)

Lane: `UNAOS_USB2=sf UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`. The second stick is the REMOVABLE volume under
`/volumes/<name>`; the first stays the boot/test FAT.

One witness line:
`:: REMFATSESSION: user=ok anon=refused other=refused stale=refused boot=refused kernel=ok record=ok -> PASS ::`.

| Leg | Setup | Expect |
|---|---|---|
| user (positive) | log in user A (a fixture test user, to be added beside the `login` fixtures); a ring-3 program started in that session writes `/volumes/<usb2>/RF1.TXT` through SYS_PATH_WRITE, then TRASH 30 / RESTORE 31 on a file under A's home when the home is FAT | write 0; verbs 0; the bytes read back |
| anon | a program started before any login (slot unstamped) writes the same path | `-EACCES`; the file absent |
| other | user A logs out, user B logs in; a program B starts writes the stick (admitted); a slot stamped under A (kept alive by a fixture straggler hook, to be added) writes | B: 0. The A-straggler: `-EACCES` (reads `anon` by epoch) |
| stale | a write in progress when the logout lands: a fixture hook (to be added) runs the logout mid-call | that call completes; the NEXT call answers `-EACCES` |
| boot | the session user writes the boot FAT | Unsupported (`-ENOTSUP`), unchanged |
| kernel | a kernel-side `MountTable::put_file` as `KERNEL_PRINCIPAL` on the stick | admitted, unchanged |
| record | a FAT mount built by `new_source` at a `/volumes/...` path (the fixture mounts the stick a second time under another point, not removable) | the session user is Denied there: the decision follows the record, not the path |

Red-first:
- one commit with the witness line asserting the rule before the rule exists. `user=` reads `refused` and is red.
- One mutation per new rule:
  - `authorize_write` without the `removable` test: `record=` goes red;
  - `session_principal()` that ignores `SESSION_USER == 0`: `stale=` goes red.
- aarch64: compile only, stated.

Not covered by these legs: metal (no stick on a bench runs this); a real fast user change (it does not exist).

## Proposed `docs/SECURITY.md` text

(To be appended under "Hardening ledger → x86_64" when built; not applied now.)

> - [ ] **A removable FAT volume admits the ACTIVE SESSION'S user, and nobody else from ring 3 (REMFATSESSION,
>   design `dev/evidence/wave36-local/fatreplace/trash-door-security.md`; not built).**
>
>   Homes and the system live on UnaFS (R94, R99), and the boot FAT is read-only for every principal (R99). What
>   stays writable on FAT is removable media, and the person's hardware is the person's (R130).
>
>   `FatBackend::authorize_write` admits, on a mount whose RECORD says removable (`removable: true`, set only by
>   `FatBackend::new_removable`, whose one caller is the USB attach path `removable::bind`), the kernel principal
>   and `fs::users::session_principal()`: the live session's `user:<name>#<uid>`.
>
>   It refuses (`-EACCES`):
>   - `anon`;
>   - any other user;
>   - a program or image principal;
>   - every program stamped in a closed session. Their slot reads `anon` through the session epoch (x86
>     `slot_user_live`, aarch64 `session_epoch_filter`), the same principal SYS_OPEN checks.
>
>   Log out ends the session's programs, then bumps the epoch, then clears the session user. From then on no
>   ring-3 write reaches a removable volume until a user logs in, and only that session's programs are admitted.
>   The boot FAT's refusal answers first and is unchanged.
>
>   TRASH (bus verb 30) and RESTORE (31) move as the caller's principal, through this check, and write the Trash
>   index as the kernel.
>
>   Witness: `tests remfatsession` → `:: REMFATSESSION: … -> PASS ::`.
>
>   **Not closed:**
>   - one mutator call that authorized before a logout completes after it;
>   - root's ring-3 programs read `anon` and are refused (a ruling is owed);
>   - fast user change does not exist; when it lands it must bump the epoch;
>   - aarch64 mounts no removable FAT yet;
>   - kernel-side acts (console, Quarry) stay admitted as the kernel.
