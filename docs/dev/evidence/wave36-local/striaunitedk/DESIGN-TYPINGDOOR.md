# DESIGN ONLY: the Player's typing door (player.rs, guarded) — for Peter

STRIAUNITEDK review round (LEDGER SR10259), 2026-12-03. NOT applied: player.rs is guarded. Line numbers are player.rs and
vplay.rs on `exec-striaunited-kernel` after the review round. Every player.rs line that would change is quoted verbatim before
and after. The vplay.rs half (not guarded) is named so the two land in ONE commit.

Today on UnaOS (read from the code, not run on metal):
- `key_route` (player.rs:684-700) takes Space (play / pause) and Left / Right (seek 5 s) before the editor sees them.
- `edit_post` (player.rs:2291-2298) posts a byte only if `vplay::edit_verb(b)` names a word. vplay.rs answers a made-up word,
  `TYPING`, for any byte while the help shows or the entry line is open, so the help's query can be typed. That is the editor
  naming words to satisfy a door, not a predicate.
- `EDIT_KEY` (player.rs:2287) holds ONE pending byte: a second byte before the pass overwrites the first.
- `edit_verb`'s typing answer and `edit_live` each `try_lock` EDIT at router depth; while the band paint holds EDIT a typed byte
  is refused and falls through to the desktop.
- `tests nle` registers with `register` (player.rs:977): under `tests-at-boot` it runs before the root binds and SKIPs
  (`reason=fixture-write`).
- No key opens the entry line on UnaOS at all (QUEUE NLE-KERNEL-ENTRY-OPENER, a core row, the cloud seat's). This design makes
  the door ready for it; it does not add the opener.

## (a) ONE predicate: "is a line taking text"

player.rs:2293, before:
```rust
    if crate::video::vplay::edit_verb(b).is_none() || !crate::video::vplay::edit_live(&shown()) {
```
after:
```rust
    if (crate::video::vplay::edit_verb(b).is_none() && !crate::video::vplay::edit_text_up()) || !crate::video::vplay::edit_live(&shown()) {
```
vplay.rs half, same commit: `pub fn edit_text_up() -> bool` = `TEXT_UP.load(Acquire)`; `edit_verb` becomes `ring_word(b)` again
and `TYPING` / `edit_typing` go. `TEXT_UP: AtomicBool` is stored under EDIT wherever the help or the entry line changes state
(the end of `face_walk`, `help_toggled`, `help_hidden`, `edit_entry_open`, `edit_line`'s `help_search`, `edit_close`), from the
core's own fields (`hs.shown || entry.text.is_some()`), so router depth reads an atomic and never contends for EDIT.
`edit_live` (vplay.rs:2010) likewise reads an `EDIT_OPEN: AtomicBool` stored by `edit_seed` / `edit_close`, keeping the path
compare when EDIT is free (busy: the atomic's answer).

## (b) Space, Left, Right reach the editor while a line or the help is up

player.rs:688-698, before:
```rust
    match ev {
        crate::pal::Event::Key(b' ') => {
            post(Act::Toggle);
            true
        }
        crate::pal::Event::Key(una_abi::KEY_LEFT) | crate::pal::Event::Key(una_abi::KEY_RIGHT) => {
```
after:
```rust
    match ev {
        crate::pal::Event::Key(b' ' | una_abi::KEY_LEFT | una_abi::KEY_RIGHT) if edit_text_up() => edit_post(ev), // the help's query / the entry line take them (the core's `help_input` / `entry_input`: a space, the caret)
        crate::pal::Event::Key(b' ') => {
            post(Act::Toggle);
            true
        }
        crate::pal::Event::Key(una_abi::KEY_LEFT) | crate::pal::Event::Key(una_abi::KEY_RIGHT) => {
```
plus, beside the two `edit_post` definitions (player.rs:2291 and 2331):
```rust
#[cfg(all(target_arch = "x86_64", feature = "videoplayer"))]
fn edit_text_up() -> bool {
    crate::video::vplay::edit_text_up() && crate::video::vplay::edit_live(&shown())
}

#[cfg(not(all(target_arch = "x86_64", feature = "videoplayer")))]
fn edit_text_up() -> bool {
    false
}
```
The core already takes these bytes: `entry_input` reads ring 0x1D as `Left` (entry.rs:603) and a space as text. Under the
help with no line, Space types into the query and Left / Right are not help keys: the core's `help_input` leaves them to the key
road, whose route dismisses the help (the host's "any taken key dismisses"). This closes QUEUE NLE-KEYS-UNDER-HELP in the same
commit (its `PLAYER_SEEK` line in vplay.rs goes too).

## (c) No typed byte lost: a small queue instead of one pending key

player.rs:2286-2287, before:
```rust
#[cfg(all(target_arch = "x86_64", feature = "videoplayer"))]
static EDIT_KEY: AtomicU8 = AtomicU8::new(0);
```
after:
```rust
/// The posted editing bytes, oldest first: one writer (`edit_post`, router depth), one reader (`edit_pass`). 16 bytes is a
/// typed burst between two passes; a full queue refuses the byte (said on the wire), never overwrites one.
#[cfg(all(target_arch = "x86_64", feature = "videoplayer"))]
static EDIT_Q: [AtomicU8; 16] = [const { AtomicU8::new(0) }; 16];
#[cfg(all(target_arch = "x86_64", feature = "videoplayer"))]
static EDIT_QW: AtomicU32 = AtomicU32::new(0);
#[cfg(all(target_arch = "x86_64", feature = "videoplayer"))]
static EDIT_QR: AtomicU32 = AtomicU32::new(0);
```
player.rs:2296, before:
```rust
    EDIT_KEY.store(b, Ordering::Release);
    true
```
after:
```rust
    let (w, r) = (EDIT_QW.load(Ordering::Relaxed), EDIT_QR.load(Ordering::Acquire));
    if w.wrapping_sub(r) as usize >= EDIT_Q.len() {
        crate::serial_println!("[nle] key 0x{:02x} refused (queue full)", b);
        return true; // the editor's byte: it does not fall through to the desktop
    }
    EDIT_Q[w as usize % EDIT_Q.len()].store(b, Ordering::Relaxed);
    EDIT_QW.store(w.wrapping_add(1), Ordering::Release);
    true
```
player.rs:2304-2310, before:
```rust
    let k = if d { 0 } else { EDIT_KEY.swap(0, Ordering::AcqRel) };
    if k == 0 && !d {
        return;
    }
    let Some((path, ms, playing)) = STATE.lock().as_ref().map(|s| (s.path.clone(), s.shown_ms, s.playing)) else { return };
    let to = if d { crate::video::vplay::edit_drag_end(&path) } else { crate::video::vplay::edit_key(&path, k, ms) };
    let Some(to) = to else { return };
```
after:
```rust
    let queued = !d && EDIT_QR.load(Ordering::Relaxed) != EDIT_QW.load(Ordering::Acquire);
    if !queued && !d {
        return;
    }
    let Some((path, ms, playing)) = STATE.lock().as_ref().map(|s| (s.path.clone(), s.shown_ms, s.playing)) else { return };
    let to = if d {
        crate::video::vplay::edit_drag_end(&path)
    } else {
        let mut to = None; // every queued byte in order; the last restart wins (each key's seek ms is the playhead it leaves)
        let mut at = ms;
        while EDIT_QR.load(Ordering::Relaxed) != EDIT_QW.load(Ordering::Acquire) {
            let r = EDIT_QR.load(Ordering::Relaxed);
            let k = EDIT_Q[r as usize % EDIT_Q.len()].load(Ordering::Relaxed);
            EDIT_QR.store(r.wrapping_add(1), Ordering::Release);
            if let Some(t) = crate::video::vplay::edit_key(&path, k, at) {
                to = Some(t);
                at = t;
            }
        }
        to
    };
    let Some(to) = to else { return };
```
`edit_close` (player.rs:2321) gains `EDIT_QR.store(EDIT_QW.load(Ordering::Acquire), Ordering::Release);` after
`EDIT_DRAG.store(false, ...)`, so a closed EDL's bytes do not reach the next one. The vplay.rs half of (a) (atomics instead of
`try_lock`) removes the other loss: a byte refused because the paint held EDIT.

## (d) `tests nle` registers after the root binds

player.rs:977, before:
```rust
        crate::tests::register("nle", super::nle_fx::fixture); // NLE6 (SR207): `tests nle`, the EDL mode
```
after:
```rust
        crate::tests::register_root("nle", super::nle_fx::fixture); // NLE6 (SR207): `tests nle`, the EDL mode; ROOTHOLD (SR9860): it writes its reels to the root, so it waits for the root's verdict
```
`register_root` (tests.rs:8730) holds the fixture under `tests-at-boot` on x86 until `root_pass_service` releases it; every other
configuration is `register` unchanged. Closes QUEUE NLE-FIXTURE-ROOT; the player.rs key door, `edit_pass`, a live job restart and
the painted band are then witnessed in QEMU by `tests nle`.

## What it would show, and how

- (a)-(c): `tests nle` (once (d) lands) types a burst of bytes into the help and into an entry line opened by its opener
  (after NLE-KERNEL-ENTRY-OPENER), including a space and Left, through `key_route`, and reads the query / line.
- `tests nleplan` keeps its `fixture_door` (vplay.rs tail), the half after `key_route`.
- Nothing here is run: it is a design.
