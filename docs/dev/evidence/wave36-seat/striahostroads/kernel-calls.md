# STRIAHOSTROADS (SR1352 onward): the kernel Player's calls, for the bench

Read-only: this arc changes no kernel file. Each commit's census is a content search (`git grep`) over `unaos/crates` at the
sha `git rev-parse origin/exec-striaunited-kernel` gave when the commit was cut (named in each section).

## Commit C — SR1352 CANCEL-DECLINES (kernel sha 4d05e3395d1a08bb9e584600de46fffe446fc4f0)

### KERNEL LINES THAT STOP COMPILING

NONE. The pub items this commit adds: `face::cancel_live`, `face::Cancelled`, `face::notes::nothing_to_cancel_note`; it changes
no existing item's shape. Census at 4d05e3395: `cancel_live` 0, `nothing_to_cancel_note` 0, `Cancelled` 1 (vplay.rs:2137,
`Entered::Cancelled`, another enum's variant: no clash), `face::words` 0, `Faced` 0. `Route` / `Effect` unchanged (vplay.rs:2244
matches `Route::Cancel`, unchanged).

### The call (replaces vplay.rs@4d05e3395:2244)

Today: `Route::Cancel => return None,` — every Escape that reaches the cancel road is declined, and a live drag is NOT dropped.

After (the editor's own state answers; `None` stays THE decline, no Route / Effect variant):

```rust
Route::Cancel => {
    let mut g = EDIT.lock();
    let e = g.as_mut().filter(|e| e.path == path)?;
    let l = /* the band's Layout, as edit_press reads it */;
    let c = timeline_core::face::cancel_live(&mut e.face, &mut e.st, &l, None); // None: this face keeps no find text (until commit P's WordState)
    if c.noted { /* band_note_set(None): the held header's live note goes with it */ }
    return c.ended.then(|| { /* BAND_DIRTY.store(true, ..) */ ms }); // nothing ended: None = DECLINED, the earlier taker still gets Escape
}
```

The kernel has no platform jobs on this road (no export / loudness / proxy / normalize job is stopped by Escape there today),
so `c.chain` needs no arm. A TYPED `cancel` on the band (`edit_line` -> `edit_word_road`): `face::word_road` answers
`Worded::Platform(Plat::Cancel)`; perform the same `cancel_live`, and when `!c.ended` write
`timeline_core::face::notes::nothing_to_cancel_note()` to the band's note (`band_note_set`).

What a person on UnaOS notices: Escape during a drag on the band drops the drag (before: the key was declined and the drag
stayed); Escape with help up / the entry line open / nothing live: unchanged (dismiss / close / declined). A typed `cancel`
with nothing live says `cancel: nothing to cancel` (once the bench routes typed words through `word_road`).

Caller-side decline lines this deletes: none exist at 4d05e3395 (the arm itself is the decline, `return None`); any line the
bench has added since to decline Escape "when nothing is live" on its newer tip is replaced by `c.ended` (the bench names it).

### The UnaOS face as a ring-3 caller (STRIA.ELF; the kernel Player until STRIAHOME, SR10263, lands)

The editor leaves the kernel for `unaos/crates/user-stria` (no_std + alloc, a global allocator, no kernel services). Commit C's
items from there: `timeline_core::face::cancel_live(&mut face_state, &mut editor_state, &layout, None)` on the app's own
`face::State` / `EditorState` and the `view::Layout` it paints its band with; decline = the app's key handler returning
"not taken" to its window's input dispatch (or `face::dispatch`'s `false` when it walks `face::ORDER`). Nothing in it reads a
kernel lock, a std path or a kernel-only type: `cancel_live` takes plain `&mut` borrows and allocates nothing; the note is an
`alloc::string::String`. Evidence: `cargo check -p timeline_core --no-default-features` (no_std + alloc) rc in suites-C.md.
