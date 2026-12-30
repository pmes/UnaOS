REVIEW: PASS WITH CONDITIONS

exec-heldhome 96596bd80..398549a3e (last code aa91a0113). Read by sha only; nothing built or run by the reviewer.
K = unaos/crates/kernel/src.

## Condition (one, a line or two)

Quarry can keep showing the last person's hits if its window ever outlives a change of person (K/video/quarry/toolbar.rs).
`service` sees the change and begins a new walk (:357-358), which drops the stored names, but the list on the screen (`m.list`)
is left until the next `refill`, up to 500 ms later (:377). `refill` then returns early when the new count equals the count
shown (:401-405); its comment says the walk only adds, which is not so after a change of person. With equal counts the old
names stay until a key is pressed.
No road to it was found today: a session changes only through the login screen, Log Out closes every window
(K/video/login.rs:782), the close hook frees the model, and a newly opened Quarry shows a folder, which ends an old search
(toolbar.rs:193). So the only guard is somebody else's code.
Cure: on a change of person in `service`, empty the list at once and skip the equal-count return.

## The four earlier conditions: met

1 The record. The end line is written while `Turn` is held (K/fs/heldhome.rs:248, :345), so a second restore that is refused
  cannot touch it. `Unfinished` says "not finished yet", and a later recovery adds how the move ended (:1008, :1043, :1082),
  before the journal goes.
2 SECURITY.md and QUARRYPRINCIPAL say the shell can read and delete HOMES.LOG.
3 `unmake` deletes by name and uid, the uid asked under the accounts lock (heldhome.rs:404-406; K/fs/users.rs:1594, :1607).
4 WALKCOST names Quarry's key handler, and the walk is out of it.

## The rewritten walk

- Change of person, Launcher: `walk_step` compares before each step and drops the walk and its names (K/video/launcher.rs:1037).
  A change during a step is caught by `rerank` (:956), because `FILES_FOR` still names the old person. Rows are asked again as
  the current person before they are shown (K/video/filesearch.rs:535). Rows already drawn are not cleared by themselves; the
  window closing at Log Out does that.
- Change of person, Quarry: a step in flight when a new walk begins is thrown away by `turn` (toolbar.rs:366). A change during
  the step is caught in `names_now` (:333). The gap is the drawn list, above.
- Admitted before the answer: no. A name becomes a hit, and a folder is entered, only after its own answer
  (K/fs/search.rs:161 on). The raw listing stays inside `Walk`.
- Busy or error read as "may read": no. `may_read_each` starts from all false (K/fs/vfs.rs:4672); a failed hold leaves false,
  and an inode that cannot be read is a denial (K/fs/unafs.rs:6549). The name index path is the same: only `Permit` passes.
- Lock across the slice: no. The volume is held for one batch of 8 names, or one folder listing; MODEL, TB, WALKED, WALK and
  FILES are not held during `step`. The `QuietDoubts` counter is, as before.

## May be queued

- A batch that meets a busy volume is skipped and not asked again, and a folder that cannot be listed counts as empty. Names a
  person may see can then be missing for the rest of that search, with nothing said. It fails closed.
- A search by kind only (no words) asks permission inside one hold until 20 visible hits are found (filesearch.rs:314, :524).
  Many hidden files make that one long hold; the 250 ms limit does not cover it.
- On an indexed root a Quarry key can still take up to 250 ms in the key handler, with MODEL held.

## Fit to land

Yes, after the condition. Not looked at: whether a freed inode number can be reused between a listing and the ask; the
witness legs.
