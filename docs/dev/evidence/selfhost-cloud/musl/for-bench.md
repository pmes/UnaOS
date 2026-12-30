# The musl toolchain on UnaOS's answers, for the bench
Branch exec-rmbp-selfmusl. Folder: docs/dev/evidence/selfhost-cloud/
musl/. 2026-12-30.

## 1. Your file times, as built (unafs-records.md R7a, R12a at
9c41ff594), shown by the lane with both cargos
The lane follows the text of that sha, and UnaFS::stamp_at and
whole of the same sha where the text leaves a step open.
1. Room for all files: an edit in the second its build ended is
   built, 16 of 16. Nothing is built without need.
2. The runaway is gone. Under the rule before, 18 builds with
   outputs without room ended 402 s ahead of the clock. Now the
   most seen anywhere is 1,993 ms.
3. A source edited 2 s after a build and brought in with its own
   date (cp -p, tar) is built: 32 of 32, room or no room. Edited
   0 s after, with outputs without room: 16 of 16 NOT built.
   1 s after: 8 of 16 not built. With room: always built.
   rsync is not on this host: not tried.
4. What the cap costs, new:
   a. Outputs AND the edited source without room: the edit is
      missed, 11 of 12. All of them carry the same S+2.
   b. dep-info without room, sources with room: no edit missed,
      but the third build, with nothing changed, compiles the
      crate again: 12 needless in 12 (outputs all without room:
      10; one new file in three: 11). A cut time lies below the
      source's. It heals once the clock has passed.
   c. Only the source, or only rlib and rmeta: nothing.
   With your count of 0 no-room files in 68, none of this is met.
5. A clock set back, two builds after it (table clockback.md):
   | set back by | somebody set it (rule 3) | nobody set it |
   |---|---|---|
   | 1 s | built | built |
   | 10 s | 8 of 8 edits NOT built, twice in a row | built |
   | 2 h | 8 of 8 NOT built, twice in a row | built |
   The edits are missed until the clock is past the build again.
   The lane moves the clock the volume is stamped by. It cannot
   move the one the program reads; neither cargo asks it when it
   decides.
6. FAT, times to 2 s: 16 of 16 edits missed.
7. Where the text of 9c41ff594 and your notes (69) differ:
   a. Text, rule 3: at 2 s behind, a clock somebody set takes the
      volume down with it. Notes: from 86,400 s. By the notes,
      point 5's 10 s and 2 h would both be built. That is the
      better rule for a build.
   b. Text: the log speaks when the clock was set back. Notes:
      once a mount, with how many seconds.
   c. The text's "2 s or more" is whole seconds in the code
      (last.secs - now.secs >= 2): 1.001 s back can be enough.
8. Time is read by PATH for the decision: stat 4 in musl, statx
   332 in glibc. Only cargo sets times, utimensat by path, a time
   it read before. cp -p and tar set by descriptor, path NULL.
