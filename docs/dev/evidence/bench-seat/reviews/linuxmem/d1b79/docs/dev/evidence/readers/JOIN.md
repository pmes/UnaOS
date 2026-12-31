# Merging exec-readers into the boot tree

For whoever merges exec-readers with exec-join. Taken from the review of 5ee63d501 (its J1 to J3 and join notes), against exec-join
281b69eda; the places were looked up again with `git merge-tree` on the tree this file came with. Nothing here was built joined. Line numbers are the merged tree's
and move: go by the names. If exec-join has moved on, run `git merge-tree` first and read what it adds.

exec-docsize ee475f916 was merged after this was written: the same files conflict. What it adds here: `load` in Aether's main.rs reads by
`pdf::fetch`, which opens a PDF of the volume by its path, so nothing but an address that `net::link` or `net::given` let through may
come to `load`; and in Aether's net.rs `go(url, may, sub)` is the one road, with `"body-memory"` in the list of failures that do not mark a
host as silent.

**DO NOT SHIP THIS TREE ALONE AS A BROWSER. ALONE, IT STILL LETS A WEB PAGE NAME LOCAL FILES (`<img src="file:///home/u/x.png">` IS READ AND
SHOWN; `resolve` IN AETHER'S main.rs, AS IN 48f9cd707). ONLY exec-join's RULE (SR10590) CURES IT: J2 MUST HOLD IN THE JOIN.**

**Taking git's result and curing only the marked conflicts does not give a right tree.** Do J1, J2 and J3 by hand.

## What git does not mark

**J1. `video::notify` is no function there.** exec-join made `video::notify` a module; what these lines call is `crate::callout::post`, with the
same arguments.
- `video/facet.rs`, `go()`: "The card has no Trash". No marker. (A second such line, in `apply()`, is inside a conflict: see below.)
- `video/wallpaper.rs`, `cannot()`. No marker.

**J2. SECURITY. Do not bring `resolve` back into Aether.** exec-join took `resolve` out of `user-aether/src/main.rs`. The rule about files (SR10590)
is in `net::picture`, `net::icon`, `net::link` (what a page may name) and `net::given` (what the person typed). exec-readers' `subresource`
in main.rs still calls `resolve`, with no marker. A `resolve` put back to make it build would let a page of the web read the
person's files again. Instead:
- `subresource` takes the address already resolved (or which of the two rules to ask), and only fetches: `net::fetch_sub(page, &src)` for a
  network address, else `read_volume(&src)`;
- `image_inputs` and the page's pictures ask `net::picture`; `favicon` asks `net::icon`;
- in the joined tree, `grep -n 'resolve(' unaos/crates/user-aether/src/main.rs` finds nothing.

**J3. Privacy, low. `LISTED` can outlive Log Out** (`video/facet.rs`). exec-join keeps the last folder's names there and empties it in `close()`. In
exec-readers the folder is listed on the task that opens a picture, so a listing under way at Log Out fills it again after `close()`; and
a window closed by its own button goes through `closed_free()`, not `close()`. The next person would see the names if the same folder is
busy then. Keep the `ERA` the listing began in beside it, store it and use it in the same era only, and empty it in `closed_free()`
where the view is emptied (not on its early return: that window is not the one up).

## The conflicts

- **docs/dev/LEDGER.md**: keep every row of both.
- **docs/dev/QUEUE.md**: exec-join's WCVERIFY row, and all of exec-readers' rows.
- **video/facet.rs**, three places.
  - `close()`: `LISTED.lock().take()`, then `if let Some(c) = close_begin() { close_end(c); }`.
  - `apply()`: exec-readers' empty arm for Next, Prev and Delete (`service` makes a request of them; `go()` does the work, with J1).
  - `imgview_selftest`: exec-readers' `ok` with `late_ok`, and exec-join's line that prints the parts, with `late` added.
  - In no conflict, and to be seen there afterwards: `OPENS.while_waiting(still_waiting)` in `service()` (P43), and the keys put back while
    `OPENS.owes()` (R9).
- **video/wmcap.rs**: exec-join's file whole; the program's life moved to `video/deskprog.rs`. One line has to go with it, into `image()` there (line 474 of
  281b69eda): `mt.read(PATH, ..)` refused for memory answers `"memory"`, any other refusal `"unreadable"`. In exec-readers' wmcap.rs it reads
  `.map_err(|e| if e == VfsError::Backend(fat_reason(FatError::NoMemory)) { "memory" } else { "unreadable" })` (with full paths).
  `start` in deskprog.rs has the arm that tries `"memory"` again. Without the line one moment of short memory turns notifications off
  for the session.
- **user-aether/src/chrome.rs**: both: `crate::net::given(..)` for what was typed, and `crate::read_volume(p).is_ok()` for the look beside the page, so that
  typing makes no request.
- **user-aether/src/main.rs**, two places.
  - The icon: `net::icon` with its `file-refused` line, then `fetch_sub` or `read_volume` (J2).
  - The pictures: `net::picture`, the same fetch, then `decode_first_frame_within(&bytes, &room)`. `pixel_core::decode`, which has no budget, must
    not come back.
- **user-aether/src/net.rs**: exec-join's `pageaddr` and what it exports (`is_net` too), and exec-readers' `stand` for the test. `is_net_scheme` stays exported
  only if something still uses it. handlers/aether's test `elf_chrome` may need `reach` and `pageaddr` as well. It may not link either (R14; not tried): the test is
  the whole of main.rs, exec-join's `_start` calls `stack_bytes()`, and its assembly names `__una_stack_bytes`, which only arroyo's link line
  defines. Then: `#[cfg(not(test))]` on both forms of `stack_bytes`, and `#[cfg(test)] fn stack_bytes() -> u64 { style::NEED_STACK as u64 }`.
- **scripts/kernelwall.registry**: exec-join's rows and its stricter checker. No side's sizes are right for the joined tree, so the gate is run there and its lines
  read. The seat's decision: no limit is raised for work that is not kernel business.
  **The `raise` limits to keep are the base's (48f9cd707)**, which exec-join has too: facet 43405, facet_anim 11353, facet_raw 12574, wallpaper
  21769, quicklook 11229, millercols 17374, attrcols 14246, appres 22045, fat 135798, `crate:pixel_core` 199302, and no `raise` row for font_core, raw_core or
  svg_core; look at each, as git marks only some. They stay red (LEDGER SR10750, SR10751, QUEUE KWALL-PICTURE-DEBT). To look at: settings, shell, fat, allocator, font_core; vp8_core (54568 in exec-join's
  row; the review counts 74585 here, which would be a raise); pixel_core's features (`svg`, not `default,svg`). **budget_core needs the
  owner's ruling**: exec-join's SR10696 leaves no seat form for new app debt, so the row with `ceiling=40000` in OWED.md does not serve.

## exec-readfix and the cloud seat's trunk

exec-readfix (SR10752 to SR10760) holds parts of af9c37e47, bbc8f3f5a, 5cc6aa21f, 3196b8182, ee9340290, 5ad33a339, 8fd5722ff and 388fa7afc, so git will show
both sides with the same lines. Where they differ:

- **hevc_core**: two budgets, and one rule: `apply_rps` asks before each picture it makes (`ask` here, `ask_missing` there). This tree's (`budget_core`, `with_budget`, `Refused`) is the shared meter the cloud seat waits for; its own budget.rs and `Meter`
  go. Keep from both: every range check, `same_shape`, MAX_POC 2^29, `next_rice`; and `limits::MADE`, which is only here.
- **gneiss_pal image.rs**: the grid loop is this tree's (tiles past the edge passed over, `halved`), with the cloud's `imir`, ICC and HDR. The room of one item is
  `item_room`, which since SR10760 answers its SR2114 for tiles too (87a65ab88 was not taken). If its Budget's words stay anywhere, "a picture larger than the
  budget's pixels (HEVC-BUDGET)" must become `Error::TooLarge`.
- **video/hevc.rs, h264.rs**: no queue on either side; `within` takes a budget_core budget through `room::Film`.
- **thumb_core strip.rs, step_core, still_core, vugface_core**: the cloud's files whole.
- **svg_core xml.rs, mesh_core threemf.rs**: SR10756 answers SR2111; its two tests lose their `ignore`.

## After it

Type-check the kernel with the viewer in it (x86_64 `wc,facet,witness` and `wc,quarry`; aarch64 `deskcascade,witness,login`): the default
features compile neither facet.rs nor quicklook.rs. Then Aether for both arches, and its `elf_text` and `elf_chrome` tests.
