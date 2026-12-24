# For the bench, from the file window (SR1857 to SR1863)

Read and measured in the cloud container on the branch exec-rmbp-thumbmore, 2026-12-24. Points 1 to 4 were read or seen, not changed.

1. **On a Mac the window hears two keys** (read, not run: no Apple target here). libs/quartzite/src/platforms/macos/image_view.rs, `keyDown:` (from :399):
   - with Cmd held (:408) it passes on C, A, S and O alone (:411, :412) and returns: Cmd+Z and Cmd+Backspace are dropped;
   - else `BackSpace` (:420), `Return`, and every printable character as `BrowserText`, which `matrix::face` does not read;
   - arrows, Escape, forward Delete, Page Up and the like match no arm.
   GTK's half (gtk/wire.rs) names them all. Cure: `keyDown:` sends `BrowserKey` with GTK's names; then `Meta+BackSpace` becomes a row of `matrix::face::key` (Delete).
   Owed: MATRIX-KEYS-MAC, in place of MATRIX-TRASH-MACKEY.
2. **The walk's limit of kept parts goes to the first folders it meets** (usage_core model.rs, `Budget::max_nodes` 20,000): on 100 folders of 100 of 100 files
   (1,010,101 entries) only a few top folders are kept one by one, and the others, as large, are under "Everything else". The totals are right. Owed: BYSIZE-NODES-EVEN.
3. **A test that fails now and then, before this arc too:** handlers/matrix/tests/fresh.rs `freshgrid_the_last_contents_win`, 1 of 50 runs of the code of 44651ab56, none of 50
   after and once in a whole suite. A file is rewritten twice at once with its length and date put back. Not looked into further.
4. **The two faults of trash_core's index** (../matrixbus/for-bench.md, 3) stand. The window goes round both; `matrix::empty` puts the index right after a stop.
5. **What a UnaOS face has to fill grew by four words, each with a default that refuses** (`usage_core::trash::Bin`: `things`, `sizes`, `empty`, `emptied`), and `Files::mend`,
   which does nothing by default. `VaultTrash` (UnaFS) fills them; tests/una_face.rs compiles unchanged. When the pane links the window, `Agreed` must stay the only way to
   empty: Quarry's own menu empties by `fs::trash::empty` with a question of its own.
6. **The kernel's film rule is the old one** (video/vplay.rs `poster_task`): a film that fades in is black in Quick Look. The rule is `thumb_core::poster`. Owed with
   THUMB-POSTER-KERNEL.
7. **Needs a machine that is not a container:** the emptying was run as root on ext4 and tmpfs, with a tmpfs and a bind mount inside the Trash. Where nothing may be mounted
   that test says so and holds nothing; where `openat2` is missing the older way (O_NOFOLLOW and the device's number) does not see a bind mount.
8. **Not compiled here:** the kernel, the ring-3 programs, anything AppKit.
