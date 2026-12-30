//! CHARTER: Kernel — wm (the desktop program's surfaces on the glass: which pixels are whose, and who gets a press, is the compositor's to say)
//!
//! LAYERS (SHELLPLAT "Elessar" S4, LEDGER SR10297, BP-video-42): a layer is a wm row the holder of the window-manager
//! capability opened through `SYS_SHELL`. It is a CREATE2 surface (`surface::negotiate`, charged to the holder) with no
//! chrome: a compat row with an owner, a run and a BAND, so it is outside `hit_test`, the a11y tree, the app lists, the
//! tiler and the pacer, and inside every occluder set once presented (`overlay_row`).
//!
//! - **Bands.** Only OVERLAY is built: above every window, below the modal row. BACKGROUND and EDGE answer -EINVAL until
//!   the cuts that need them.
//! - **Alpha.** The layer's pixels are ARGB: one whose alpha is not 0xFF is drawn over the wallpaper's veil, what the
//!   kernel's cards stood on.
//! - **Input.** A pointer event goes to a layer only inside one of the rects its program named (at most [`RECTS`], none at
//!   first) AND over a pixel whose alpha is 0xFF: a layer the person cannot see takes no press from what is under it. A
//!   press grabs the pointer until its release. The layer never takes the keyboard.
//! - **Popup.** A layer placed with `POPUP` is told of a press beside it (a button with the pointer at -1, -1) and that press
//!   is spent, except on the bar's own items; what the program does with it is its rule.
//! - **Place.** Inside the panel and below the menu bar, whatever was asked: the in-use lights stay visible.
//!
//! Kernel because: it routes the person's presses and decides what covers what. What a layer SHOWS is its program's.
use super::{
    clear_modal_top, close, close_owner, create_inner, layer_back, lock_veiled, move_set, outer_box, overlay_open, present, reassert_modal_top, row, row_mut,
    set_modal_top, surface, table, work_top, Mutex, Table, WinId, Window, MODAL_WIN, WIN_NONE,
};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{AcqRel, Acquire, Release}};

/// `LAYER_SET`'s band with this bit holds the move for the last one of a set; with [`POPUP`], a press beside the layer is told
/// to its owner. `deskprog.rs` asserts that the program's side spells them the same.
pub const MORE: u64 = 0x100;
pub const POPUP: u64 = 0x200;

/// Layers one program may have open.
pub const MAX: usize = 8;
/// Input rects per layer.
pub const RECTS: usize = 16;
/// Every overlay layer's z has this bit: above any window's. The modal row, while a layer is up, has the bit above it.
const Z_LAYER: u32 = 0x4000_0000;
pub(super) const Z_MODAL: u32 = 0x8000_0000;

#[derive(Clone, Copy)]
struct Entry {
    id: WinId,
    /// The layer's row in its program's info page: how an event names it.
    row: u16,
    n: u8,
    rects: [(i32, i32, i32, i32); RECTS],
    /// A held move ([`MORE`]).
    to: Option<(usize, usize)>,
    popup: bool,
}
/// Read and written only under a `table()` hold (a leaf): an entry means something only while its row is a live layer.
static ENTRIES: Mutex<[Entry; MAX]> = Mutex::new([Entry { id: WIN_NONE, row: 0, n: 0, rects: [(0, 0, 0, 0); RECTS], to: None, popup: false }; MAX]);
/// A layer may be open (cleared when a look finds none), so a desktop without one asks nothing.
static ANY: AtomicBool = AtomicBool::new(false);
/// The layer that holds the pointer since a press, and the one it is over ([`WIN_NONE`] = none).
static GRAB: AtomicU32 = AtomicU32::new(WIN_NONE);
static OVER: AtomicU32 = AtomicU32::new(WIN_NONE);
/// A press whose layer has closed: no window's id; the release still ends it.
const GONE: WinId = WinId::MAX;
/// The last pointer position told, so an unmoved pointer costs nothing.
static AT: AtomicU64 = AtomicU64::new(u64::MAX);
/// When a press last went to a layer (`arch::ms`), and to which owner: `POST_ACT`'s presence question.
static PRESSED: AtomicU64 = AtomicU64::new(0);

fn live(r: &Window) -> bool {
    r.used && r.band != 0
}
pub fn any() -> bool {
    ANY.load(Acquire)
}
pub(super) fn raised(t: &Table) -> bool {
    any() && t.rows.iter().any(live)
}

/// The panel and the first row a layer may use.
fn room() -> Option<(usize, usize, usize)> {
    let fb = *crate::video::WRITER.lock();
    fb.is_ready().then(|| (fb.info().width, fb.info().height, work_top(fb.info().width, fb.info().height)))
}
fn seat(x: i32, y: i32, w: usize, h: usize, (pw, ph, top): (usize, usize, usize)) -> (usize, usize) {
    ((x.max(0) as usize).min(pw.saturating_sub(w)), (y.max(0) as usize).min(ph.saturating_sub(h)).max(top))
}

/// Open a layer over `run`. Called under the arch's window table lock: nothing is drawn before the first present.
pub fn create(owner: u64, run: usize, row: usize, band: u64, x: i32, y: i32) -> WinId {
    let Some(room) = room() else { return WIN_NONE };
    if band != una_abi::SHELL_BAND_OVERLAY || owner == 0 {
        return WIN_NONE;
    }
    let (surf, len, w, h) = surface::publish_as_layer(run);
    let id = create_inner(owner, surf, len, w, h, w * 4, b"layer", true, None, true);
    if id == WIN_NONE {
        return id;
    }
    let mut t = table();
    let z = Z_LAYER | (t.next_z & (Z_LAYER - 1));
    t.next_z = t.next_z.wrapping_add(1).max(1);
    let Some(r) = row_mut(&mut t, id) else { return WIN_NONE };
    (r.x, r.y) = seat(x, y, w, h, room);
    (r.z, r.band, r.run, r.scale) = (z, band as u8, run, 1);
    {
        let mut e = ENTRIES.lock();
        let free = e.iter().position(|e| e.id == id).or_else(|| e.iter().position(|e| !t.rows.iter().any(|r| live(r) && r.id == e.id && r.id != id)));
        match free {
            Some(k) => e[k] = Entry { id, row: row as u16, n: 0, rects: [(0, 0, 0, 0); RECTS], to: None, popup: false },
            None => {
                // One program has at most MAX of these; the caller sees a refused create.
                if let Some(r) = row_mut(&mut t, id) {
                    *r = Window::empty();
                }
                return WIN_NONE;
            }
        }
    }
    // Ids are used again: a press or a hover that named the layer which had this one is not the new layer's.
    let _ = GRAB.compare_exchange(id, GONE, AcqRel, Acquire);
    let _ = OVER.compare_exchange(id, WIN_NONE, AcqRel, Acquire);
    ANY.store(true, Release);
    SINCE.store(0, Release);
    reassert_modal_top(&mut t, WIN_NONE);
    id
}

pub fn is_layer(id: WinId) -> bool {
    any() && row(&table(), id).is_some_and(live)
}

/// `LAYER_SET`: move `owner`'s layer; the last of a set moves every held one with it, in one pass.
pub fn set(id: WinId, owner: u64, band: u64, x: i32, y: i32) -> i64 {
    if band & !(MORE | POPUP) != una_abi::SHELL_BAND_OVERLAY {
        return una_abi::EINVAL;
    }
    let Some(room) = room() else { return una_abi::EAGAIN };
    let (mut moves, mut n) = ([(WIN_NONE, 0usize, 0usize); MAX], 0);
    {
        let t = table();
        let to = match row(&t, id) {
            Some(r) if live(r) && r.owner_asid == owner => seat(x, y, r.w, r.h, room),
            _ => return una_abi::EINVAL,
        };
        let mut es = ENTRIES.lock();
        for e in es.iter_mut() {
            if e.id == id {
                (e.to, e.popup) = (Some(to), band & POPUP != 0);
            }
            if band & MORE == 0 && t.rows.iter().any(|r| live(r) && r.id == e.id && r.owner_asid == owner) {
                if let Some((x, y)) = e.to.take() {
                    moves[n] = (e.id, x, y);
                    n += 1;
                }
            }
        }
    }
    move_set(&moves[..n]);
    if n > 0 {
        RESTACK.fetch_max(SINCE.fetch_add(1, AcqRel) + 1, AcqRel);
    }
    0
}
/// Moves that reached the glass (one pass each) since a layer last opened, and the most of them `tests elessar` has seen: a
/// new card's place is made in one.
static SINCE: AtomicU32 = AtomicU32::new(0);
static RESTACK: AtomicU32 = AtomicU32::new(0);

/// `LAYER_INPUT`: the rects of `owner`'s layer that take the pointer, each inside it.
pub fn set_input(id: WinId, owner: u64, rects: &[(i32, i32, i32, i32)]) -> i64 {
    let t = table();
    let Some(r) = row(&t, id).filter(|r| live(r) && r.owner_asid == owner) else { return una_abi::EINVAL };
    let (w, h) = (r.w as i64, r.h as i64);
    let inside = |&(x, y, rw, rh): &(i32, i32, i32, i32)| x >= 0 && y >= 0 && rw > 0 && rh > 0 && x as i64 + rw as i64 <= w && y as i64 + rh as i64 <= h;
    if rects.len() > RECTS || !rects.iter().all(inside) {
        return una_abi::EINVAL;
    }
    let mut es = ENTRIES.lock();
    let Some(e) = es.iter_mut().find(|e| e.id == id) else { return una_abi::EINVAL };
    e.rects[..rects.len()].copy_from_slice(rects);
    e.n = rects.len() as u8;
    0
}

/// Who an event is for.
#[derive(Clone, Copy)]
struct Hit {
    id: WinId,
    owner: u64,
    row: u16,
    x: i32,
    y: i32,
}
/// The layer under panel point `(x, y)` that takes the pointer there, or, for `held`, that layer wherever the point is.
fn hit(x: i32, y: i32, held: WinId) -> Option<Hit> {
    if !any() {
        return None;
    }
    let t = table();
    let mut best: Option<&Window> = None;
    let mut found = false;
    for r in t.rows.iter().filter(|r| r.used) {
        found |= live(r);
        if held != WIN_NONE {
            if live(r) && r.id == held {
                best = Some(r);
            }
            continue;
        }
        let (bx, by, bw, bh) = outer_box(r);
        let (px, py) = (x.max(0) as usize, y.max(0) as usize);
        // Every presented row over the windows counts: what is under a modal card is not pressed through it.
        let over = r.presented && r.z >= Z_LAYER && !lock_veiled(r) && px >= bx && py >= by && px < bx + bw && py < by + bh;
        if over && best.is_none_or(|b| r.z > b.z) && (!live(r) || takes(r, px - r.x, py - r.y)) {
            best = Some(r);
        }
    }
    if !found {
        ANY.store(false, Release);
    }
    let r = best.filter(|r| live(r))?;
    let row = ENTRIES.lock().iter().find(|e| e.id == r.id)?.row;
    Some(Hit { id: r.id, owner: r.owner_asid, row, x: x - r.x as i32, y: y - r.y as i32 })
}
fn takes(r: &Window, x: usize, y: usize) -> bool {
    let (xi, yi) = (x as i32, y as i32);
    let named = ENTRIES.lock().iter().any(|e| e.id == r.id && e.rects[..e.n as usize].iter().any(|&(rx, ry, w, h)| xi >= rx && yi >= ry && xi < rx + w && yi < ry + h));
    let at = y * r.stride + x * 4;
    // The row's own bound, as every blit's; the program may be writing the word, so it is read once, volatile.
    named && x < r.w && y < r.h && at + 4 <= r.surf_len && unsafe { core::ptr::read_volatile((r.surf + at) as *const u32) } >> 24 == 0xFF
}

fn push(owner: u64, ev: u64) {
    let _ = crate::video::wmcap::arch::user_input_push_owner(owner, ev);
}
fn push_at(h: &Hit, x: i32, y: i32) {
    push(h.owner, una_abi::input_ev_pack(una_abi::INPUT_EV_LAYER_PTR, 0) | (h.row as u64) << 32 | (x as i16 as u16 as u64) << 16 | y as i16 as u16 as u64);
}
fn leave() {
    let was = OVER.swap(WIN_NONE, AcqRel);
    if let Some(h) = (was != WIN_NONE).then(|| hit(0, 0, was)).flatten() {
        push_at(&h, -1, -1);
    }
}

// The three calls below are the router's: the input ring they feed has ONE producer, and it is the task that calls them.

/// A button report while a layer has the pointer, wherever it is; `true` = somebody has. The release ends the grab (a
/// grab whose layer has gone still eats its own release).
pub fn grabbed(mask: u8, x: i32, y: i32) -> bool {
    let held = GRAB.load(Acquire);
    if held == WIN_NONE {
        return false;
    }
    if mask == 0 {
        GRAB.store(WIN_NONE, Release);
    }
    if let Some(h) = hit(x, y, held) {
        push_at(&h, h.x, h.y);
        push(h.owner, una_abi::input_ev_pack(una_abi::INPUT_EV_BUTTON, mask as u64));
    } else if let Some(owner) = crate::video::wmcap::holder().filter(|_| mask == 0) {
        // The press closed its layer before the finger was up: untold, the program would take the next press for this one.
        push(owner, una_abi::input_ev_pack(una_abi::INPUT_EV_BUTTON, 0));
    }
    true
}
/// The popup layer a press beside every layer is told to; none while a modal row is up.
fn popup() -> Option<Hit> {
    if !any() || MODAL_WIN.load(Acquire) != WIN_NONE {
        return None;
    }
    let t = table();
    let es = ENTRIES.lock();
    let open = |r: &&Window| live(r) && r.presented && !lock_veiled(r);
    t.rows.iter().filter(open).find_map(|r| es.iter().find(|e| e.id == r.id && e.popup).map(|e| Hit { id: r.id, owner: r.owner_asid, row: e.row, x: -1, y: -1 }))
}
/// What of the bar's a press beside an open popup layer is on: the bell (it is told by itself), a status item (the popup goes
/// and the item opens on the one press, SMALLFIX4), or neither.
pub enum BarSpot {
    Bell,
    Item(&'static str),
    None,
}
fn beside(mask: u8, x: i32, y: i32) -> bool {
    let Some(h) = popup() else { return false };
    let spot = crate::callout::bar_spot(x, y);
    if let BarSpot::Bell = spot {
        return false;
    }
    push_at(&h, -1, -1);
    push(h.owner, una_abi::input_ev_pack(una_abi::INPUT_EV_BUTTON, mask as u64));
    if let BarSpot::Item(name) = spot {
        push(h.owner, una_abi::input_ev_pack(una_abi::INPUT_EV_BUTTON, 0));
        serial_println!("[notify] switch from=center to={}", name);
        return false;
    }
    GRAB.store(h.id, Release);
    true
}

/// A press at `(x, y)`: `true` = a layer's, and nobody else's.
pub fn press(mask: u8, x: i32, y: i32) -> bool {
    let Some(h) = hit(x, y, WIN_NONE) else { return beside(mask, x, y) };
    GRAB.store(h.id, Release);
    OVER.store(h.id, Release);
    PRESSED.store(crate::arch::ms().max(1), Release);
    push_at(&h, h.x, h.y);
    push(h.owner, una_abi::input_ev_pack(una_abi::INPUT_EV_BUTTON, mask as u64));
    true
}
/// A wheel step at `(x, y)`.
pub fn wheel(d: i8, x: i32, y: i32) -> bool {
    let Some(h) = hit(x, y, WIN_NONE) else { return false };
    push_at(&h, h.x, h.y);
    push(h.owner, una_abi::input_ev_pack(una_abi::INPUT_EV_WHEEL, d as u8 as u64));
    true
}
/// Where the pointer is now: enter, motion and leave (x = y = -1) for the layer under it. One load while no layer is up.
pub fn pointer(x: i32, y: i32) {
    if !any() {
        return;
    }
    let at = (x as u32 as u64) << 32 | y as u32 as u64;
    if AT.swap(at, AcqRel) == at {
        return;
    }
    let held = GRAB.load(Acquire);
    match hit(x, y, held) {
        Some(h) => {
            if OVER.load(Acquire) != h.id {
                leave();
                OVER.store(h.id, Release);
            }
            push_at(&h, h.x, h.y);
        }
        None => leave(),
    }
}
/// A layer opened, moved or closed under a still pointer: the next [`pointer`] looks again.
pub fn pointer_stale() {
    AT.store(u64::MAX, Release);
}

/// The session changed: no earlier press is this person's.
pub fn press_forget() {
    PRESSED.store(0, Release);
}

/// Did the person press on a layer within `ms`?
pub fn pressed_within(ms: u64) -> bool {
    let p = PRESSED.load(Acquire);
    p != 0 && crate::arch::ms().saturating_sub(p) <= ms
}

/// A layer's pixels onto `dst` at `(cx, cy)`: `cols` x `rows` source pixels, 1:1, blended over the veil.
pub(super) fn paint(dst: &crate::video::FrameBuffer, r: &Window, ox: usize, oy: usize, cols: usize, rows: usize) {
    const RUN: usize = 64;
    let back = layer_back();
    let (cx, cy) = (r.x as isize - ox as isize, r.y as isize - oy as isize);
    let i = dst.info();
    let (mut src, mut under) = ([0u32; RUN], [0u32; RUN]);
    for y in (0..rows).filter(|&y| (0..i.height as isize).contains(&(cy + y as isize))) {
        let mut x = 0;
        while x < cols {
            let n = RUN.min(cols - x);
            for (k, p) in src[..n].iter_mut().enumerate() {
                *p = unsafe { core::ptr::read_unaligned((r.surf + y * r.stride + (x + k) * 4) as *const u32) };
            }
            if src[..n].iter().any(|p| p >> 24 != 0xFF) {
                back(&mut under[..n], r.x + x, r.y + y);
                for (p, u) in src[..n].iter_mut().zip(&under) {
                    *p = mix(*p, *u);
                }
            }
            for (k, p) in src[..n].iter().enumerate() {
                let px = cx + (x + k) as isize;
                if px >= 0 {
                    dst.put_pixel(px as usize, (cy + y as isize) as usize, p & 0xFF_FFFF);
                }
            }
            x += n;
        }
    }
}
/// `p` (straight alpha) over opaque `u`.
#[inline]
pub(super) fn mix(p: u32, u: u32) -> u32 {
    let a = p >> 24;
    let ch = |s: u32| {
        let v = (p >> s & 0xFF) * a + (u >> s & 0xFF) * (255 - a) + 127;
        (v / 255) << s
    };
    ch(16) | ch(8) | ch(0)
}

/// `tests elessar`: the fewest pixels, over `owner`'s layers, that differ inside `(x, y, w, h)` from that box's first one: a
/// card whose words were not drawn answers 0.
#[cfg(feature = "witness")]
pub fn ink(owner: u64, (x, y, w, h): (usize, usize, usize, usize)) -> usize {
    let t = table();
    let mine = t.rows.iter().filter(|r| live(r) && r.presented && r.owner_asid == owner && x + w <= r.w && y + h <= r.h && (y + h) * r.stride <= r.surf_len);
    mine.map(|r| {
        let at = |x: usize, y: usize| unsafe { core::ptr::read_volatile((r.surf + y * r.stride + x * 4) as *const u32) };
        let ground = at(x, y);
        (0..w * h).filter(|i| at(x + i % w, y + i / w) != ground).count()
    })
    .min()
    .unwrap_or(0)
}
/// `tests elessar`: `owner`'s layers on the glass, `(x, y, w, h)`, and how many.
#[cfg(feature = "witness")]
pub fn boxes(owner: u64) -> ([(usize, usize, usize, usize); MAX], usize) {
    let (mut b, mut n) = ([(0, 0, 0, 0); MAX], 0);
    for r in table().rows.iter().filter(|r| live(r) && r.presented && r.owner_asid == owner).take(MAX) {
        b[n] = (r.x, r.y, r.w, r.h);
        n += 1;
    }
    (b, n)
}
/// Layer rows of any program, on the glass or not.
#[cfg(feature = "witness")]
pub fn open_rows() -> usize {
    table().rows.iter().filter(|r| live(r)).count()
}
#[cfg(feature = "witness")]
pub fn restack_take() -> u32 {
    RESTACK.swap(0, AcqRel)
}
/// `tests elessar`: three points of each of `owner`'s layers, the panel's pixel against the layer's own: `(read, wrong)`.
/// Points that are not opaque, and those under the pointer's sprite, are not read.
#[cfg(feature = "witness")]
pub fn readback(owner: u64) -> (usize, usize) {
    let fb = *crate::video::WRITER.lock();
    let sprite = crate::video::cursor::sprite_box();
    let (mut read, mut wrong) = (0, 0);
    let t = table();
    for r in t.rows.iter().filter(|r| live(r) && r.presented && r.owner_asid == owner) {
        for (x, y) in [(r.w / 2, r.h / 10), (r.w / 17, r.h / 2), (r.w - r.w / 17, r.h - r.h / 10)] {
            let (px, py) = (r.x + x, r.y + y);
            let at = y * r.stride + x * 4;
            if at + 4 > r.surf_len || sprite.is_some_and(|b| px >= b.0 && py >= b.1 && px < b.0 + b.2 && py < b.1 + b.3) {
                continue;
            }
            let want = unsafe { core::ptr::read_volatile((r.surf + at) as *const u32) };
            if let (0xFF, Some(got)) = (want >> 24, fb.read_pixel(px, py)) {
                read += 1;
                wrong += ((want ^ got) & 0xFF_FFFF != 0) as usize;
            }
        }
    }
    (read, wrong)
}

/// `tests layers` (S4, both arches), the compositor's own half with no program: a layer over a kernel-minted run, owned by
/// a key no program has. The holder's half (the syscall, the ring, the restack) is `tests elessar`'s.
#[cfg(feature = "witness")]
pub fn selftest() {
    const NOBODY: u64 = 0xF1C;
    let Some((pw, _, top)) = room() else {
        serial_println!(":: LAYERS: reason=no-panel -> FAIL ::");
        return;
    };
    let run = surface::mint(crate::usermem::SLOT_NONE, 64, 48);
    if run == 0 {
        serial_println!(":: LAYERS: reason=no-frames -> FAIL ::");
        return;
    }
    let px = unsafe { core::slice::from_raw_parts_mut(surface::pa_of(run) as *mut u32, 64 * 48) };
    px.fill(0xFF11_2233);
    px[..64 * 8].fill(0); // eight clear rows at the top
    let id = create(NOBODY, run, 0, una_abi::SHELL_BAND_OVERLAY, pw as i32, 0); // asked: off the right edge, over the bar
    let at = |t: &Table| row(t, id).map_or((0, 0, 0, true), |r| (r.x, r.y, r.z, r.presented));
    let (x, y, z, shown) = at(&table());
    let clamp = (x, y) == (pw - 64, top) && z >= Z_LAYER && z < Z_MODAL;
    let whole = [(0, 0, 64, 48)];
    let others = set(id, NOBODY + 1, una_abi::SHELL_BAND_OVERLAY, 0, 0) == una_abi::EINVAL && set_input(id, NOBODY + 1, &whole) == una_abi::EINVAL && set_input(id, NOBODY, &[(0, 0, 65, 48)]) == una_abi::EINVAL;
    let to = |dx: usize, dy: usize| hit(((x + dx) as i32).max(0), ((y + dy) as i32).max(0), WIN_NONE).filter(|h| h.id == id).map(|h| (h.x, h.y));
    let _ = set_input(id, NOBODY, &whole);
    let unseen = !shown && to(20, 20).is_none();
    let _ = present(id);
    let hits = to(20, 20) == Some((20, 20));
    let through = to(20, 3).is_none() && set_input(id, NOBODY, &[(0, 0, 8, 48)]) == 0 && to(20, 20).is_none() && set_input(id, NOBODY, &whole) == 0;
    // A modal row over it takes the point, whichever came first.
    let card = surface::mint(crate::usermem::SLOT_NONE, 64, 48);
    let modal = card != 0 && MODAL_WIN.load(Acquire) == WIN_NONE && {
        let (surf, len, w, h) = surface::publish_as_layer(card);
        let m = overlay_open(surf, len, w, h, x, y);
        let under = to(20, 20) == Some((20, 20));
        set_modal_top(m);
        let over = to(20, 20).is_none();
        clear_modal_top(m);
        close(m);
        under && over && to(20, 20) == Some((20, 20))
    };
    let moved = set(id, NOBODY, una_abi::SHELL_BAND_OVERLAY | MORE, 100, 200) == 0 && at(&table()).0 == x && set(id, NOBODY, una_abi::SHELL_BAND_OVERLAY, 40, 300) == 0 && at(&table()).0 == 40;
    let blend = mix(0xFF11_2233, 0x00AA_BBCC) == 0x0011_2233 && mix(0x00FF_FFFF, 0x0012_3456) == 0x0012_3456 && mix(0x80FF_FFFF, 0) == 0x0080_8080;
    let closed = close_owner(NOBODY) == 1 && !is_layer(id);
    surface::free_run(card);
    surface::free_run(run);
    let w = |b: bool| if b { "ok" } else { "fail" };
    let pass = clamp && others && unseen && hits && through && modal && moved && blend && closed;
    serial_println!(
        ":: LAYERS: clamp={} others={} unseen={} hit={} through={} modal={} held_move={} blend={} closed={} -> {} ::",
        w(clamp), w(others), w(unseen), w(hits), w(through), w(modal), w(moved), w(blend), w(closed), if pass { "PASS" } else { "FAIL" }
    );
}
