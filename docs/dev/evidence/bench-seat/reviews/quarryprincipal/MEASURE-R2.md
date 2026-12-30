MEASURE: FAIL

Measure of `scratch/quarryprincipal/DESIGN-R2.md` (GLASSAUTH round 2) against MEASURE-R1, read at `d4f299e9a` by
sha only. No build, no QEMU, no repo write. Paths are `unaos/crates/kernel/src/<path>:<line>` at `d4f299e9a`.

Verdict in one paragraph. Round 2 takes R1 whole, and four of R1's five FAIL points are closed or nearly closed.
It still fails, on new parts:
- **The serial-wire flag fails open.** It compares against `sync::here_tid()`, which answers `0` until the lock
  registry is armed and in every untracked context. The "nobody" value of the static is also `0`, so every
  untracked caller reads as the wire, which is the kernel. `here_tid` also exists only on x86_64.
- **A glass line can run as the kernel.** The design sets the flag per *task*, but the `shell-job` task drains the
  queue it shares with the glass shell window.
- **The flag covers only one door.** Only the x86 `wc` headless door ever sets it, so the lanes it was meant to keep
  (headless non-`wc` x86, all aarch64) still change principal. The design says they change nothing.
- **The hardened gate conflicts with its own design.** Its bare `type_of`/`opener_for` tokens hit every
  `a.type_of(..)`/`a.opener_for(..)` method call. It is still evaded by brace imports and by `use crate::fs::unafs;`.
- **O5 tells the person to do something that does not exist.** Its sentence says "Ask the administrator to rename
  it", and there is no rename. O5 is not needed once the bare name is gone.
- **The `made` path set can delete a later user's file** at the same path, and it is more machinery than needed.
- **The wire ruling is recorded in `docs/dev/RULINGS.md`.** That file holds only the owner's verbatim words
  (coordinator's correction).

Each fix is small. C1 (the live escalation) is right and can land alone once the no-`login` case keeps the kernel.

---

## 1. R1's five FAIL points

| R1 point | Round 2 | Closed? |
|---|---|---|
| 1. V37 changes `vplay::read_all` (guarded `player.rs` calls it 11×) | `read_all(path)` kept (K12), `read_all_as(&Actor, p)` added, `start` signature unchanged (V37, §1.5) | **Closed.** All eleven calls are in `mod nle_fx` fixtures (`video/player.rs:1560`–`:2270`). Note: the gate will charge `player.rs`'s `KERNEL_PRINCIPAL` (`:192`, `:841`, `:1338`, `:2030`), `type_of` (`:967`) and `read_all` lines to allow-list entries. Adding those entries does not edit the guarded file. |
| 2. Shell "no one is logged in" false under the lock | Two sentences by reason (§5) | **Closed.** |
| 3. Wire and headless lanes change principal | Seat ruling: wire = kernel; per-line `wire` flag | **Not closed** (§2): the flag fails open, leaks to glass lines, and exists on one door of one arch. |
| 4. Gate evadable | `use` lines scanned, comments stripped, more tokens, per-token entries, `--seed` | **Mostly closed; new defects** (§6). |
| 5. Export partial file after logout | `made` set; unlink exemption; next-login toast | **Closed for the person; opens a cross-user delete** (§5). |

## 2. (a) The wire flag

How a byte reaches the shell at `d4f299e9a`:
- **x86 `wc`, no shell window:** door bytes (`ftdirx::claim_origin` sets `DOOR_KEY`, `serialdoor.rs:50`–`:56`) go to
  `serialdoor::key` (`main.rs:6827`). It has its own `HEAD` console (`serialdoor.rs:38`, `:157`–`:184`). Keyboard
  bytes never reach it.
- **x86 `wc` with a shell window open:** door bytes go into the shell window's console, beside the keyboard's
  (`serialdoor::to_window`, DOORSPLIT, `:62`–`:75`; `main.rs:6821`–`:6822`). They are submitted by `main.rs:2758` or
  dispatched at `main.rs:2766`.
- **x86 without `wc`, and all of aarch64:** wire bytes and keyboard bytes reach the same backdrop console through
  `serial_to_shell` / `handle_key` (`main.rs:5123`–`:5124`, `:6828`). `serialdoor`'s module is compiled only for
  x86 `wc` (`serialdoor.rs:22`–`:26`; the aarch64 stub `:312` is empty).

So `submit_wire` at `serialdoor.rs:176` marks only the first case. The claim in §4, "every lane and the bench drive
the wire, so they keep the kernel principal and change nothing", is false:
- for every headless non-`wc` x86 `login` lane (the root session runs there for the whole boot, so the wire acts as
  `anon`);
- for the Pi and Orin benches (aarch64: wire lines act as the glass person, or are refused at the screen);
- for x86 with a shell window open.

**Can a glass line run while the static names its task?**

1. **Yes, on the `shell-job` task.** `job` drains the queue in a loop (`shelltask.rs:248`–`:280`) and pops every
   routed or glass entry in turn. The queue is shared by `submit` from the window console (`main.rs:2758`) and from
   the headless door (`serialdoor.rs:176`). Sequence: a wire line starts a job; the person opens a shell window and
   types a routed line; `submit` queues it behind (`shelltask.rs:192`); the same task pops and runs it. §4 sets
   `WIRE_TID` "at the top and bottom of the routed-line task body". If that means the task body, the glass line runs
   as the kernel. The flag must be set and cleared **per entry, inside the loop, from `e.wire`**.
2. **Fail-open through `0`.** `sync::here_tid()` (`sync.rs:333`–`:335`) returns `0` when the registry is not armed
   (`ON`, `:262`, `:304`–`:306`), when GS is not a kernel per-CPU block (`:307`–`:311`), and when the scheduler has no
   current task (`:316`, `unwrap_or(0)`). `WIRE_TID` at rest is `0`. So `WIRE_TID == here_tid()` is true for every
   untracked caller whenever no wire line runs: the kernel, silently. It must use a sentinel (`u64::MAX` = none) and
   never treat `0` as a task.
3. **x86-only.** `here_tid` is exported only under `#[cfg(target_arch = "x86_64")]` (`sync.rs:194`–`:195`).
   `glass_principal`'s caller is shared code, so on aarch64 it does not compile.
4. **Render-task nesting.** The render-bound wire dispatch (`serialdoor.rs:179`–`:181`, `shelltask.rs:345`) runs on the
   render task. Any glass latch drained on that task during the dispatch would read as the wire. Examples: the Quarry,
   fileview, player and textedit services (`video/quarry/live.rs:3120`–`:3135`), or a verb that pumps input (`main.rs`
   notes at `:2759`–`:2763`). I did not trace whether a render-bound verb reaches a latch drain. The design's shape makes
   it possible, and it is closed by not asking the wire question there at all (condition 2).

**A wire line whose work finishes later on another task.**
- `play` (O2) and `export` (V39) are correct only if the shell front door makes the `Actor` and hands it down. The
  design says `export::start` takes `&Actor`; it must say the same for `hda_play::shell_verb` (O2 says it "makes
  `Actor::person()`"; on the wire's task that is right, on a spawned task it is not).
- Latched requests the wire posts (`textedit::request_open`, `player::request_open`, a pref change → `apply_wall`)
  drain on the render task as the glass person, or are refused at the screen. That is the safe direction: say it, do
  not fix it.

**Nested `submit`.** A verb that submits further lines (the DOCKPIN `run <path>` seam, `video/dock.rs:3572`–`:3578`) is
drained by the render body as a glass line. That is not wire. Safe.

**Can a ring-3 program or a person at the glass cause a wire line?**
- Ring 3: no. Lines reach `serialdoor::key` only through `take_door()`, which only a UART/FTDI byte sets.
- Person at the glass: not through `submit_wire` (the `HEAD` console takes door bytes only). But yes through point 1,
  the shared job loop. And if anyone later "fixes" the bench by tagging door lines held in the shell window
  (DOORSPLIT `LINE_AT == 1`), the glass keyboard types into that same `current_input` (`to_window` answers `true`
  for keyboard keys while a window exists, `:74`–`:75`). A person could then finish a wire line with their own
  text. Door lines typed into a glass window must never be tagged wire.

**The smaller shape.** Only the shell's front doors (`vfs_read_target`, `vfs_read_open`, `vfs_write_open`) and the
shell verbs that make handles (`hda_play::shell_verb`, `export`) ever need the wire answer. The glass (Quarry, the
viewers, latches) never does. So:
- `Actor::person()` (glass) never consults the wire;
- `Actor::for_line()` (the shell) = kernel when the current line is a wire line, else `person()`;
- "the current line is a wire line" = a per-entry flag set and cleared around each wire dispatch, keyed by
  `arch::sched::current_task_id` with a `NONE` sentinel, on both arches;
- **plus one arm:** a build where the screen is not built (not x86 `wc` and not aarch64 `desktop_firmware`) → the
  kernel. It has no glass login, the root session is permanent, and its only console is the machine's. This is what
  keeps the headless lanes. The design's flag cannot, because their bytes never pass `serialdoor`.
- On screen-built images (all metal), a wire line typed into a glass console acts as the glass person. State that as
  the ruling's scope.

## 3. (b) Commit 1 standalone

C1 = `reserved_name` in `name_ok` (O4), refusing an existing reserved-name account at login (O5), and `ops.rs:917`
passes `session_principal()` (V11).

- **It closes the escalation alone.** The only bare-name principal handed to the authority is `video/quarry/ops.rs:916`–
  `:917`. I searched every `session_name(` and `whoami(` use and every `"user:"` construction:
  - `fs/pathauth.rs:558`, `fs/users.rs:874`, `:3749`, `arch/x86_64/syscall.rs:29891` and `arch/aarch64/syscall.rs:25150`
    all build `user:<name>#<uid>`.
  - `fs/trash.rs:199` passes the bare name only into the informational `trash_by` attribute (`trash_core` lib `:282`).
  - The others use the name for home paths or display only.
- **One more uid-less principal, not an escalation:** `fs/apptrust.rs:199` `copy_principal` builds `user:<name>`
  without the uid and writes `/apps` as it. Authority is by role (`rootacl::admin_principal`, `fs/rootacl.rs:42`–`:46`,
  which ignores the uid). Under a system tree the create inherits `system`, not the principal (`fs/vfs.rs:1967`).
  Change it to `session_principal()` in C1 for tidiness (one line); it is not required to close the hole.
- **On its own base it regresses two cases:**
  - Without `login`, `session_principal()` is always `None` (`fs/pathauth.rs:552`–`:561`). "None → refuse" then
    refuses every attribute edit in the no-login dev build, where today it is the kernel. C1 must keep `P` when
    `login` is not built.
  - On aarch64 `login` builds without `aarch64_el0`, `session_principal()` is `None` while a user is logged in. The
    sentence "no one is logged in" is then false. Make `session_principal()` arch-neutral from
    `users::whoami` + `id_of` (the `home_principal` shape, `fs/users.rs:3747`–`:3749`), or word that case differently.
- **O5 (refuse an existing reserved-name account at login) should be cut.**
  - Once no code builds a principal from a bare name, an account named `kernel` acts as `user:kernel#<uid>`. That
    matches nothing it should not: `owner_write` compares whole principals (`pathauth_core/src/lib.rs:422`), and
    `admin_principal` asks the user row's role.
  - Refusing that account locks a person out of their files, and the sentence's remedy is false: there is no rename
    (no `rename_user` or equivalent anywhere in the kernel at `d4f299e9a`).
  - Cutting it also removes U3 (the raw-row fixture) and the `reserved-login` leg.
- **On the order, if O5 is kept anyway:** refusing *after* the password verifies is the right order.
  - `verify` (`fs/users.rs:837`–`:856`) runs the same work for absent, unset and wrong-password rows and answers one bit,
    so a wrong password learns nothing.
  - A correct-password holder learns only a reason about their own account.
  - The login window already lists every user name, so existence is not a secret.
  - The refusal must sit in `users::login` after `verify` and before `arch_session_login` (`:865`–`:871`), the one road
    for all four callers (`video/login.rs:2020`, `:2287`, `:2295`, `:2306`). The glass arm at `video/login.rs:1270`–`:1283`
    must not say "Could not open the session" for it.

## 4. (c) Ask-then-helper: can the two disagree about the object?

The ask resolves the path as `who` through the mount table, and the helper resolves the same string again at
kernel. Ways they can name different objects:

1. **A swap between the two resolutions (R1).** It needs write access at the name. That bound holds for
   *metadata* methods: `type_of`, `opener_for`, `info_rows`, `view_of`, `sight`, `launch_gate` (lexical on the path's
   volume), `type_name`, `registrants`, `foreign_rows`, `is_trash`.
2. **Content and writes break R1's own promise ("never content").**
   - `read_version` (`fs/unafs.rs:3901`–`:3903`: whole old contents, no principal)
   - `copy_to_apps` (`fs/apptrust.rs:209`–`:235`: reads the whole source at kernel and writes it into `/apps`, which
     everyone reads)
   - `restore_version` (`fs/unafs.rs:3909`: a write)
   - `carry_attrs`/`stamp_type`/`refresh_facts`/`save_view` (kernel attribute writes after a `may_write` ask;
     `carry_in` copies `una:preferred`, a per-file opener, `fs/filetype.rs:201`–`:216`)

   For these, a swap moves content or a write to another object. The repo's own standard is one resolution
   (PATHAUTH3, `arch/x86_64/syscall.rs:30786`–`:30790`), and `unafs::read_authz(fs, live_id, principal)`
   (`fs/unafs.rs:1402`) already checks an inode id in the same hold. So:
   - `read_version`/`versions`/`restore_version`: resolve the id once inside one `with_unafs*` hold, ask `read_authz`
     (or the write authz) on that id, then act on it. That means three small tail-appended `*_as` functions in
     `fs/unafs.rs`.
   - `copy_to_apps`: read the source bytes with `a.read` (as the administrator) and hand the bytes to the `/apps` writer.
   - Attribute writes: `carry_attrs` and `stamp_type` write as `who` (the person may set `una:type`/`una:preferred`;
     `edit_in` already does) through the `MountTable` verb, not the kernel helper. `refresh_facts`/`save_view` stay
     kernel bookkeeping (R4 class).
3. **Namespace mismatch.** The version helpers take a *native volume path*, not a mount-table path. Quarry converts
   through `native_path` (`video/quarry/ops.rs:1179`–`:1187`), and `versions_on` resolves on THE native mount
   (`fs/unafs.rs:3872`–`:3873`). An `Actor::versions(p)` that asks on the mount-table path and passes the same string
   to the helper reads the wrong path on any non-`/` mount. The method must take the mount-table path, ask on it, and
   derive the native path from the same `resolve`.
4. **Binding.** `open_read` honours `volbind` and the helper at kernel does not. The ask refuses first, so this fails
   closed. Fine.

## 5. (d) "After logout, refuse everything but deleting a file it created"

As designed, `made: Vec<String>` is a set of path strings filled by `create` and `put_file*` (§2). It knows the
*path*, not the object:
- **A later file at that path can be deleted.** The partial lives wherever the person exported (any folder they could
  write: their home, `/var/tmp`, a folder shared by `grants:`). Sequence: B, who has grants on the shared folder,
  removes A's partial and saves `out.mp4` there. A's job, past A's logout, takes a refused write, then `abandon` →
  `unlink("…/out.mp4")`, exempt from the epoch and asked as A's stale principal. If A's grant allows it, B's file is
  gone.
- `put_file` onto an existing path records it too, so an export that replaced the person's own file deletes that file
  at abandon. It was already truncated; say so.

Smaller and right: **end the jobs at logout, before the epoch moves**, the way logout already ends the session's
Linux programs (`fs/users.rs:1006`, `end_for`). `users::logout` asks export and the sliced capture to abandon, and
waits for that, bounded, while the person's handle is still valid. No exemption, no `made`, and no path to confuse.
If a bounded wait is not acceptable, record the created object's identity (`Stat.id` from the create) and unlink
only when `stat(p).id` still matches. Where `id` is `None` (FAT, exFAT), keep the file and say so in the next-login
notice.

## 6. (e) The hardened gate

Defects in the gate as specified (§6):

1. **Self-conflict.** "`type_of`, `opener_for` (bare or qualified)" matches every `a.type_of(..)` and `a.opener_for(..)`
   that V7, V12, V21, V22, V31, V32 and V48 introduce. Either every glass site needs an entry, which defeats the gate,
   or the token excludes method calls. The token must be `(^|[^.\w])(type_of|opener_for)\s*\(` plus the qualified
   forms, and it must not match `type_of_in`.
2. **Brace and glob imports.** `use crate::fs::fat::{mount_source};` does not contain `fat::mount`.
   `use crate::fs::attrsys::{do_stat};` does not contain `attrsys::do_`. `use crate::fs::attrsys::*;` contains neither.
   Tokens must be bare identifiers with word boundaries (`mount_source`, `mount_program_source`, `do_stat|do_get|do_set|
   do_list|do_query`, `with_unafs\w*`, `versions`/`read_version`/`restore_version`/`snapshot_read` when qualified by
   `unafs::`), and a glob `use crate::(fs|shell)::…::*` in scope is itself a hit.
3. **`use crate::fs::unafs;` then `unafs::read_version(p)`** misses `fs::unafs::(…)`. Drop the `fs::` prefix.
4. **Another name for `"kernel"`.** `crate::audio::KERNEL_RECORDER` is `"kernel"` (`audio/mod.rs:241`). Any principal
   string can also be spelled with `concat!`. The `"kernel"` literal token cannot be complete. State it as a residual
   beside the `fs/`-wrapper one: the principal-taking entry points (`attrsys::do_*`, `MountTable::*_as`,
   `snapshot_read`, `edit_in`) take a bare `&str`. Add `KERNEL_RECORDER` as a token.
5. **Function names are not unique in a file.** `player.rs` has `fixture` in `mod hw` and in `mod vid`
   (`:835`, `:1134`); `selftest` repeats across files. An entry `path|fn|token` admits every same-named fn in that
   file, and any number of hits. Add a count column (`path|fn|token|count|reason`; red when the count differs).

Sound: scanning `use` lines; stripping trailing comments; red on stale entries; the plant leg (it does go red at
`<module>` for the `use` hit and at `p`); `--seed` with reasons written by hand; scope adds `drivers/hda_play.rs`.

## 7. Other findings in round 2

- **RULINGS.md** (§4, §10 step 9): the seat's wire decision must not go there. `docs/dev/RULINGS.md` holds only the
  owner's verbatim rulings. Record it in the commit message, the SECURITY.md row and the QUEUE row
  SERIALWIREPRINCIPAL.
- §5's O5 sentence ("Ask the administrator to rename it") names an action that does not exist. Cut with O5 (§3).
- §3.1 V45 (re-arm the login load under the screen) and V47/V48: fine.
- §8 R1's sentence "Never content as a person's read" is true only after §4 item 2 is done.

## 8. CUT

1. **O5** (reserved-name login refusal), its sentence, U3, and the `reserved-login` leg (§3).
2. **`made`** and the post-logout unlink exemption: logout ends the person's jobs first (§5).
3. **The wire flag on the `shelltask` job body and the render-bound branch for glass code:** only the shell's front
   doors ask the wire question (§2).

## CONDITIONS (build from these)

1. **No RULINGS.md entry.** The seat's serial-wire decision goes in the C2 commit message, a SECURITY.md row
   (SERIALWIREPRINCIPAL, R12) and the QUEUE row SERIALWIREPRINCIPAL. Never in `docs/dev/RULINGS.md`, which holds
   only the owner's verbatim words. Remove "RULINGS.md: the seat's wire ruling" from §10 step 9 and from §4.
2. **Two constructors.**
   - `Actor::person()` (every glass road: Quarry, viewers, latches, the open router, the wallpaper) never consults
     the wire.
   - `Actor::for_line()` (only the shell's three front doors, `vfs_gate_ok`, and the shell verbs that make a handle:
     `hda_play::shell_verb`, `export::shell_verb`) answers the kernel when the current line is a wire line, else
     `person()`.
   - `glass_principal` loses its `on_wire` input. The wire test lives in `for_line`.
3. **Per-line wire mark, fail-closed.**
   - `WIRE_TID: AtomicU64` with `NONE = u64::MAX`.
   - The current id comes from `arch::sched::current_task_id(cpu)` on both arches (not `sync::here_tid`, which is
     x86-only and answers `0` when untracked).
   - An unknown task id is never the wire.
   - Set and cleared around `serialdoor.rs:180`, around `shelltask.rs:345` when `e.wire`, and **per entry inside
     `job`'s loop** (`shelltask.rs:248`–`:280`) from `Entry.wire`. Never once per task body.
   - Host-test the comparison (sentinel, `0`, match, mismatch).
4. **Never tag a line typed into a glass console as wire.** That covers DOORSPLIT window-held lines
   (`serialdoor.rs:62`–`:75`) and every non-`wc`/aarch64 console. State it in SECURITY.md: on screen-built images a
   wire line typed into the glass shell window acts as the glass person.
5. **One more rule arm, before the screen arm:** a build where the screen is not built (not x86 `wc`, not aarch64
   `desktop_firmware`) → the kernel. This, not the wire flag, keeps the headless `login` lanes unchanged. Add it to
   `glass_principal` and its host tests.
6. **Correct §4's effect sentence** to: the headless x86 `wc` door and screen-less builds act as the kernel; on
   metal, wire lines in a glass console act as the person; at the login or lock screen, the headless door works and
   any glass console is refused.
7. **Handles cross tasks only as handles.** The front door makes the `Actor` and passes it to `export::start` and to
   the `hda_play` stream. No spawned task calls `person()` or `for_line()` for a line's work. Wire-posted latches
   (textedit, player, prefs) drain as the glass person: say so.
8. **C1 keeps the kernel without `login`.** At `ops.rs:917`:
   - not `login` → `P`;
   - `login` → `session_principal()`, or refuse.
   Make `session_principal()` arch-neutral from `users::whoami` + `users::id_of` (the `fs/users.rs:3747`–`:3749` shape),
   so that aarch64 builds without `aarch64_el0` do not say "no one is logged in" to a logged-in user. Fold
   `fs/apptrust.rs:199` onto `session_principal()` in the same commit.
9. **Cut O5** and its sentence, U3 and the `reserved-login` leg. Keep O4 (`name_ok` refuses `kernel`, `anon`, `machine`,
   `system`, `scratch` for new names; host tests) and the `reserved-create` and `attr-edit-name` legs.
10. **Content and writes in one resolution.**
    - `Actor::versions`/`read_version`/`restore_version` call new tail-appended `fs/unafs.rs` functions that resolve the
      id once in one hold and ask `read_authz` (or the write authz) on that id as `who`.
    - These methods take the mount-table path and derive the native path from the same `resolve` (the
      `native_path` shape, `ops.rs:1179`).
    - `Actor::copy_to_apps` reads the source with `self.read` (as `who`) and hands the bytes to the `/apps` writer.
    - `carry_attrs` and `stamp_type` write as `who` through the `MountTable` verb.
    - R1 then covers metadata only, and §8's "never content" holds.
11. **Logout ends jobs before the epoch moves.** `users::logout` asks the export job and the sliced Print Screen job
    to abandon and waits for that, bounded (`end_for`'s pattern), before the epoch bump. Remove `made` and the
    unlink exemption. Keep the next-login toast. If the wait times out, the job's next verb is refused, the file is
    kept, and the toast says **"An export was stopped when you logged out; the unfinished file was kept."** Witness
    `ended-export` checks both words.
12. **Gate tokens:**
    - bare identifiers with word boundaries;
    - `type_of`/`opener_for` match only as free calls (`(^|[^.\w])name\s*\(`) or qualified, never `.name(` and never
      `name_in`;
    - `mount_source`, `mount_program_source`, `mount_bound_handle`, `nsgen_mock_table`;
    - `do_(stat|get|set|list|query)`;
    - `with_unafs\w*`, `unafs::(versions|read_version|restore_version|snapshot_read)` without the `fs::` prefix;
    - `KERNEL_PRINCIPAL`, `KERNEL_RECORDER`, `"kernel"`;
    - a glob `use crate::(fs|shell)…::*` in scope is a hit.
13. **Allow-list lines** are `<path>|<fn>|<token>|<count>|<reason>`. Red when a (path, fn, token) hit count differs
    from its entry.
14. **State the gate's residuals in its header:** an `fs/` function that takes a path and reads inside, a macro
    defined outside scope, and a principal spelled at run time are not seen. Review is the guard.
15. **Witness additions:**
    - `wire-job-mix`: a wire line holds the shell job; a glass-window line is queued behind it; the glass line's
      `Actor` must not be the kernel.
    - `wire-untracked`: `for_line()` called with the mark at rest and from a context with no task id answers the
      person, not the kernel.
    - Both go into `tests glassauth`, which runs on its own task as designed.
