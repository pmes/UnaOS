REVIEW: PASS WITH CONDITIONS

exec-unafsreplace, 367ce0585..9ca2512ee. Read by sha. I built and ran nothing. Findings are reasoned from the code; run results are
the builder's (RUNS.md). Stack frame sizes were read by disassembling the builder's existing x86 kernel
(exec/unafsreplace/unaos/target/x86_64-unaos/release/unaos-kernel, 2026-12-22 02:36, four minutes after f77b1c7d1).
Crate = unaos/libs/fs/unafs/src/, kernel = unaos/crates/kernel/src/. Line numbers at 9ca2512ee.

The crate is fit to give out as final. Two kernel conditions, both in fs/vfs.rs. Neither touches the crate.

## Conditions before closing

C1. The move can now take somebody else's file. fs/vfs.rs:2127, `NativeBackend::rename_over`. New with 36eaab12a.
    - The moved file's `owner` and `grants:` rows are replaced by the name's. Only the REPLACED file is asked as the person (:2138).
      The MOVED file is asked only `native_write_authz(fs, id, principal)`, and every caller passes the kernel, so it always passes.
    - Example: Bob types `mv -f` with Alice's private file as the source and a file of his own as the target. Her file now has
      Bob's owner row. At 367ce0585 it kept Alice's.
    - Today the shell reads and writes as the kernel anyway, so Bob could already `cat` the file. The new part is a lasting change of
      owner, which stays valid after the shell stops being the kernel.
    - Linux programs are confined to the session's own home on both sides (`may_write`, sys.rs:82), so this is the shell's `mv -f`.
    - The `Actor` switch alone does not close it: an `rw` grantee passes the write check, and would become the owner and drop
      Alice's rows.
    CORRECTION: when the moved file has an owner and the rows would change that owner, require `who` to be that owner (or the
    kernel at its own console); otherwise `Denied`, nothing changed. One check beside :2138.
    `tests renameover` moves a file owned by "bob" as `me`, which is this very case. Make the moved file `me`'s and the replaced
    one another person's with `grants:<me>` = rw, and add the refused case.

C2. A rerun of the write loses the open's one version. fs/vfs.rs:1856, `kept_by`.
    - `spent` is set inside the closure given to `with_unafs_write`, before the commit lands. That closure can run again: on a `Lost`
      flip (fs/unafs.rs, `splitwrite::run`) the staged work is dropped and the op is run once more, and `with_unafs` restarts on a
      transient Busy.
    - On the rerun `spent` is already true, so versioning is off: the contents are replaced and no version is kept. If the commit
      fails instead, the flag stays set and the next write of that open keeps none.
    - It also hits O_TRUNC, whose flag is a local one (sys.rs:215). Rare, and silent.
    CORRECTION: inside the closure only note that this run kept a version (reset at the start of each run). Store `spent` in
    `write_kept` / `truncate_kept` after `with_unafs_write` has answered Ok.

## The questions

1. Is 4e0119450 fit as the FINAL crate API? YES. I see no signature the cloud would still need changed.
   - N1 is as I meant it: `rename_over_room` (fs.rs:5091) calls the same `rename_over_need` the verb's own check uses, behind
     `read_gate`, and takes the same names and `rows`.
   - N2 is as I meant it: the rows are applied inside the op, after the entry moves and before the ring moves, so a rerun after a
     permitted drop applies them again and a cut leaves both or neither. The cut test reads them on both sides of every failed write,
     with a spilled row. Index facts are updated. Same-name and no-target calls apply the rows too, and the rustdoc says so.
   Two body or text items, no signature:
   - `rename_over_need` charges spilled values but not the index blocks each row rewrites, so "an upper bound" is not exact with many
     rows. The metadata reserve normally carries them. Say so in the rustdoc.
   - Under `std`, `set_attribute` publishes `AttributeSet`; `rows` publish nothing. If the cloud listens for owner changes, it must
     know. One sentence in the rustdoc.

2. The deviation (replaced file has NO owner row: the moved file keeps its own rows): RIGHT. That history was already public, and
   dropping the owner would publish a private file by moving it. My N4 said "whenever it has an owner", so it is inside the rule.
   The reverse case (a public file moved over a private name becomes private, with the old owner):
   - It gives the content to the name's owner. The mover gains nothing on a name that is not theirs.
   - Moved over the mover's own private name, a public file is taken and hidden. Everybody may write an owner-less file, so anybody
     could already remove or label it. Nothing is widened.
   - The case that does take something is a moved file that HAS an owner: C1.
   - One exception to "a private file stays private": a name owned by `system` has an owner row but reads for everyone
     (`read_authz`), so a private file moved over it becomes readable. Correct for an administrator installing a file. Add it to the
     rustdoc at :2122.

3. The write check on the passed principal. Until the join, with every caller passing the kernel:
   - a person with only a READ grant can replace the file by `mv -f` or `cp -f`: contents and new versions go in under the
     owner's name;
   - a person who can read a `system`-owned file can replace it from the shell (ROOTACL's refusal is skipped for the kernel);
   - the source is not asked at all (C1).
   The shell's `write` and `rm` have the same gap today, so it is not a reason to hold this branch. At the join both the source and the
   target write checks must get the `Actor`; the note at the file's tail names `who` but not `principal`. Add that.
   Also: the Linux `who()` answers "anon" when `session_person` is None, which includes the root session. Root's Linux program would
   then be refused a rename over any owned file, while it may still write that file. Reasoned, not run.

4. "The first Linux edit of a document saved only once keeps no copy": acceptable to land. It is the cost I stated with the rule.
   It is a real loss for a person, though: the only copy they made is overwritten. The better rule is that a file a PERSON saved
   always gets its first Linux overwrite kept. Nothing on the file says today who saved it, so it needs a mark set by `save_file`,
   `put_file_atomic` and `cp -f`. Make it a QUEUE row and put the choice to the person who owns the product; do not build it here.
   Related limit: the budget is per open, so a program that opens and rewrites the file eight times still pushes out all eight.

5. 18,984 B for one rename. No single crate frame explains it. Static frame sizes on the path:
     4,728  kernel `with_unafs_attempt`, inlined into `without_interrupts` (the split-commit form)
     1,656  crate `rename_over` (its guard and room check are inlined into it)
     1,320  kernel `NativeBackend::rename_over` closure
     1,192  crate `rename_once`
     1,064  kernel `with_unafs_write`
     1,000  crate `versions_carry`
     then `index_apply` 904, `set_attribute_once` 872, `rewrite_data_inner` 760, `write_inode` 568, `version_ledger` 584
   - The largest is the KERNEL's. The likely cause is that the lazy mount bind (`bind_in_hold`, a whole mount built by value) is
     inlined into every attempt. Moving it to a cold, never-inlined function should give back several KB on EVERY UnaFS call.
     Worth doing, in the shared code, as its own QUEUE row. Not a condition: 13,784 B are free.
   - The crate has one cheap cut. `rename_once` sorts directory entries with the stable sort, which puts a 4,168 B buffer frame (and
     824 B under it) on the stack once a directory has more than 20 entries. Names are unique, so `sort_unstable_by` gives the same
     order without the buffer. I did not see whether the measured run had such a directory, so 18,984 may not be the worst case.
     It also may not include a rename that has to bind the mount first.
   - Kernel tasks still get 16 KiB (sched.rs:95). A task of that size that replaces a file with versions would overflow as the Linux
     one did. I did not trace which tasks reach `put_store_atomic`, `save_file` or `StreamOut::finish`. The builder should name them.

## Earlier conditions
N1, N2: closed. N3: closed but for C2; hooks sit where I asked (sys.rs, sys3.rs, vm.rs), duplicates, forks and mappings share one
budget, export and shot mask keep none. N4: closed for the replaced file, C1 for the moved one. N5: the x86 UnaFS root run is reported
for both lines; the lane itself is rc=1. The smaller items (RINGCAP's "up to 9", the accounts store text, sysleaf's reason, `rm`
saying how many versions went) are done.

## Fit to close?
The crate: yes, now. The branch: after C1 and C2 with one run of `tests renameover` and `tests linuxhistory`.
Still owed: `./arroyo check` at the join.

## Not checked
- Nothing built or run. The Linux roads on a FAT root and the export's encoder were not run by the builder either.
- The typed `renameover` and `linuxhistory` of x86-zenbook.spec were not reached (ALERTRETRY); the PASS lines come from a boot list
  edited for that run only.
- Which kernel tasks with 16 KiB stacks reach a rename over a file with versions.
- That the disassembled kernel is the exact one that printed 18,984: taken from its timestamp.
- One file search of mine ran long and the harness put its output in its own task file under /tmp. I wrote no other file.
