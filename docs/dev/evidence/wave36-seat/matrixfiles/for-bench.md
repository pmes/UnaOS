# For the bench, from the file window (SR1915 to SR1925)

Written in the cloud container on the branch exec-rmbp-thumbmore, 2026-12-24. Nothing under unaos/src was compiled or changed.

1. **What a UnaOS face has to answer now.** Everything new has a default, so a face that answers none of it compiles (usage_core tests/una_face.rs) and the window says
   "this window changes nothing".
   - `window::Files::hands()` -> `Option<&mut dyn name::Hands>`; None by default. `Hands`:
     - `rename(path, name)` -> the new path. In one step, over nothing that is there. A look and then a rename is not enough.
     - `new_folder(folder)` -> its path, by the first free name of `name::nth(NEW_FOLDER, ..)`, in one step.
     - `carry(Vec<carry::Give>)`: begin, and return at once. `carried()` is asked once a frame and says the end once. `stop()`.
       The contract: written beside, named once whole; no link opened, no other volume entered; on a stop nothing of a half file stays.
   - `trash::Bin::take_all` / `put_all`: a lot. The defaults go one by one, which costs a walk through the Trash's notes for each: 5,000 took 23 s here, 0.3 s as one lot.
   - `card::Previews::about(&Ask)`: the codecs and the title for an open card; None is "not yet". The default says nothing. thumb_core `about::about` is no_std and
     answers it through any `ReadAt`; give it a thread that the painter never waits for.
2. **Keys the face must deliver** (`face::Key`): `Copy`, `Cut`, `Paste`, `Rename`, `NewFolder`, `All`, `Help`, and `Mods` with the arrows, Page Up, Page Down, Home and End.
   `usage_core::keys::KEYS` is the one table: what is not in it does nothing, and the sheet is drawn from it. While a name is written (`Window::writing()`), a printable
   key must come as `Key::Char`, once.
3. **The clipboard.** `Window::just_held()` says once what was just copied or cut; the face puts the paths on its clipboard as text, one a line (matrix face.rs `offer`). `held_no_more()` is for a face that finds other text there.
4. **On a Mac the window still hears few keys** (read, not run). libs/quartzite/src/platforms/macos/image_view.rs `keyDown:` passes on neither arrows nor F2, Escape, Space or
   Delete; with Cmd held only C, A, S and O. So none of SR1916 to SR1918 can be reached by keys there. Owed: MATRIX-KEYS-MAC, as before.
5. **The Finder's own rename, move and copy were not safe against a file that appears in between** (SR1919, cured on the host). Quarry's file commands in the kernel were not
   read for this; they are worth the same look.
6. **A disk whose rename has no "over nothing"** (`RENAME_NOREPLACE` refused): the host then looks first and renames. A window of microseconds stays there. It can only be
   closed by the file system.
7. **The by-size tree has a new rule** (SR1923, usage_core model.rs), so Quarry's view gets it with the core. For the same tree the kept parts are fewer when the limit is
   reached: 8,322 where it was 20,003 for a million entries, in half the memory. The walk took 3.3 s where it took 2.5 s (debug build, this machine).
8. **Needs a machine that is not a container or a quiet one:** the number of picture makers above two (SR1921; the load here was 7); a copy onto a real FAT, exFAT, NTFS and
   APFS disk (the names each refuses are from their documents); two real disks (here an ext4 and a tmpfs mount).
9. **Owed by name:** RENAME-CASE, CARRY-SWEEP, CARRY-ATTRIBUTES, CARRY-ONLINE, CARD-SOUND-TAGS (audio_core), CARD-M4A-TITLE (demux_core), FILM-DARK-ONE-KEY (the decoder
   cores), MATRIX-KEYS-MAC, THUMB-POSTER-KERNEL (as before).
10. **`Previews::more` is about the answer last given**, not about what there is by now (SR1925). A face that keeps its own answers has to hold to that, or a camera's
   small picture stays for good. And a loop that sleeps when nothing is being made must first draw what was finished since its last frame (`ThumbClient::waits`).
