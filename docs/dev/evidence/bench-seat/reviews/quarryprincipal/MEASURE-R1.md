MEASURE: FAIL

Independent measure of `scratch/quarryprincipal/DESIGN.md` (GLASSAUTH), read at `d4f299e9a` by sha only
(`git show` / `git grep`), no build, no QEMU. Paths below are `unaos/crates/kernel/src/<path>:<line>` at
`d4f299e9a` unless another root is named.

Verdict in one paragraph. The shape is right: one handle that carries one principal, the authority that already
exists does every refusal, fixtures pass the kernel handle, a token gate in `./arroyo check`. It is close to the
smallest thing that is right. It fails as written for five reasons, each fixable in the design text before any code:
(1) V37 changes `vplay::read_all`'s signature, and the guarded `video/player.rs` calls it eleven times, so C5 cannot
be built without the owner; (2) the shell sentence "no one is logged in" is false on the lock screen, where someone
is logged in; (3) the serial wire and every headless `login` lane change principal (kernel to anon, or refused) and
the design leaves that undetermined (U3) although every image line builds `login`; (4) the gate's stated claim (§7,
"cannot be reached without a raw table … all three are tokens") is false: `use` lines are skipped, a string literal
`"kernel"` is not a token, and raw FAT handles and `nsgen_mock_table()` are not tokens; (5) an export or a sliced
screenshot cut off by logout leaves a half-written file, because the epoch also refuses the job's own cleanup. The
census missed a handful of sites; only one of them would ship a read hole if the executor follows the census
literally (the wallpaper preference, item 1). A live privilege escalation found in passing (a user named `kernel`,
`machine` or `system`, item 4) is closed by V11, but nothing stops the name being taken again.

---

## 1. Completeness of the census

Method: every line under the kernel that names `vfs_mount_table(`, `MountTable`, `KERNEL_PRINCIPAL`, `with_unafs*`,
`fs::unafs::*`, `fat::mount*`, `filetype::type_of(`, `assoc::opener_for(`; every `crate::fs::<mod>::<fn>(` called from
`video/` and `shell.rs` (de-duplicated, 130 functions, each judged); every verb `shell.rs` dispatches to another module
(`shell.rs:5329`, `:5431`, `:5567`, `:5570`, `:5602`, `:5992`, `:6162`, `:6167`, `:6360`); every `shell.rs` hit attributed
to its enclosing `fn` and compared with S1–S14 and K11/K12.

### 1.1 Sites the design missed

| # | file:line | what it does | hole? | caught by the C3 gate? | fix |
|---|---|---|---|---|---|
| M1 | `video/settings.rs:322` `apply_wall` (called at `:394` login load, `:421` the pane, `:2290` any change of `display.wallpaper`) → `wallpaper::cmd` → `wallpaper::load` (`video/wallpaper.rs:321`) → `facet::decode_file` | decodes a path taken from the person's own prefs store as the kernel and paints it as the backdrop. `display.wallpaper` is writable by the person (`pref set`, the prefs bus), so `pref set display.wallpaper /home/b/x.png` shows another user's picture. | **Yes, if V45 is done at the shell site only** (the census names only `shell.rs:5561`). | No: `settings.rs:322` and `wallpaper.rs:321` carry no token. The token is inside `facet.rs`, and an executor can satisfy it with `Actor::kernel()` inside `load`. | `wallpaper::load(path)` makes `Actor::person()` itself (or takes `&Actor` and both `cmd` callers pass the person). Only `load_default`'s `/WALL.PNG` arm (`wallpaper.rs:313`) is the kernel. |
| M2 | `video/quarry/openers.rs:69` `open` — the one router for Quarry double-click, Open With, the Launcher (`launcher.rs:932`); it calls `attrcols::queue_open` (`:71`), `filesearch::note_opened` (`:71`), `textedit::request_open` (`:90`), `player::request_open` (`:108`, `:119`), `launch` (`:82`) | routes a person's path to every viewer. Not in §5 except `:74` (K8). | Partly: the content readers behind it are in the census (V17/V18/V35/O2), but the Player's own path reads are not (item 9). | `:74` only. | Ask once here: `let a = Actor::person()?; a.stat(path)?` before any route. This is the caller-side check that leaves `player.rs` untouched (item 9). |
| M3 | `video/launcher.rs:921`–`:933` `open_file` (`type_of`, `opener_for` at kernel, then `openers::open`) | a Launcher file hit opened by path. The hits come from `filesearch` (already the session's), so this is an R1-class derived read. | No (R1). | Yes (`type_of(`, `opener_for(` tokens). | covered by M2's ask. |
| M4 | `video/prtscr.rs:847` `mount_capture_target` (`fat::mount_program_source` `:848`, `fat::mount_source(Usb)` `:865`) and its users `:1206`, `:1571` | on a non-native root, Print Screen writes through a raw `FatFs`, below the mount table and every ACL. | No: the kernel chooses the path; the person cannot steer it. | **No** (`fat::mount` is not a token). | allow-list it with that reason; make `fat::mount` a token (item 6). |
| M5 | `install/abimage.rs:218` `stage_image` via `shell.rs:5602` `stage <path>` (x86 `installdemo`, admin only by `admin_authority`) | reads a person-typed path as the kernel; the refusal words (`source-missing` / `not-a-kernel-elf` / `source-read`) tell the administrator whether a file exists in another home and whether it is a kernel ELF. | Small (administrator only). | No (`install/` is out of scope). | one `a.stat(path)` in the `stage` arm before `abimage::verb` (a SAME-LINE fold in `shell.rs:5602`). |
| M6 | `shell.rs:456` `vfs_read_open` — the third front door (cp `:702`/`:829`, mv `:990`, cat `:1090`/`:1665`, `:1120`, stat `:1263`, find `:1340`, du `:1401`, ls `:1649`, getfattr `:8889`); `shell.rs:754` `vfs_gate_ok` | S1 names only `vfs_read_target` and `vfs_write_open`. | No (the verbs are in S2–S12). | Yes. | name it in S1: all three doors return `(Actor, path)`. |
| M7 | `shell.rs:694` → `fs/filetype.rs:201` `carry_in` (`cp` copies `una:type`/`una:preferred`: `get_attr(src, KERNEL)`, `set_attr(dst, KERNEL)`) | R1-class (the source was read as the person first). | No. | Yes (`MountTable` param). | list it in S3; `carry_in` runs only after `a.read(src)` succeeded. |
| M8 | `video/quarry/quicklook.rs:409`–`:410` `preview_set` | fixture (driven by `tests`). | No. | Yes. | add to the fixture allow-list. |
| M9 | `fs/trash.rs:136` `list`, `:144` `read_file`, `:101` `stat` (principal-free), reached by `trash::entries`/`count`/`restore`/`empty` from `video/quarry/columns.rs:596`/`:1166`, `ops.rs:242`/`:813`, `undo.rs:261`–`:382`, `dock.rs:4206`/`:4506` | O1 changes only `acting()` (the writes). The reads are of the trash under `home_base()`, which is the session's own home or `/home` (root session). | No while `home_base()` is the session's home. In the root session (`/home`) it lists `/home/.Trash`-shaped paths at kernel. | No. | state it in O1: `home_base()` in the root session must not be `/home` for reads; with `acting()` = anon the root session's Trash simply fails; say so. |
| M10 | `fs/appres.rs:384` `sight(path)` from `video/dock.rs:4925` and `video/wm.rs:30507` (`app_name_arm_launch`), `fs/appres.rs:340` `sight_in` from `columns.rs:388` (K8) | reads the program's resource block at kernel and caches it system-wide (`remember`, `admit`). Runs after the person's launch read (V33/S10). | No (R1). | No. | add to R1's list; no change. |

Checked and not missed (person-path free or kernel-chosen paths): `video/loginwindow.rs:129` (one attribute, value
must pass `appres::knows`, `:142`); `video/text.rs:1027` `volume_face` (its only caller, `lumen.rs:416`, passes a
literal, so **G3 needs nothing**); `keyring.rs` (kernel-chosen ring paths in the session's home); `fs/jobs.rs` (fixed
`/jobs`); `help/index.rs:214` (fixed paths); `execname.rs`, `ring3abi.rs:59`, `window2.rs`, `striaapp.rs`,
`soundopeners.rs`, `smallfix6.rs`, `boot.rs:474`, `arch/x86_64/syscall.rs:29996`, `arch/x86_64/sched.rs:8247` (fixtures or
fixed paths); `arch/x86_64/syscall.rs:30785` (`spawn_path_checked` already asks with `read_as`); `drivers/ehci/bthid.rs`
(link keys); `wifi/firmware.rs` (firmware tree); `install/uninstall.rs` (admin, `/apps`); `video/quarry/iconview.rs:90` and
`video/filesearch.rs:593` `blit_path_icon` (no I/O: a lookup in the sighted registry, `fs/appres.rs:536`–`:541`);
`video/clipboard.rs` (epoch-checked); every `shell.rs` hit not in S1–S14 is a fixture (`listed`, `verdict`,
`volume_identity_is_medium_derived`, `layout_mv_witness`, `vfs_aclsym_witness`, `x86bind_*`, `lfnmv_witness`,
`storm_fat_writer` `:6807`) or K7-shaped (`dispatch_command:5633`, the USB FAT label).

Not checked: `arch/aarch64/syscall.rs` (113 hits; the ring-3 door, audited by the PATHAUTH review), the native
`SYS_PATH_*` bodies, `drivers/xhci/ptp.rs` beyond its verb words, `prefs.rs`/`prefs_client.rs` beyond `home_unwritable`.

## 2. The principal rule

**Root session = anon.** At `d4f299e9a` the root session is "no user session and `ROOT_LIVE`"
(`fs/users.rs:1924`). `ROOT_LIVE` starts true (`:1918`) and drops at any login (`:885`), at boot 2's login screen
(`:3148`), and at root's logout (`:1006`); root can never log in (R100, `fs/users.rs:3168`–`:3170`). So on an image with
the screen built (x86 `wc`, aarch64 `desktop_firmware`) a person is never at the glass in a root session, except in the
moment before the store resolves. Where the screen is not built (`fs/users.rs:1935`–`:1936`, `:3152`–`:3153`), the root
session is the boot session for the whole run: every headless `login` lane, and the serial wire.

- What the person sees, if they ever do: `anon` can list `/` and `/home` on a native root. Both are `KERNEL_TREES`
  (`libs/sys/pathauth_core/src/lib.rs:279`) stamped `machine`, and `owner_reads_public` (`:274`–`:276`) reads `machine`
  for everyone. Each home carries its user's row, so the per-entry filter hides every home. On a FAT root
  `boot_fat_read` permits `root-listing` and `home-listing` (`:198`, `:206`). **U1 answered: Quarry opens.** It shows the
  system trees and an empty `/home`, and every change outside `/var/tmp` is refused.
- So R7 needs no ruling for the glass. It needs a ruling for **the serial wire**, which the design folds into "the
  shell is the person's" (§5.2). The wire cannot be told apart by `Origin`: `main.rs:2766` dispatches lines typed in
  the glass console window as `Origin::Door`, the same tag `serialdoor.rs:180` uses. Under the design, in every
  headless `login` lane the wire's `cat`/`ls`/`write`/`mkdir` run as `anon`. On metal, at the login screen and the lock
  screen, every file verb on the wire answers "no one is logged in". Every image line builds `login`
  (`unaos/scripts/image-line.env`, `-pi.env`, `-orin.env`, `-zenbook.env`), so this is the bench, not a corner.
- **No-login build = kernel** is right. The no-login build is a dev lane only (no image line builds it); the design
  text calls it "the default", which reads as if people run it. A no-login build booted on a login card is the
  person holding the card, the same reach as the card in another computer (R11). Refusing homes it does not own
  would need a users store it does not compile. Accept R11 as written; correct the word "default".
- **Lock and login screens.** Nothing else browses: the login window reads one attribute per home, filtered by
  `appres::knows` (`video/loginwindow.rs:141`–`:142`); the wallpaper probe at the login screen has no `whoami`, so it reads
  only `/WALL.PNG` (`video/wallpaper.rs:296`–`:313`). The screen states are `Open | SetPw | CreateUser | Unlock | Words`
  (`video/login.rs:793`). **Risk not examined by the design:** any login-time hook that reads or writes the home while
  one of those states is still up (the first-login `SetPw` of R65, `settings` login load `:394`, Print Screen's capture
  folder, the keyring) would now be refused silently. The design must list the login-ok hooks and show each runs
  after `is_open()` is false or uses a kernel-chosen path with the kernel handle.

## 3. Check-then-use (R1)

What an attacker gains. The swap needs write access at the checked name. A person cannot move another user's object
into a folder they control, because moving it needs write on its source folder (`owner_write`,
`pathauth_core/src/lib.rs:407`–`:425`), and scratch entries leave only by their owner (`:414`–`:415`). There are no
symlinks or hard links (`link`/`symlink` are ENOSYS, review §1). The ask and the derived read happen in the same pass,
milliseconds apart. What leaks if it ever happens: a MIME type, an opener name, Get Info's attribute rows, fact
attributes, a trust verdict, a version list. That bound holds. **Accept R1.**

Should the `fs/` helpers take the `Actor`? Their signatures should not change: `type_of_in`, `opener_for_in`,
`info_rows`, `refresh_in`, `launch_gate` and the unafs version calls have kernel callers in `fs/`, `drivers/` and the
fixtures. But **`Actor::table()` should not exist.** Each derived lookup should be an `Actor` method that asks first and
then calls the helper with its own table (`a.type_of(p)`, `a.opener_for(p, mime)`, `a.info_rows(p)`,
`a.refresh_facts(p)`, `a.save_view(dir, cols)`, `a.launch_gate(p)`, `a.versions(p)`/`a.read_version`/`a.restore_version`,
`a.copy_to_apps(p)`). That is about ten two-line methods in `fs/pathauth.rs`. It removes the per-site
`a.stat(p)?; helper(a.table(), p)` pair at about 15 sites (V9, V10, V12, V21–V23, V26, V28, V31–V33, O3), and it
removes the `.table()` token and its allow-list lines. A fn that is allow-listed for `.table()` can do anything with
the raw table, and the gate cannot see it. Smaller and stronger.

## 4. Found in passing: which must be in this change

- **`video/quarry/ops.rs:916`–`:917`: live privilege escalation on x86 `login` builds.** `session_user()` is the bare
  name. `fs/users.rs:284` `name_ok` accepts `kernel`, `machine`, `system`, `anon` and `scratch` (only `root` is refused,
  `:767`, `:3247`). For a user named `kernel`, the attribute-column edit calls `af::edit_in(.., "kernel")`
  (`video/quarry/attrcols.rs:499`), which is `KERNEL_PRINCIPAL`: any attribute on any path except
  `owner`/`grants:`/view/times (`fs/attrfacts.rs:60`–`:62`). That includes `una:preferred` and `una:type` on other
  users' files and on the type registry. For `machine` or `system`, `owner_write` matches the machine and system trees
  as owner (`pathauth_core/src/lib.rs:422`; the comment at `:267` assumes no principal is ever spelled `machine`). For
  any ordinary name the bare principal matches no row, so the owner is refused on their own files: a lock-out, not a
  hole. The fix in V11 (`a.who()`) closes it. **In this change, plus one line:** `name_ok` refuses the principal words
  (`kernel`, `anon`, `machine`, `system`, `scratch`), so the next bare-name slip cannot become the kernel.
- **aarch64 Quarry fence = all of `/home`** (`ops.rs:36`–`:45`, x86-only `session_user`; ops run as `P = KERNEL`
  `:21`). Live on the Pi image line (`image-line-pi.env`: `LOGIN` + `QUARRY`): one user can rename, delete and copy in
  another's home. **In this change** (V24/V25).
- **`snapls`/`snapcat` as the kernel** (`shell.rs:7762`, `:7825`). A live read of any file's old contents by any user.
  Two arguments. **In this change** (S13).
- **Export writes as the kernel** (`video/export.rs:289`, `:306`, `:314`, `:499`–`:500`). Any user can overwrite any
  non-vetoed file, including other homes and `/system`. **In this change** (V39).
- `snap`/`snapdrop` (`shell.rs:7729`, `:7743`): any user can drop the volume's snapshots, which is everyone's version
  history. Not a path read, but a file operation the shell runs as the kernel for a person. One line, the `stage`
  pattern (`admin_authority`, `shell.rs:5602`). **In this change** (R9 becomes closed).

## 5. `/var/orphans`

U5 answered. Orphan entries do not carry their owner's row; they carry the kernel's. `native_unlink_pinned`
(`fs/vfs.rs:4419`–`:4441`) renames the object into `/var/orphans/<id>`, sets `owner = kernel` (`:4432`) and removes every
`grants:` row (`:4433`–`:4436`). The folder itself is made with `owner = kernel` (`fs/pathauth.rs:619`–`:624`). `kernel`
is not a public owner (`owner_reads_public`, `pathauth_core/src/lib.rs:274`–`:276`), so `list_as` and `open_read` refuse
everyone but the kernel. **The listing fix closes this part; nothing more is needed.** One edge: `:4432` and `:4435`
ignore their errors (`let _ =`). If the owner stamp fails the object keeps its old row (still private), but if a grant
removal fails, that grantee can still read the orphan. Make the two writes fail the unlink with `busy`, the same as
the rename at `:4431`. That is a line in `vfs.rs` (line-pinned: a LINE-NEUTRAL fold), so take it or record it; it is
not this arc's hole.

## 6. The gate

Evasions of the gate as specified (§7):

1. **`use` lines are skipped.** `use crate::shell::vfs_mount_table as t;` then `t().read(p, 0, n)` has no token on any
   scanned line. The same works for `use crate::fs::unafs::with_unafs_read;` and `use crate::fs::filetype::type_of;`
   (the token is `filetype::type_of\(`, so a bare `type_of(` passes).
2. **A literal principal.** `fs/attrsys.rs:146`–`:220` (`do_set`/`do_get`/`do_list`/`do_query`/`do_stat`) and
   `fs/vfs.rs:4318` `native_obj_open` take a principal string and build their own table. `do_stat(p, "kernel", ..)`
   from `video/` names no token. `lumen.rs:41` already calls `do_stat` this way, outside the scope.
3. **Raw backends.** `fs::fat::mount*` returns a `FatFs` with its own read and write (used in `video/prtscr.rs:848`,
   `:865`; `shell.rs:2315`, `:3900`, `:5633`, `:6815`); `fs::unafs::mount_bound_handle` (`wifi/firmware.rs:584`);
   `fs::vfs::nsgen_mock_table()` returns a `MountTable` without naming the type (`video/quarry/live.rs:3923`).
4. **Lexical attribution charges every token in a fn to one entry.** A fn allow-listed for `KERNEL_PRINCIPAL` may
   later grow `vfs_mount_table().read(..)` silently.
5. **Trailing comments.** Many lines here end in long `//` comments that name tokens (e.g. `quarry/live.rs:500`). The
   gate must strip a trailing `//…` before matching, or the allow-list fills with false hits.

**A type-level seal** (`MountTable`'s principal-free verbs and `vfs_mount_table` invisible to `video/` and `shell.rs`):
Rust visibility cannot express it. `pub(in path)` only widens to ancestors, and `video/` and `shell.rs` are siblings of
`drivers/`, `prefs.rs`, `keyring.rs`, `install/`, `wifi/` and `tests.rs`, which hold about 100 of the 303
`vfs_mount_table()` calls. Sealing would mean routing all of them through `fs/`. The other compile-time route,
`#[deprecated]` plus `#![deny(deprecated)]` in `video/mod.rs` and `shell.rs`, warns at every legitimate use elsewhere
and edits line-pinned files (`vfs.rs`, `video/mod.rs`). Both are larger than the change. **The token gate is the right
shape** (the `genetfs-gate.sh` precedent, `unaos/arroyo:9341`). Harden it as in conditions 8–9. Also state its residual
honestly: a new `fs/` function that takes a path and reads inside is invisible to it, and the review is the guard
there.

## 7. The Actor after logout (epoch)

- `hda_play` stream (`drivers/hda_play.rs:531`–`:541` `VfsSrc`, `:833` `wav_job`): reads only. The next chunk is
  refused, the decoder ends with "vfs read", and the desktop is closed anyway (R69). Fine.
- Quarry copy (`ops.rs:138`–`:167`): synchronous, one call, so a logout cannot land mid-copy. Fine.
- Text save: `put_file_atomic`. Fine.
- **Export** (`video/export.rs:286`–`:308`, `:496`–`:503`): the job outlives the session; nothing stops it at logout (no
  logout hook names `export`). After the epoch moves, the next `write_all_at` is refused, the job calls `abandon`,
  and **`abandon`'s `unlink` is refused too** (the same epoch rule). Result: an `ftyp+mdat`, no `moov` partial file
  stays in the user's home, and no one is told. The next login finds a file that will not play.
- **Print Screen's sliced capture** (`video/prtscr.rs:1135`, the `JOB` parked between slices) has the same shape.
- Fix (smallest): the epoch refuses every verb except `unlink` of a path this handle created (record created paths
  in the `Actor`; it is the `begun` flag export already keeps). Or allow-list `export.rs|abandon` and the capture's
  abandon to unlink with the kernel handle, reason "removes the partial file this job created". At the next login,
  say once: **"An export was stopped when you logged out; the unfinished file was removed."** (One toast, from a flag
  the job sets.)

## 8. The sentences in §3

| Sentence | True in every state it appears? | Says what to do? | Change |
|---|---|---|---|
| Shell: `{verb}: {path}: no one is logged in (-EACCES)` | **No.** `Refused::Screen` includes `Unlock` (the lock screen, `video/login.rs:793`): someone is logged in. It also shows on the serial wire at the bench. | No. | Two sentences by reason. Screen: `{verb}: {path}: the screen is locked; unlock it first (-EACCES)`. NoSession: `{verb}: {path}: no one is logged in; log in first (-EACCES)`. |
| Quarry list pane: **You don't have permission to see what's in "{leaf}".** | **No** for an owner whose file or folder is a Doubt (review condition 2: a row-less `parent == 0` object refuses its own owner with `Denied`). Also `{leaf}` of `/` is empty. | No. | Close or measure review condition 2 first (it is still open at `d4f299e9a`), or word it to hold: **You can't see what's in "{leaf}": you don't have permission, or its permissions could not be checked.** Use the path when the leaf is empty. Add **Ask its owner to share it with you.** where a grant exists to ask for (`setfattr grants:`, S12). |
| Print Screen: **…you don't have permission to write to your Desktop folder.** | Only when `Denied`; a person's own Desktop is refused only by Doubt. Same note. | No. | as above. |
| Quick Look / Open / Get Info / Play: "…you don't have permission to read it." | Yes, with the Doubt caveat. | No. | add the ask-the-owner clause, or leave it; the owner's call. |
| Change / paste / Trash / restore / save / export / hardware report | Yes. | Partly. | fine. |
| Handle kept past logout: wire only | True. The partial-file case needs the one toast in item 7. | — | — |

## 9. Guarded files: the Player

How `player.rs` reads its file. It does not read file bytes itself. Audio goes through `hw::open`/`facts`/`seek`
→ `drivers/hda_play.rs:1295` `open_player`, `:1266` `facts`, `:1281` `seek_to` (`video/player.rs:128`–`:135`); video
goes through `vid::start` → `vplay::start` (`:969`–`:970`). Inside `player.rs` it reads by path at kernel only:
`attr_facts` (`:191`–`:203`: the `media:duration_ms` and codec attributes) and `vid::wants` (`:966`–`:967`:
`filetype::type_of`, a head sniff that says video or not). `learn` (`:206`) runs even when the play was refused
(`:249`, `:274`–`:275`). The Player's only live entries are `player::request_open` from `quarry/openers.rs:108` and
`:119`. Its `vid` shell verb takes no path (`:2432`–`:2449`).

If `player.rs` is not changed:
- With an ask at `openers.rs:69` (M2) and person handles inside `hda_play` (O2) and `vplay::start`/`read_all` (V37),
  one user cannot play another user's media. The open is refused before the latch, and the bytes are read as the
  person.
- What remains: duration, codec and "is video" of an object swapped in at the checked name between the ask and the
  Player's drain. That is R1's bound, and it needs write access at that name. No content.
- **The design conflicts with this.** V37 makes `read_all(&a, …)`, and `player.rs` calls `vplay::read_all(path)` eleven
  times (`:1560`, `:1684`, `:1739`, `:1839`, `:1879`, `:1889`, `:2062`, `:2070`, `:2170`, `:2240`, `:2270`, all in the
  `nle_fx` fixtures). Changing the signature edits a guarded file. Keep `read_all(path)` as the kernel reader (it
  stays on the allow-list as "fixture reader; player.rs fixtures") and add `read_all_as(&Actor, path)` for the glass
  roads (V16, V37's open, EDL and reels). `hda_play::open_player(path)` keeps its signature and makes
  `Actor::person()` inside, storing it in the stream. No guarded file changes.
- G1 (`attr_facts`) stays as a stated residual (R1 class). G2 is answered: no direct read in `player.rs`.

## 10. Size

Sixty-three sites is the honest count. Most are mechanical: `mt()`/`vfs_mount_table()` becomes `a`, and the
`KERNEL_PRINCIPAL`/`P` argument disappears because the `Actor` verbs carry it. What to cut is in the CUT list. What
to add is small: M1, M2, the reserved names, `read_all_as`, the export cleanup and the two shell sentences.

---

## CONDITIONS (an executor can build from these)

1. **Ruling first (owner): the serial wire's principal.** Either (a) the wire acts as the glass person, as designed.
   Then, before C8, list every arroyo lane that builds `login` and types file verbs on the wire, and re-baseline those
   lanes as `anon`. Or (b) the wire is the machine's console and acts as the kernel, the same reasoning as R11. Then
   tag the wire separately from the glass console window (they share `Origin::Door`: `main.rs:2766` and
   `serialdoor.rs:180`) with one static set around `serialdoor.rs:180` and the non-glass branch at `shelltask.rs:345`,
   and make `Actor::person()` answer kernel while it is set. Recommended: (b), because it keeps every lane and the bench
   unchanged and the glass is the only place a person acts. Record the ruling in RULINGS.md before C8.
2. **Root session stays `anon`** (no ruling needed: R100 makes it unreachable for a person at the glass). Write U1's
   answer into §4: Quarry opens, shows the system trees and an empty `/home`, and refuses changes outside `/var/tmp`.
3. **Login-time hooks.** Before C5, list every hook that runs at `login ok` and touches the home (settings load
   `video/settings.rs:394`, the wallpaper probe, Print Screen's capture folder, the keyring, `jobs::owe`,
   `assoc::stamp_owed`). For each, show either that it runs after `crystal::login::is_open()` is false or that it
   uses a kernel-chosen path with an allow-listed kernel handle. Add a witness leg `login-furniture`: after `login(gaa)`,
   `~/Desktop/WALL.PNG` loads as `gaa`.
4. **M1:** `wallpaper::load` reads as the person (it makes `Actor::person()` itself, or takes `&Actor` from both `cmd`
   callers, `shell.rs:5567` and `video/settings.rs:330`). Only `load_default`'s `/WALL.PNG` arm is the kernel. Witness leg
   `wall-other`: `pref set display.wallpaper /home/gab/GA-PIC.PNG` as `gaa` must not paint it.
5. **M2:** ask once at `video/quarry/openers.rs:69` (`Actor::person()`, then `a.stat(path)`), before every route. The
   bodies still read through their own person handles.
6. **Guarded `player.rs` untouched:** keep `vplay::read_all(path)` (kernel, allow-listed for the `player.rs` fixtures)
   and add `vplay::read_all_as(&Actor, path)` for the glass roads. `vplay::start` and `hda_play::open_player`/`facts`/
   `seek_to` make or keep the person handle internally, with unchanged signatures. Record G1 (`attr_facts`) and `vid::wants`
   as R1 residuals.
7. **No `Actor::table()`.** Add `Actor` methods that ask and then call the `fs/` helper (`type_of`, `opener_for`,
   `info_rows`, `refresh_facts`, `save_view`, `launch_gate`, `versions`, `read_version`, `restore_version`, `copy_to_apps`).
   No `fs/` signature changes.
8. **Gate hardening:**
   - scan `use` lines too; a hit there is charged to `<module>`;
   - strip trailing `//` comments before matching;
   - add the tokens `"kernel"` (the literal), `fat::mount`, `mount_bound_handle`, `nsgen_mock_table`, `attrsys::do_`,
     and a bare `type_of(`/`opener_for(` following a `use` of them (or simply the `use` hit);
   - allow-list entries become `<path>|<fn>|<token>|<reason>`, so one entry admits one token in one fn;
   - give the gate a `--seed` mode that prints the current hits as entry lines, so the fixture list is generated.
9. **Gate scope** adds `drivers/hda_play.rs` (O2 is a person road there). The gate's own text states the residual: an
   `fs/` function that takes a path and reads inside is not seen.
10. **Reserved names:** `fs/users.rs:284` `name_ok` refuses `kernel`, `anon`, `machine`, `system`, `scratch`. Host test
    beside the existing name tests.
11. **V11 lands in C4 as designed** (`a.who()` at `ops.rs:917`). Witness leg `attr-edit-name`: a user named `kernel`
    cannot be created; an attribute edit as `gaa` on `/home/gab/GA-OWN.TXT` is refused.
12. **Export and sliced capture after logout:** the epoch refuses every verb but `unlink` of a path the same handle
    created (record created paths in the `Actor`). `abandon` (`export.rs:303`) and the capture's abandon remove their
    partial file. At the next login one toast: **"An export was stopped when you logged out; the unfinished file was
    removed."** Witness leg `ended-export`: start an export to `~/GA.MP4`, log out mid-run, and the file must be absent.
13. **Shell sentences by reason:** Screen gives `…: the screen is locked; unlock it first (-EACCES)`; NoSession gives
    `…: no one is logged in; log in first (-EACCES)`.
14. **Quarry/Print Screen sentences hold under Doubt:** either close or measure review condition 2 (count of
    `parent == 0` non-system inodes = 0 on each track root) before C4, or use **You can't see what's in "{leaf}": you
    don't have permission, or its permissions could not be checked.** Use the path when the leaf is empty.
15. **S1 names all three front doors** (`vfs_read_target` `:437`, `vfs_read_open` `:456`, `vfs_write_open` `:478`).
16. **M5:** `stage <path>` asks `a.stat(path)` before `abimage::verb` (a SAME-LINE fold at `shell.rs:5602`).
17. **`snap`/`snapdrop`** require `admin_authority` (`shell.rs:7729`, `:7743`); R9 closes.
18. **K10 becomes a check:** a native create as a person already writes `owner = <principal>` (`fs/vfs.rs:1967`–`:1973`),
    so V40's person create makes `stamp_owner`'s kernel write (`prtscr.rs:2700`–`:2705`) unnecessary. Remove it, or keep
    only `home_owner` as a read. U4 is answered.
19. **§4 wording:** "Build without `login` (the default)" becomes "a dev-lane build without `login`; every image line
    builds `login`."
20. **M4, M8, M10** go on the allow-list with their reasons; **M7** is listed in S3 and **M9** is stated in O1.

## CUT

1. **C3's OWED ratchet.** Land the gate once, in the last code commit, with the final allow-list. There is one
   executor in sequence, so there is nothing to ratchet against. This drops writing and then deleting about 63
   `OWED GLASSAUTH C<n>` lines and the "from C10, OWED is red" rule. Ten commits become nine.
2. **`Actor::table()` and its allow-list lines** (condition 7): about 15 per-site ask-then-table pairs collapse into
   methods.
3. **The `screen=pure` fallback leg.** `./arroyo check` already runs `pathauth_core`'s host tests (`unaos/arroyo:9447`–
   `:9450`, `-p pathauth_core`). If the lock cannot be raised headless, the leg prints `skip`.
4. **"Once per reason per site per boot"** dedupe state for `[glassauth] refused`. Use one line per refusal behind the
   existing serial rate limit, or one global once-per-reason bit.
5. **Two enums for one answer.** `Refused` in `fs/pathauth.rs` and `GlassWhy` in `pathauth_core` are the same two words.
   Keep the core's and re-export it.
6. **K10's kernel write** (condition 18).
7. **U1, U4, U5, U7, U8 and G3** are answered here; drop them from §10 and §5.4.

## Not checked

- `arch/aarch64/syscall.rs` (the ring-3 door, 113 hits) and the native `SYS_PATH_*`/`spawn_path` bodies beyond the
  PATHAUTH review.
- Which arroyo lanes build `login` and type file verbs on the wire (condition 1 asks for that list).
- `session_epoch()` on aarch64 builds without `aarch64_el0` (U2).
- Whether Quarry's `collect_cached` cache survives a logout (V2 kept as designed; it is small either way).
- The login-ok hook ordering against `is_open()` (condition 3 asks for it).
- `drivers/xhci/ptp.rs` `shutter`/`view` destinations.
- Performance of per-chunk `read_as` (R10; the design already owes it).
