# MEASURE R1: HELDHOME-RESTORE

MEASURE: PASS WITH CONDITIONS

Read against 25f18ff1c by sha. Read only: nothing built, nothing run. Every crash state below is reasoned from the code.
Paths as in the design (`users.rs` = `unaos/crates/kernel/src/fs/users.rs`, `core` = `unaos/libs/sys/pathauth_core/src/lib.rs`, `ufs` = `unaos/libs/fs/unafs/src/fs.rs`).

## 1. Security

- **C1. A grant on the top folder survives.** 3.3 strips `grants:*` "from every object below the top" and only sets the top's `owner`. Grants are read from the inode that holds the row (`unafs.rs:6379-6385`, `6561`; writes `vfs.rs:1762`), and after the strip that inode is the top, for every file. A planted or old `grants:<p>` there gives `<p>` the whole folder while sealed, and the receiver's files after Final. Section 4 says grants are stripped; the mechanism does not do it.
- **C2. `admin_authority` is not "administrators only".** With no session and either no loaded store or no administrator row it returns `Ok` as `system` (`users.rs:3511-3517`). A damaged USERS.DAT loads as an empty store (`users.rs:590-600`), so whoever can edit the disk can reach that state. The design's "it refuses with `no-admin-session`" holds only when a store with an administrator is loaded. The enforcement point itself (inside the kernel body, not the screen) is right. The check is of the session, not the caller, so no syscall or bus verb should reach `kept_apply`.
- **C3. Authority and receiver are asked once, then a long walk runs.** Both can change before the last write.
- **C4. FAT Give can become the receiver's settings folder.** The target leaf is the old account name (3.5). `settings` is a legal account name (`users.rs:284-291`, 8 characters) and `<home>/settings` is the preferences store (`prefs.rs:165-174`). If the receiver has no settings folder yet, a planted folder with that name supplies their login items. FAT folds case. "Give puts it in a subfolder, where nothing starts it" is then false.
- **C5. New Account empties one key only.** The same folder holds remembered decisions: trusted foreign programs and network `always` (`prefs.rs:1370-1397`; used at `apptrust.rs:269`). A planted folder carries those into the new account.
- **C6. Seal and rename must be one commit.** Today they are a rename and nothing else (`users.rs:3328`). Rename, power cut, then seal leaves the public state on disk for good, since the seal is repeated only when somebody restores. Seal first, then rename, is safe too: a `kernel` row is judged Hold, not Adopt (`core:372-378`).
- "Closed to every person" during the strip is not exact. A file inside with its own row stays open to that owner, and one with a `machine`, `system` or `scratch` row stays public (`core:274`), until its batch lands. So the checks in step 3 must be repeated, or made in the same transaction as each strip.
- No step was found that makes one person's files owned by an account the administrator did not pick. No road to administrator rights was found: the role is not read from the folder.

## 2. The five faults (and the two extra)

| Fault | Real? | Line | Cure |
|---|---|---|---|
| Set-aside UnaFS home public | Yes. Row none or `machine`, held because of a foreign row inside or more than 512 objects | `users.rs:3324-3331`, `core:274`, `core:372-385` | Right with C1 and C6 |
| FAT parking loses name and store id | Yes. `r.store` is dropped, the record deleted | `users.rs:4413`, `4347`, `4357-4361` | Right for FAT. See C7, C8 |
| `deluser` text on FAT | Yes. On UnaFS the same text is true, so branch on the seat | `users.rs:2899` (UnaFS: `1607`) | Right. Settings says only `deleted <name>` (`settings.rs:1513`); say it there too |
| Return deletes an account | Yes, and pressing Delete twice does too | `settings.rs:1847`; `1852-1854` to `1498-1499` | Incomplete. `Yes` is also painted as the default button (`1461`) |
| Trash depth | Yes. Refuses past 6, after deleting shallower siblings | `tcore:393-401`, `trash.rs:29`, `167` | Must be a loop, not a larger number: the bound protects the kernel stack |
| "Files set aside" cut | Yes | `users.rs:3336`, `dialog.rs:660-679` | Right |
| FAT folder to Trash | Yes | `fat.rs:3808-3810` | Right |

## 3. Crash safety and mechanism

- **C7. On UnaFS the seal erases the only record of who owned the folder.** 3.1 says "the uid is in the top row"; 3.3 overwrites that row with `kernel`. There is also no store id on UnaFS, so the "same uid from another computer" answer in section 4 does not exist there.
- **UnaFS Put Back can never be offered.** The login that sets a home aside makes a fresh one at once (`users.rs:3328`), and Put Back needs "no home standing". Step 5 would build a button that never shows.
- **C8. Dead end on FAT.** A folder parked before this change has no record, so no Put Back. `parked_home_refuse` still blocks that uid's fresh home (`users.rs:925`, `4685-4690`), and Give to that person calls `ensure_home`, which refuses for the same reason. That person stays locked out, which is the case the design most wants to cure. Way out: when the uid is live, offer Put Back with a question that says the owner could not be checked.
- **C9. Journal recovery.** (a) A torn journal falls under "anything else" and blocks every later restore; it is written before any change, so a bad crc means nothing moved and it can be dropped. (b) "Only the old entry" writes `..` into the folder's first sector by cluster number. First check that the cluster is allocated and its `.` entry names itself. (c) While both names exist and recovery is waiting, deleting from the new name would free clusters the old name still holds. Keep the receiver's home closed until recovery has run.
- FAT Put Back: record, then rename. A cut after the record leaves the folder parked and its record intact. Right. `fat_write_in` deletes and then creates (`users.rs:4297-4309`), so a torn `HOMEUID` record is possible; the retry replaces it.
- `HELDHOME` record before the park: a torn record means the rename had not started. Right.
- UnaFS Final: two operations under one commit is an existing shape (`vfs.rs:2163-2183`). On any failure it must call `request_mount_discard`, or a staged owner row can land with a later commit while the folder is still in `/home`.
- New Account: use `create_row`, not `adduser_commit`, which makes a home at once (`users.rs:2435`). Check that `/home/<name>` is free **before** the account is made: a deleted UnaFS account leaves its folder there.
- **C10. Long names.** The walk rule "own name must match the entry" fails for good files: a name too long for the inode trailer is stored as none (`ufs:4377-4383`), and one such file refuses the whole folder. Read none as "take the entry's name".
- The "NEW call" for old objects exists as `relink_inode` (`ufs:4415`); it is `pub(crate)`.
- Two volumes: `/home` can be on UnaFS while older parked folders are still on the FAT. Neither final step can cross volumes. The design does not say what the list does. Show only the volume `/home` is on, or refuse with a sentence.
- Strip removes `una:trash-*` below the top. On Put Back that takes away Put Back for items in the person's own Trash. Leave those keys on Put Back.

## 4. Defaults

- Administrator may give to themselves: acceptable with the serial line. Better if the question also says so when receiver and administrator are the same.
- Never expiring: right. Login screen offers nothing: right, given C2.
- A person whose home is set aside sees a notice only. That is right once C8 has a way out.

## 5. Words and buttons

- `Only <name> will be able to open them.` is false today: Quarry and the shell read as the kernel (QUEUE QUARRYPRINCIPAL), which the design itself says in section 7. Drop the line until that lands.
- `Your earlier files did not match this account.` is false when the home was set aside only for holding more than 512 objects. Use `Your earlier files could not be matched to this account.`
- `set aside <date>` is false for a UnaFS account's home left at `/home/<name>`, which was never set aside, and UnaFS has no recorded date.
- `Cancel` last is the default and Esc picks it (`dialog.rs:149-155`). Trap: the hook then receives `ok = true` for Cancel (`dialog.rs:375`, `392`). The code must read `last_button()`, as `apptrust.rs:304-311` does.
- The other sentences fit their limits and read plainly.

## 6. Build order

- **First thing to go wrong: `homes` will not be a command.** Verbs are listed in `midden_core::HOST_VERBS` (`unaos/libs/sys/midden_core/src/lib.rs:387`). Step 3 names only `shell.rs` and `help.rs`.
- Step 5 as written cannot offer Put Back on UnaFS (C7).
- Put the Return fix in step 2, not step 10: it is live and small.
- The notices must name the `homes` command only once step 3 is in.
- No guarded file is needed. `dialog.rs`, `settings.rs` and `midden_core` are not on the list.

## Not measured

Dialog layout, walk times, sector ordering on a real stick, and what Holocron does in a New Account whose ring was made with the old password.
