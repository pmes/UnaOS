# READSIDE3 (LEDGER SR10256) — the accounts seat as ONE pure, enumerated machine

Branch exec-readside @ adc1840c1, worktree /home/pmes/src/github.com/pmes/exec/readside. Reviews: fold/NOTES.txt
"READSIDE REVIEW", "READSIDE SECOND REVIEW", readside-review3.md (findings 1-6 + the read-only seats + the screens with no
action + the Global non-FAT fail-open). Every line number below is measured at adc1840c1.

## ALIGN

**The ONE core.** `unaos/libs/fs/wholefile_core/src/seat.rs` (new module of the existing no_std, zero-dep, host-tested
crate that already holds `presence`; the kernel and ring 3 already link it). It holds the WHOLE boot decision:

```
Seat::new() -> Seat                                   // the state
Seat::step(&mut self, p: &Pass) -> Out                // one pass: the answers asked this pass + the clock
```

`presence` stays the ONE absence test (`presence(Answer)`), and `settle` / `words` / `may_publish_no_store` /
`may_open_first_user` stay its helpers; `step` is their only caller in the kernel after the change (the kernel's own
calls of them are removed). `Deferred` is not used by `step` (it counts tries; `step` paces on time alone so that a
skipped identical pass cannot change the answer — needed for the trace replay); `seat.rs` has its own `Pace` with the
SAME budget (BUSY_BUDGET.ms = 2000) and cadence (1000 ms).

**The kernel feeder** (fs/users.rs, `service` and a new tail fn `seat_feed`): each pass it (1) gathers a `Pass` — every
probe the last `Out.asks` asked for, asked AFRESH (a probe not asked is `Probe::NotAsked`; a probe that cannot be asked
in this build is the answer that is true for the build: no driver = `NoDevice`), (2) calls `SEAT.lock().step(&pass)`,
(3) prints the trace line (witness builds), (4) does what `Out` says. Kernel lines that remain, and why each is device or
paint only:

| kernel line (after) | why it is not a decision |
|---|---|
| `seat_feed`: `store_ready()` inputs (`block::info`, `sdhc_info`, `ahci_disk_count`, `nvme_info`) | device registry reads |
| `seat_feed`: per rung `fat::mount_source(src)` -> `fat::answer_of`; `read_root_file(USERS.DAT / USERS.NEW)` -> `parse_image` -> `File::{Absent, Users(n), Bad(a)}`; `fs.write_veto().is_none()` | device I/O + the one classifier (`answer_of`, written once) |
| `seat_feed`: `shell::vfs_mount_table()` (the bind), `bootdisk::root_seen()` (CACHE / NATIVE_PROBE / PENDING / LAST_WALK_BUSY / ROOT_PASS as data, no `settle` call) | device survey + reading what it found |
| `seat_feed`: readers `ahciroot::reader_answer()` / `unafs::nvme_reader_answer()` — re-ask the grant (`ensure_root_grant` / `ensure_nvme_root_grant`) and, with a grant live and nothing bound there, attempt the bind (`bind_root_on`) THIS pass, then report the bind's own answer | device I/O; finding 2 (no frozen answer) |
| `seat_feed`: key probe `unafs::keyboot_cands()` -> `[KeyCand]` per candidate (locate + slot read); the fold over candidates is `seat::key_of` in the core | device I/O; finding 5's fold moves to the core |
| `seat_feed`: native leaf `sysleaf::read(USERS.DAT / USERS.NEW)` -> `parse_image` -> `File`; `with_unafs_read(|fs| fs.read_only())` | device I/O |
| `seat_act(out)`: adopt the image `out.adopt` names into `TABLE` (bytes kept from this pass), `SEAT` store, `store_pin_at(rung)`, `flush_unafs` iff `out.migrate`, `stage_resolve`, `stage_no_store`, `open_unlock` / `open_unreadable` / `close_unreadable`, `bootstep::open/close`, the wire lines | doing what `Out` says; paint |
| video/login.rs `unreadable_paint`: paints `seat::screen_text(why)` (title, cause lines, action lines) | paint |

Removed as deciders (each becomes a feeder or goes): `try_load`'s branching, `store_or_seat`, `no_fat_store_seat`,
`seat_pass`'s settle match, `seat_can_save`, `seat_writable`, `acct_on_unread`'s phase match, `acct_mount_err`,
`acct_cause_of`, `no_store_allowed`, `accounts_now`, `fat_store_note/answer`, `MOUNT_REFUSALS` + `MOUNT_REFUSAL_BOUND`
(4096), `desktop_allowed`'s 30 s no-store publish (it now only answers `boot::desktop()` after a published stage),
`stage_wait_pending` as a publisher gate, `keyboot_hold`'s probe match and `KB_PROBE_PACE`, `bootdisk::root_settle`'s
`settle` call and its `Binding` rewrite, `ahciroot::absence_answer`'s Failed fallback, `unafs::nvme_root_answer`'s
"0 -> Busy".

## 1. Inventory at adc1840c1 (state, inputs, outputs, transitions)

State (each a piece of the machine today):
- users.rs:4196 `ACCT_STATE` 0 nothing / 1 waiting / 2 unreadable / 3 known; set at :1299 (Wait 0->1), :4288 (Waiting
  0->1), :4293 (->2), :4270 (->3). Never 1->0 (review3 finding 1).
- users.rs:4194 `ACCT: Deferred` (BUSY_BUDGET 2000 ms / 1000 tries, cadence 1000 ms); `acct_due` :4258.
- users.rs:1325 `MOUNT_REFUSALS`, :1328 `MOUNT_REFUSAL_BOUND = 4096` (pass count, not time).
- users.rs:3004 `STAGE_WAIT_MS = 30_000`; `desktop_allowed` :3033 publishes `no-store` at the wall through
  `no_store_allowed` :4462; `stage_wait_pending` :4139 / `KB_HOLD_END` :4100 re-arm it after a key hold.
- users.rs:3577-3579 `SEAT` unknown / fat / unafs; `seat_with` :3607, `seat_apply` :3622 (native image wins; absent ->
  migrate FAT rows once via `flush_unafs`; zero rows -> fresh).
- users.rs `TABLE.loaded` (FAT copy latched at :597); `STAGE` :3000 (255 unresolved, 0 installer, 1 desktop, 2
  unreadable); `SERVICED` latch; `BOOT2`, `CREATE_PENDING`, `BOOT2_PENDING`, `ACCT_UNREAD_PENDING`.
- users.rs:2757 `STORE_PIN` / `STORE_PIN_FP` (STOREMOVE: first load pins the LADDER rung, ladder = registry presence:
  Global > Sdhc > Ahci > Nvme, `store_via_from` :2768); `store_mount` :2778 maps a different volume on the pin to NoDisk.
- users.rs `ACCT_CAUSE` :4390, `SEAT_WHY` :4392, `FAT_STORE` :4447.
- users.rs `KB_HOLD` 0/PASS/HELD/OPENED, `KB_HOLD_T0`, `KB_PROBE_PACE` (Deferred), `KB_UNDECIDED_SAID`.
- bootdisk.rs:532 `CACHE` (a walk that found a root), :540 `PENDING` (a walk at a fingerprint that found none), :3185
  `NATIVE_PROBE` (Answer, Other), :3187 `LAST_WALK_BUSY`, :2788 `ROOT_PASS` 0/1 bound/2 none at 30 s
  (`ROOT_PASS_SETTLE_MS` :2809, measured from the first call :2825).
- unafs.rs `NVME_ROOT_NONE`, :6490 `NVME_ANSWER` (0 = nothing -> read as Busy, :6483), `BIND_SEEN` / `BIND_STOPPED`
  (reset per bind; the bind runs only via `unafs_state` for a FOUND root, bootdisk.rs:1436), `KB_HANDLE`, `KB_KEYED`.
- ahciroot.rs `ROOT_NONE`, `root_port()`, `ahci::DECLINED`.

Inputs (each probe, its possible answers):
- disks registered: `block::info()`, `sdhc_info()`, `ahci_disk_count()`, `nvme_info()` (`store_ready_from` :2686).
- the key probe `keyboot_probe` unafs.rs:3520 over `keyboot_candidates` :3489 -> Keyed(h) / Unkeyed(h) / NoRoot /
  Undecided(Answer); returns Undecided at the FIRST candidate that fails (finding 5); `root_unlocked` :3796.
- the FAT store mount on ONE rung (`store_mount`) -> FatError -> `fat::answer_of` (NoDevice, NoVolume, Busy, Failed,
  Damaged, Foreign); the file `read_root_file` + `parse_image` -> absent / rows / refusal.
- the root: `bind` (via `vfs_mount_table`) -> CACHE / PENDING -> RootSeen Bound{probe, other} / NoneCurrent / Unknown;
  walk busy; ROOT_PASS verdict (aarch64: always true).
- the readers: `ahciroot::absence_answer` :257 (Failed fallback for a refused hold, finding 3b), `nvme_root_answer`
  :6466 (0 -> Busy, finding 3c; NVME_ANSWER set once by `ensure_nvme_root_grant`, never re-asked with no root found,
  finding 2), `granted_answer` reads BIND_SEEN (frozen when no root is found, finding 2).
- the native seat: `sysleaf::read` :74 -> Kernel(img) / Foreign / Error(word) / Absent; `seat_writable` :4473 says a
  native seat can always save (finding 4: a newer-ROCOMPAT volume mounts read-only, libs/fs/unafs/src/fs.rs:1028).
- time: `arch::ms()` (Deferred, 30 s walls, root pass).
- writability: `fs.write_veto()` (any `store_mount` error -> "cannot save", finding 3a).

Outputs: bootstep "store-wait" / "root-wait" (splash words), the unlock form (`open_unlock`), `BootStage::Unreadable` +
`open_unreadable` with `ACCT_CAUSE`, `stage_resolve` -> login screen (boot2) / first-user form (Installer) /
`stage_no_store` -> Desktop; writes: `seat_apply`'s migration `flush_unafs`, `flush` (only after `acct_known`).

Transitions today (the spread machine): service :1263 -> store_ready :1275 -> keyboot_hold :1275/:3899 -> acct_due
:1281 -> try_load :559 -> store_or_seat :4487 (NoVolume -> settle -> Desktop path via MOUNT_REFUSAL bound :1301) ->
read file -> seat_pass :4223 (settle :4229) -> seat_read/seat_apply -> seat_can_save :4529 -> Ok -> stage_resolve
:3092; Err(Wait) :1299; Err(Read) -> acct_on_unread :4282; Err(NoVolume) -> bound -> stage_no_store; parallel:
desktop_allowed :3033 (30 s wall). pure part: presence.rs settle :317, may_publish_no_store :427, may_open_first_user
:433, words :350.

## 2. The machine (seat.rs)

```
pub enum Probe<T> { NotAsked, Got(T) }          // NotAsked: the feeder did not ask (pacing, or it could not ask now)
pub enum File { Absent, Users(u8 /*row count, saturating*/), Bad(Answer) }   // Bad: Busy | Failed | Damaged | Other
pub enum RungKind { Removable, InternalBoot }   // Global / Sdhc = Removable; Ahci / Nvme FAT = an internal disk's ESP (R99)
pub struct Rung { pub mount: Answer, pub file: File, pub writable: bool, pub kind: RungKind }  // file/writable read only when mount = Read
pub enum KeyCand { Absent, Keyed, Unkeyed, Undecided(Answer) }  // one key-probe candidate, in the bind's order
pub struct Native { pub bound: bool, pub leaf: File, pub writable: bool }      // leaf read only when bound
pub struct Pass {
    pub now: u64,
    pub disks: bool,                       // any registry holds a disk
    pub key: Probe<Key>,                   // Key = Cands(&[KeyCand]) folded by key_of, or Unlocked (root bound with its key)
    pub store: Probe<Store>,               // asked together (one "accounts ask"): every field fresh this pass
}
pub struct Store {
    pub walk_busy: bool, pub root: RootSeen, pub root_pass: bool,
    pub root_rung: Option<u8>,             // the rung the FOUND root's FAT volume is on (Bound only)
    pub readers: [Probe<Answer>; 2],       // AHCI root, NVMe root; NotAsked = could not be asked this pass
    pub rungs: [Rung; 4],                  // Global, Sdhc, Ahci, Nvme; not registered: mount = NoDevice
    pub native: Native,
}
pub enum Screen { Splash(Wait), Unlock, Unreadable(Why), Login, FirstUser, Desktop }
pub enum Wait { Disk, SystemDisk, Accounts }      // the splash's words; publishes nothing
pub enum Adopt { None, Rung(u8), Native }          // which image the kernel adopts into TABLE on Login / FirstUser
pub struct Out { pub screen: Screen, pub adopt: Adopt, pub migrate: bool, pub may_write: bool,
                 pub asks: Asks { key: bool, store: bool } }
```

State: `last: u64` (the previous `now`; every clock is an AGE advanced by `now - last`, saturating at the largest wall
it is compared to + 1 — so the canonical state is finite), `disk_age: Option<u64>` (since the first pass with a disk; the
root wall), `key: KeyState = Unprobed | Undecided(Pace) | Held | Passed`, `acct: Pace` (fresh / waiting since age /
unreadable with next-ask countdown), `why: Option<Why>`, `done: Option<Screen>` (Login / FirstUser / Desktop: latched,
like `SERVICED` + `STAGE`).

`step` (the order is the boot's order, every arm a property below):
1. Clocks advance; `disk_age` starts at the first `disks`.
2. `done` -> that screen, `asks` none (the kernel stops asking: no probe every second for the whole boot, finding 5).
3. Key gate. `Probe::Got(Cands)` -> `key_of(cands)`: the FIRST candidate that is decided (Keyed / Unkeyed) decides,
   undecided ones before it are skipped and remembered; Keyed anywhere -> Keyed (the unlock form is the safe answer);
   Unkeyed after an undecided -> Undecided (cannot tell which is the root); all Absent -> NoRoot. Keyed -> `Held`
   (Screen::Unlock until `Got(Unlocked)`, then Passed); Unkeyed / NoRoot -> Passed; Undecided(a) -> pace (busy inside
   the budget: Splash(SystemDisk), asked every pass; after it, or a non-busy answer: the boot goes on, asked every 1 s; a
   later Keyed opens the form over whatever is up). Key not asked once accounts are published.
4. No disk: Splash(Disk) until the root wall (30 s from the first pass, counted from step 1's first pass when no disk
   ever came: `disk_age` then starts at the first pass); after the wall with no disk the store is evaluated as all-absent.
5. Accounts ask (`asks.store` = acct pace due). `NotAsked` -> keep the last screen. `Got(s)`:
   a. native bound -> seat Native: leaf `Users(n>0)` -> Login(adopt Native); `Absent` + the root's FAT rung holding
      `Users(n>0)` -> Login(adopt Rung, migrate) ; `Absent` / `Users(0)` with nothing to migrate -> FirstUser iff
      `native.writable`, else Unreadable(NativeReadOnly); `Bad(a)` -> doubt Store(a); the root's FAT rung in doubt
      while the leaf is Absent -> doubt (it may hold rows to migrate).
   b. else `settle(SettleIn{walk_busy, root, pass_verdict: root_pass || wall, readers})` (readers `NotAsked` -> the
      decision is `NoAnswer`: Splash(Accounts), the pace untouched). `Wait` -> Splash(SystemDisk). `Doubt{busy, why}`
      -> pace. `Settled{native:true}` with no native bound -> doubt busy `Binding` (transient: the bind is attempted by
      the feeder this pass). `Settled{native:false}` -> the FAT store:
      - the root FOUND (Bound) on rung i: the store is rung i alone (not the ladder: a stick in another slot is another
        machine's store; fixes the late-stick STOREMOVE residual and the non-FAT Global stick fail-open);
      - no root found (NoneCurrent after the wall): the fold over ALL rungs in precedence: a rung NoDevice / NoVolume
        is skipped (it never hides a later rung: the Global non-FAT fail-open), a rung in doubt (Busy / Failed / Damaged /
        NotStarted / Keyed / Foreign FAT) -> doubt Store(a); among Read rungs: the first holding `Users(n>0)`, else the
        first with a file, else the first writable, else the first; a `Bad` file on any Read rung -> doubt Store(a).
      - chosen rung: `Users(n>0)` -> Login; `Users(0)` / `Absent` -> FirstUser iff writable, else Unreadable(
        `StoreReadOnly` for Removable, `NoSystemVolume` for InternalBoot); `Bad(a)` -> doubt Store(a).
      - no FAT store anywhere -> `may_publish_no_store` (FAT absent everywhere, the pace fresh = nothing waiting, no native
        bound, settled not native) -> Desktop (R77).
   c. Doubt goes through `Pace` (BUSY_BUDGET from the first busy; non-busy -> at once): Waiting -> Splash(Accounts);
      Unreadable -> Screen::Unreadable(why), asked again every 1000 ms. A settled answer RESETS the pace (finding 1's
      class: the waited state always clears) and publishes.
6. `may_write` = `done` is Login / FirstUser (the seat is settled); `migrate` only on the publishing pass of a native seat.

`screen_text(Why) -> Text { title, cause: (l1, l2), action: (a1, a2), keeps_trying }`: one table; `keeps_trying` true only
for transient causes (busy, searching, binding): the screen's "continues by itself" sentence is painted only then.

## 3. Properties (checked on every reachable state)

SAFETY (S1) Desktop only when this pass's inputs say: every rung NoDevice/NoVolume, every reader absent, root not native
and not in doubt, no native bound, no key Keyed/Held, and (the wall has passed or the root pass has its verdict or the root
is Bound with probe absent); (S2) FirstUser only when the seat this pass (computed by an INDEPENDENT oracle in the test)
reads users = 0, is writable, and no input that could hold accounts is in doubt; (S3) Login only over a store read with
users > 0, and never a FAT copy when a native leaf exists (native wins: the FAT copy is older by construction — it was
migrated from); (S4) `may_write` / `migrate` never before a published Login/FirstUser.
LIVENESS (L1) from every reachable state, with the world's final answers fixed (no busy, every late disk arrived, the key
unlocked if the shape unlocks), within N = 40 passes of 1000 ms plus one 30000 ms jump, the screen equals the shape's
EXPECTED screen (an independent table: accounts readable -> Login; none + writable -> FirstUser; no store -> Desktop; keyed
-> Unlock then Login/FirstUser after the unlock; lasting cause -> Unreadable(that why)); (L2) no terminal (Login /
FirstUser / Desktop) from a pass whose deciding input was transient (checked by L1 itself: a terminal is latched, so a
wrong one can never become the expected one).
TRUTH (T1) every Unreadable(why) shown is true for the last asked inputs (`truth(why, store)` in the test, one table:
Store(Busy) -> the chosen store answered Busy; Reader(a) -> a reader answered a; SystemDisk(a) -> Bound probe a; Searching ->
Unknown after the verdict; StoreReadOnly / NoSystemVolume / NativeReadOnly -> that seat is not writable and holds no users;
...); (T2) `screen_text` words table test (busy only for busy, read error only for Failed, ...), (T3) a lasting why has an
action line, a transient why has `keeps_trying`.

## 4. The enumeration and the abstraction of time

Checker in seat.rs `#[cfg(test)]`: BFS over (canonical machine state, world progress) per boot shape. A shape = final
answers for: rungs (each of Global/Sdhc/Ahci/Nvme: none / FAT-with-users / FAT-empty / FAT-no-file / non-FAT / read-only /
unsupported / damaged file), root (found on rung i with native probe absent / Read / Keyed / Foreign / Damaged / Other
policy / two volumes; or never found), readers (AHCI / NVMe: absent / Read(bound) / NotStarted / Foreign / Failed),
native leaf (users / empty / absent / damaged / read-only volume), key (none / keyed / undecided-then-keyed behind a flaky
first candidate), late devices (a bitmask: each live device may arrive at any pass before the wall). Per pass the checker
branches over: dt in {1, 1000, 30000} ms (crosses the 1 s re-ask, the 2 s budget, the 30 s wall; 1 ms = many passes per
second, the not-due path), each live probe answering its final value or Busy (transient), a reader answering NotAsked
(could not be asked), each not-yet-arrived device arriving. Probes the machine did not ask are NotAsked (enforced). The
canonical state drops `last` (every clock is an age, saturating at its wall + 1), so the space is finite; the 4096-refusal
bound is gone (no pass counting remains: stated). Depth bound 14 passes (>= 2 + 30 s jump + budget + cadence + arrivals).
Report: shapes, states, transitions, sequences (paths) explored; a violated property prints the shortest input sequence.
Mutations (test-only `mu` argument of the private `step_mu`, `step` passes 0): M1 the pace not reset on a settled answer;
M2 a NotAsked reader read as Busy; M3 Desktop at the wall without settle (FAT absent alone); M4 Unreadable latched as
terminal; M5 the Sdhc rung dropped from the fold; M6 the store = first rung by registry (the old ladder). Each must fail
with its property and sequence.

## 5. Decisions from the written rules

- R77 + R100: a fresh machine's first boot is the first-user form and nothing else; the desktop boots only after the user
  exists. The no-store Desktop (code + SECURITY "NotFat/NoDisk, R77") is for a machine where NO volume could hold a store.
  A machine whose only possible store CANNOT BE WRITTEN is not that machine: it is a screen that says exactly that and
  what to do (never R77's Desktop: that would run the desktop on a fresh machine with no user, which R77/R86 forbid).
- R99: on a machine with an internal disk, the accounts belong on its UnaFS system volume; its ESP (AHCI / NVMe FAT) is
  sacred and read-only. An NVMe-only machine with a FAT-only ESP therefore cannot hold accounts: screen
  `NoSystemVolume`: "This disk has no UnaOS system volume / to keep accounts on." action "Install UnaOS on it again, or /
  start from the UnaOS stick." A removable boot FAT that this boot may not write (a Pi from USB with no card:
  `default_writable` needs the SD backend; FRGUARD's substitution guard on x86): `StoreReadOnly`: "The disk that holds the
  accounts / cannot be written here." action "Start UnaOS from a disk it can / write to." (Making the Pi's USB boot FAT
  writable is a write-posture change of FRGUARD/R99, not this line: QUEUE.)
- Native read-only (newer ROCOMPAT): `NativeReadOnly` "The system disk opens read-only in / this build." action "Start a
  newer UnaOS to create the / first user." (accounts present: Login works; no write is needed to log in.)
- `NotOpened` gains its action: "Start UnaOS from the internal disk, / or use a newer UnaOS." `Foreign` (system disk,
  reader, store): "... Start UnaOS from that disk, or a / newer UnaOS."
- No disk at all after the 30 s wall: the store is evaluated all-absent -> R77's Desktop (stated; the same 30 s the root
  pass uses to settle "none").
- A disk that arrives AFTER the wall: out of the machine's "settled" (the root pass's own definition, unchanged): stated
  residual, as before.
- Seat safety depends on exec-pathauth closing the path-syscall hole: `sysleaf::read` treats a /system/USERS.DAT not owned
  by the kernel as absent (-> fresh store + first-user form). Stated, not fixed here.

## 6. Kernel fixes (beside the wiring)
F1 (review3 1) gone with ACCT_STATE / MOUNT_REFUSALS (the pace resets; M1 is caught, so the reset is load-bearing). F2 readers asked
afresh (`reader_answer`: re-ask the grant, attempt the bind when granted and unbound, report the bind's answer; NotAsked
when neither can run this pass, never Busy). F3 (a) writability only from a mounted rung (`writable` read only on Read);
the STOREMOVE pin refusal is now a different rung answer: the pinned volume gone is `NoVolume` on that rung + the store
rung re-chosen only before publish (after publish the stage is latched; save-side out of scope); (b) a refused grant hold
-> Busy (the slot is held elsewhere: transient), never Failed; (c) NVMe 0 -> NotAsked (the feeder then asks the grant);
(d) store reasons: busy -> Busy, I/O -> Failed, chain/parse/oversize -> Damaged, unsupported -> Foreign, any other
(allocation refusal, odd word) -> `Store(Other)` "The accounts could not be read." F4 native writable from
`fs.read_only()`. F5 `key_of` in the core (skip undecided, Keyed anywhere wins). Screens: `screen_text` with actions.
Global non-FAT stick: the store is the found root's rung; with no root, the fold skips absent rungs.

## 7. Trace and replay
`seat::trace::{encode(&Pass, &Out) -> String, decode(&str) -> (Pass, Out)}`; the kernel prints
`[seat] <encoded>` (witness builds) for every pass whose (inputs, outputs) differ from the last printed pass (identical
passes change no state but ages; ages compose additively, so the replay is exact); a host test replays a captured file
from evidence through `step` and asserts every printed `Out`.

Not touched: player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, text.rs, audio_core; no save-side; no path
authorization.

## ADDENDUM — measure 1 (FAIL) answered

1. **The stage is the machine's, not `stage_resolve`'s.** `File::Users(n)` counts the rows that are NOT root's (the
   feeder counts with the same predicate as `user_count`, users.rs:648-651): an R77-era card holding root's row only is
   `Users(0)` -> FirstUser. `seat_act` calls a new `stage_publish_as(screen)` (Login -> the boot-2 path of
   `stage_resolve` with `boot2 = true`; FirstUser -> the Installer path; Desktop -> `stage_no_store`): `stage_of_store`
   is no longer consulted at boot. Order in `seat_act`: adopt the image, set SEAT, `may_write` is now true (the seat is
   settled), THEN the writes that existed after the read (`migrate` = `seat_apply`'s migration, `root_credential_ignition`
   -> `migrate_r100`'s flush, the loginst chain's `create_user`), then the stage. S4 is checked on `Out` and the kernel
   performs no write before the publishing `Out` [STRUCK by READSIDE4 D6: no such `SEAT_DONE` assert ever existed; the
   gates are `acct_known` (RAM) and, since READSIDE4, `save_target` on `Out::pin` — readside4-design.md D6]. The machine
   ENDS at publication: the form's submit (`installer_create_user` -> `stage_resolve("user-created")`, a person's action)
   is after the boot decision and keeps `stage_of_store` (stated boundary).
2. **The Desktop arm carries the test lane's lines**: `source_done(SRC_LOGIN)` and `:: LOGIN: users+session -> SKIPPED
   — no FAT volume in this harness ::` move from the deleted MOUNT_REFUSAL arm to `seat_act`'s Desktop arm (SKIPPED when
   every rung answered NoDevice/NoVolume, else FAIL — unchanged words).
3. **Unlock names its disk**: `key_of` returns the candidate index; `Out::unlock: Option<u8>`; the feeder keeps the
   candidate list of the pass and sets `KB_HANDLE` from that index. **Key fold made exact:** candidates in the bind's
   order; the first DECIDED candidate decides (Unkeyed -> Passed; Keyed -> Unlock(i)); undecided candidates before it:
   a Keyed after them -> Unlock(i) (fail closed: the form); an Unkeyed after them -> Undecided (cannot tell which is the
   root); a Keyed after an Unkeyed is never reached (the Unkeyed one is the root).
4. **A build that cannot hold a native root** (x86 without unafs): `Store.native_capable: bool`; false -> the seat is
   settled not native at once (today's `root_settle` short-circuit, bootdisk.rs:3221) and the root's rung comes from
   CACHE's found source (filled by `survey` on every build, :602), else the fold over rungs (as today: no wait). The
   checker has this build as a shape family.
5. **A reader NotAsked forever**: the machine ages consecutive NotAsked answers per reader; past BUSY_BUDGET it is
   doubt `Why::Unasked` ("A disk did not answer when it was / asked.", keeps trying), never a silent splash. L1's world
   includes a reader that is never askable (expected: Unreadable(Unasked)).
6. **The root's rung seen, then NoVolume**: per-rung `seen` (the AclStore.seen rule): a rung that read a FAT volume and
   then answers NoVolume is doubt `Why::StoreGone` ("The disk that holds the accounts / stopped answering.", keeps
   trying), never absence -> never R77's Desktop. S1 drops "root Bound with probe absent" as a Desktop licence: Desktop
   requires FAT absent on every rung including the root's, which the found root contradicts unless the root is not on a
   rung.
7. **Time**: dt in {1, 999, 1000, 29000} ms (reaches 1999 / 2000 and 29999 / 30000, so a wall moved by 1 ms is seen);
   "every reachable state" means every state reachable within the depth bound (stated: a bound, not a fixpoint; ages are
   in ms). RESOLVE_WAIT_MS (8 s console wait) is after publication, outside the machine (stated).
8. STOREMOVE: the store is not asked after publication; before it, a volume change on a rung is seen as that rung's
   answer this pass (stated: no volume identity in `Rung`).
9. The read-only removable seat (Pi from USB, no card) is a screen with an action, not removed: removing it changes the
   FRGUARD/R99 write posture (QUEUE line, a decision for whoever owns that posture).

## ADDENDUM 2 — measure 2 (FAIL: the store changes between the read and the publish) answered
The published stage is decided from the store AS IT STANDS AFTER THE LAST WRITE, by the core: after adopting and the
post-read writes (migration, `root_credential_ignition` / `migrate_r100`, and on `loginst` builds the fixture chain's
`create_user`), `seat_act` feeds the machine one more input — the non-root user count of TABLE now — through the pure
`Seat::after_writes(users_now) -> Screen` (the pass after the writes): a published FirstUser with `users_now > 0`
becomes Login (boot 2's login screen, as today's `stage_of_store` after the chain gives); a Login with `users_now == 0`
becomes FirstUser (cannot happen from the counted writes: the count leaves root out; tested anyway); every other screen
is unchanged. `stage_publish_as` publishes THAT screen; `done` holds it. Host tests: the loginst sequence (Users(0) ->
FirstUser -> create_user -> after_writes(1) = Login), the R77 card (root-only -> Users(0) -> migrate_r100 -> 0 ->
FirstUser), the migration (Login stays Login). The checker's worlds gain a "test chain creates a user" flag whose oracle
is Login.

## MEASURE record (one independent read-only Opus agent, foreground, against the code at adc1840c1, the rulings and the three reviews)
- measure 1: FAIL — `seat_act` called `stage_resolve`, which decided the stage again from TABLE after `migrate_r100` and the
  loginst chain wrote it; `File::Users` counted root's row. Inexpressible shapes named: the x86 build without unafs, a reader
  NotAsked forever, the root's rung read then NoVolume, STOREMOVE. Answered by ADDENDUM 1.
- measure 2: FAIL — the loginst chain changes the store between the machine's read and the publish. Answered by ADDENDUM 2
  (`Seat::after_writes`).
- measure 3: MEASURE: PASS — "ADDENDUM 2 closes the last gap: the core now decides the published stage from the store as it
  stands after the last write." Nit taken into the cut: `after_writes`' Login -> FirstUser arm keeps the writable term
  (tested: a read-only seat gives the accounts screen, not the form).
