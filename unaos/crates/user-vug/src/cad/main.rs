// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGCAD.ELF — "Vug", the UnaOS face of the CAD core (VUGF2 C3; DESIGN §R2.6, §R2.7, §R2.9, §R3.3-§R3.5).
//!
//! CHARTER: Vug (CODEX §2, 3D) — the ring-3 face of `vugface_core` (`View<()>`, LEDGER SR1327 "the UnaOS face"). This
//! program holds NO behaviour of Vug: the order an input reaches the face, the raster, the font, the journal, the
//! save sequence, the title and the close sheet's answers are the core's (`vugface_core::{view, raster, session}`).
//! What lives here is the platform: the window and its blit (`vein_ring3::win`), the input ring mapped onto the core's
//! `Input`, the app menu and the DIALOG2 sheet over the bus, open and save over `vein_ring3::files` (the save is ONE
//! `PATH_W_REPLACE` call), the room arithmetic, and the selftest.
//!
//! Keys: a key press's ring byte is named by keyname_core (KEYNAMECORE, SR1399; no local decode table, R108) through
//! [`key_name`]: a character with no modifier is that one character, a named key is its GTK name (`NAMED[n].1`: 0x7F is
//! `Delete`, keyname_core's meaning), and a chord (any modifier bit: the fold's Ctrl bytes) is dropped. Pointer, wheel,
//! the resolved desktop actions Undo / Redo / Help, resize, the menu (File > Save, Close) and the close sheet work.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use una_abi::{
    input_ev_pack, input_ev_payload, input_ev_type, input_ev_xy, input_ev_xy_payload, BUS_HDR_LEN, BUS_KIND_REPLY, BUS_MAGIC, EAGAIN, INPUT_EV_ACTION,
    INPUT_EV_BUTTON, INPUT_EV_CLOSE_REQ, INPUT_EV_DIALOG_ANSWER, INPUT_EV_KEY_DOWN, INPUT_EV_KEY_UP, INPUT_EV_MENU_PICK, INPUT_EV_MOUSE_ABS, INPUT_EV_WHEEL, INPUT_EV_WIN_RESIZE,
    MRECV_NOWAIT,
};
use vein_ring3::files::{self, Files, Home};
use vein_ring3::sys::{now_ms, sleep_ms, sys, write};
use vein_ring3::win::{argb, Win};
use vugface_core::model::Model;
use vugface_core::raster;
use vugface_core::session::{self, DiskIo, Kind, Session, Then};
use vugface_core::view::{Button, Input, Preset, View, WHEEL_DETENT_DY};

#[global_allocator]
static HEAP: vein_ring3::heap::Heap = vein_ring3::heap::Heap::sbrk();

// The stack the build passed to the linker (`-z stack-size=` and `--defsym=__una_stack_bytes=`, one recipe variable):
// an absolute symbol, so its ADDRESS is its value (DESIGN §R3.4). The program holds no literal for it. It is read with
// an ABSOLUTE-address instruction, not `addr_of!`: the code sits at the ELF window (0x100_0020_0000 on x86,
// 0x78_4020_0000 on aarch64) and the symbol near 0, out of reach of the PC-relative forms the compiler emits for an
// extern static (rust-lld: R_X86_64_REX_GOTPCRELX out of range, measured on the first x86 link of this bin).

/// The menu ids (APPMENU): File's title and its two rows.
const MENU_FILE: u32 = 10;
const MENU_SAVE: u32 = 1;
const MENU_CLOSE: u32 = 3;
/// The resolved desktop actions this face reads (`INPUT_EV_ACTION` discriminants, clipboard.rs `action_code`).
const ACTION_UNDO: u8 = 51;
const ACTION_REDO: u8 = 52;
const ACTION_HELP: u8 = 53;

/// The name the core reads for ring byte `b` (`Input::Key`), from keyname_core alone: `Key::Char(c)` with modifiers 0 is
/// the one character, `Key::Named(n)` is its `NAMED` row's GTK name; a byte with any modifier, or one no key delivers, is
/// `None` (dropped). `buf` holds the character's UTF-8.
fn key_name(b: u8, buf: &mut [u8; 4]) -> Option<&str> {
    match keyname_core::ring_key(b)? {
        (keyname_core::Key::Char(c), 0) => Some(c.encode_utf8(buf)),
        (keyname_core::Key::Named(n), 0) => keyname_core::NAMED.iter().find(|r| r.0 == n).map(|r| r.1),
        _ => None,
    }
}

fn exit(code: u64) -> ! {
    sys(una_abi::SYS_EXIT, code, 0, 0, 0);
    loop {
        sleep_ms(1000);
    }
}

fn line(s: &str) {
    write(s.as_bytes());
    write(b"\n");
}

// ---- room (DESIGN §R2.3): the window's end less the stack, the guard and the break ----

#[cfg(target_arch = "x86_64")]
fn stack_bytes() -> u64 {
    let v: u64;
    // SAFETY: loads a link-time constant into a register; no memory is touched.
    unsafe { core::arch::asm!("movabs {}, offset __una_stack_bytes", out(reg) v, options(nomem, nostack, preserves_flags)) };
    v
}
#[cfg(target_arch = "aarch64")]
fn stack_bytes() -> u64 {
    let v: u64;
    // SAFETY: as the x86 form: four moves of the symbol's absolute value, no memory touched.
    unsafe {
        core::arch::asm!(
            "movz {0}, #:abs_g3:__una_stack_bytes",
            "movk {0}, #:abs_g2_nc:__una_stack_bytes",
            "movk {0}, #:abs_g1_nc:__una_stack_bytes",
            "movk {0}, #:abs_g0_nc:__una_stack_bytes",
            out(reg) v,
            options(nomem, nostack, preserves_flags),
        )
    };
    v
}

fn brk() -> u64 {
    sys(una_abi::SYS_SBRK, 0, 0, 0, 0).max(0) as u64
}

/// Bytes the heap can still grow by inside the ELF window (0 when the window base is unknown).
fn room() -> u64 {
    // VUGF2 review condition 7: the ELF window's top is the arch's own constant (USER_XWIN_VA_X86 / _ARM through
    // `una_abi::USER_XWIN_VA`), not the window landmark plus an offset (on aarch64 the landmark is not the window base).
    let top = una_abi::USER_XWIN_VA + una_abi::USER_WINDOW_BYTES;
    top.saturating_sub(stack_bytes()).saturating_sub(4096).saturating_sub(brk())
}

/// What one allocation of `n` bytes can need of the room: its class, and the heap's grow rule (heap.rs `take`).
fn need(n: u64) -> u64 {
    let c = n.max(16).next_power_of_two();
    (c + c.min(4096)).max(64 * 1024)
}

/// The face's frame and projection buffers at `w` x `h`, pre-flighted: `Err` the corner line.
fn preflight_frame(w: u32, h: u32, verts: usize) -> Result<(), String> {
    let px = w as u64 * h as u64;
    let want = 3 * need(4 * px) + need(16 * verts as u64);
    let r = room();
    if want > r { Err(format!("NO ROOM: {want} B NEEDED, {r} B FREE")) } else { Ok(()) }
}

// ---- the disk: ONE replace call, its sentence ----

struct UnaDisk {
    f: Files,
    /// The kernel's answer to the last replace (the selftest reads it; nothing else is asked of the kernel).
    last: i64,
}

fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl DiskIo for UnaDisk {
    fn exists(&self, path: &str) -> bool {
        files::stat(path.as_bytes()).is_ok()
    }
    fn replace(&mut self, path: &str, bytes: &[u8]) -> Result<String, String> {
        let s = files::replace(self.f, path.as_bytes(), bytes);
        let said = files::save_sentence(s, leaf(path));
        let code = match s {
            files::Save::Saved { plain, dropped } => (dropped as i64) << 1 | plain as i64,
            files::Save::InDoubt => una_abi::PATH_REPLACE_IN_DOUBT,
            files::Save::BadName => una_abi::EINVAL,
            files::Save::Errno(e) => e,
        };
        self.last = code;
        line(&format!("[vugcad] save path={path} bytes={} -> {code} said=\"{}\"", bytes.len(), match &said { Ok(t) | Err(t) => t }));
        said
    }
}

// ---- the app ----

/// What a sheet up on the window is asking about.
#[derive(Clone, Debug, PartialEq)]
enum Ask {
    Close,
    Open(String),
}

struct App {
    view: View<()>,
    model: Model,
    s: Session,
    win: Win,
    disk: UnaDisk,
    /// The pointer (window px) and the button mask the ring last reported.
    ptr: (f64, f64),
    buttons: u8,
    /// The sheet up, its token.
    asking: Option<(u8, Ask)>,
    token: u8,
    hold: bool,
    /// The ring byte of the last KEY_DOWN with no KEY_UP since (0 = none): a second KEY_DOWN of the same byte is the
    /// kernel's typematic repeat (sched.rs:8422; a repeat sends no KEY_UP between).
    key_held: u8,
}

/// What one ring event asks of the loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The frame must be redrawn (or not).
    Redraw(bool),
    /// The program ends now.
    Exit,
}

impl App {
    /// A text field holds the keys (the row edit, the edge tool's value, a pull's distance, a dimension's value): there a
    /// held BackSpace keeps repeating.
    fn typing(&self) -> bool {
        let d = &self.view.design;
        d.journal.edit.is_some() || self.view.fillet.is_some() || d.pull.is_some() || d.face.as_ref().is_some_and(|f| f.edit.is_some())
    }

    fn granted(&self) -> (u32, u32) {
        (self.win.row.w, self.win.row.h)
    }

    /// One packed ring word through the face (the loop's own decode; the selftest feeds the same fn).
    fn on_event(&mut self, ev: u64) -> Step {
        let p = input_ev_payload(ev);
        let m = &self.model;
        match input_ev_type(ev) {
            INPUT_EV_MOUSE_ABS => {
                let (x, y) = input_ev_xy(p);
                self.ptr = (x as f64, y as f64);
                Step::Redraw(self.view.input(m, Input::Move { x: self.ptr.0, y: self.ptr.1 }))
            }
            INPUT_EV_BUTTON => {
                let (now, was) = (p as u8, self.buttons);
                self.buttons = now;
                let mut r = false;
                for i in 0..8u8 {
                    let bit = 1u8 << i;
                    if now & bit != 0 && was & bit == 0 && self.asking.is_some() {
                        // VUGF2 review 4 item 2: no press reaches the document while its close question is pending
                    } else if now & bit != 0 && was & bit == 0 {
                        if let Some(b) = Button::from_wire(i) {
                            r |= self.view.input(m, Input::Press { button: b, mods: 0, x: self.ptr.0, y: self.ptr.1 });
                        }
                    } else if now & bit == 0 && was & bit != 0 && Button::from_wire(i).is_some() {
                        r |= self.view.input(m, Input::Release { x: self.ptr.0, y: self.ptr.1 });
                    }
                }
                Step::Redraw(r)
            }
            INPUT_EV_WHEEL => {
                let d = p as u8 as i8; // the HID wheel byte, sign-extended: + is away from the person
                Step::Redraw(self.view.input(m, Input::Wheel { dy: -(d as f64) * WHEEL_DETENT_DY }))
            }
            INPUT_EV_KEY_UP => {
                if p as u8 == self.key_held {
                    self.key_held = 0;
                }
                Step::Redraw(false)
            }
            INPUT_EV_KEY_DOWN => {
                let b = p as u8;
                let repeat = b == self.key_held;
                self.key_held = b;
                if self.asking.is_some() {
                    return Step::Redraw(false); // VUGF2 review 4 item 2: the close question pending (shown or queued): no key edits the document
                }
                // VUGF2 review 4 item 1: a HELD Delete / BackSpace (a repeat: no KEY_UP since the press) is dropped while the
                // tree panel's row or a sketch entity is the target, so holding it deletes one row, not row after row with
                // their dependants; a text field keeps BackSpace's repeat.
                if repeat && (b == 0x7F || (b == 0x08 && !self.typing())) {
                    return Step::Redraw(false);
                }
                let mut buf = [0u8; 4];
                match key_name(b, &mut buf) {
                    Some(k) => Step::Redraw(self.view.input(m, Input::Key(k))),
                    None => Step::Redraw(false), // a chord (modifiers != 0) or a byte no key delivers
                }
            }
            INPUT_EV_ACTION => {
                let k = match p as u8 {
                    ACTION_UNDO | ACTION_REDO if self.asking.is_some() => return Step::Redraw(false), // VUGF2 review 4 item 2
                    ACTION_UNDO => "u",
                    ACTION_REDO => "U",
                    ACTION_HELP => "?",
                    _ => return Step::Redraw(false),
                };
                Step::Redraw(self.view.input(m, Input::Key(k)))
            }
            INPUT_EV_WIN_RESIZE => {
                let (gw, gh) = self.granted();
                let (w, h) = (((p >> 16) as u32 & 0xFFFF).min(gw), (p as u32 & 0xFFFF).min(gh));
                self.view.input(m, Input::Resize { w, h });
                Step::Redraw(true)
            }
            INPUT_EV_MENU_PICK => match p as u32 {
                MENU_SAVE => {
                    let _ = self.s.save(&mut self.view.design.journal, &mut self.disk);
                    Step::Redraw(true)
                }
                MENU_CLOSE => self.close(Ask::Close),
                _ => Step::Redraw(false),
            },
            INPUT_EV_CLOSE_REQ => self.close(Ask::Close),
            INPUT_EV_DIALOG_ANSWER => self.answer(((p >> 8) & 0xFF) as u8, (p & 0xFF) as usize),
            _ => Step::Redraw(false), // REL motion (an ABS follows), CHAR (>= U+0080: not keyname_core's table), and every other kind
        }
    }

    /// A close (or an open over a dirty document): clean proceeds; dirty raises the core's sheet.
    fn close(&mut self, what: Ask) -> Step {
        let dirty = Session::must_ask(&self.view.design.journal);
        if !dirty {
            line(&format!("[vugcad] close dirty=0 -> {}", if what == Ask::Close { "exit" } else { "open" }));
            return self.proceed(what);
        }
        if self.asking.is_some() {
            return Step::Redraw(false); // one sheet at a time; the one up answers
        }
        self.token = self.token.wrapping_add(1);
        let r = match sheet_body(self.token, &self.s.name) {
            Some(body) => vein_ring3::bus::ask(una_abi::BUS_VERB_SHEET, &body, &mut []).map(|_| 0).unwrap_or_else(|e| e),
            None => una_abi::EINVAL,
        };
        line(&format!("[vugcad] close dirty=1 -> sheet token={} r={r}", self.token));
        if r == 0 {
            self.asking = Some((self.token, what));
        } else {
            // No sheet could be raised (no window system): the document is kept, the corner says why.
            self.view.design.journal.disk = Some(Err(format!("Not closed: {} has unsaved changes.", self.s.name)));
        }
        Step::Redraw(true)
    }

    fn answer(&mut self, token: u8, button: usize) -> Step {
        let Some((t, what)) = self.asking.clone() else { return Step::Redraw(false) };
        if t != token {
            return Step::Redraw(false);
        }
        self.asking = None;
        let then = self.s.answer(&mut self.view.design.journal, button, &mut self.disk);
        line(&format!("[vugcad] sheet token={token} answer={button} -> {}", if then == Then::Proceed { "proceed" } else { "stay" }));
        match then {
            Then::Proceed => self.proceed(what),
            Then::Stay => {
                if self.hold {
                    sleep_ms(4000);
                    line(":: VUGCAD: closehold alive after_cancel_ms=4000 ::");
                }
                Step::Redraw(true)
            }
        }
    }

    fn proceed(&mut self, what: Ask) -> Step {
        match what {
            Ask::Close => Step::Exit,
            Ask::Open(p) => {
                self.open(&p);
                Step::Redraw(true)
            }
        }
    }

    /// Open `path` over this window (DESIGN §R2.11): a .vug document as itself, a mesh with its document beside it,
    /// a missing file as a NEW document targeted there; a photo or an unknown kind is refused by name.
    fn open(&mut self, path: &str) {
        let size = (self.view.size.0, self.view.size.1);
        let name = leaf(path).to_string();
        let kind = session::kind_of(path);
        let opened: Result<(View<()>, Model, Option<String>), String> = match (kind, files::read_whole(path.as_bytes(), usize::MAX)) {
            (Kind::Doc, Ok(b)) => core::str::from_utf8(&b)
                .map_err(|_| format!("{name}: not text"))
                .and_then(|t| doc_core::read(t).map_err(|r| format!("{name}: line {}: {:?}", r.line, r.what)))
                .and_then(|d| session::open_doc::<()>(d, size, Preset::Una).map_err(|e| format!("{name}: {e}")))
                .map(|(v, m)| (v, m, Some(path.to_string()))),
            (Kind::Mesh, Ok(b)) => {
                let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
                vugface_core::model::mesh_from_bytes(path, &ext, &b)
                    .and_then(Model::from_mesh)
                    .map(|m| (View::new(&m, size, Preset::Una), m, Some(session::save_target(path))))
                    .map_err(|e| format!("{name}: {e}"))
            }
            (Kind::Doc, Err(una_abi::ENOENT)) => session::open_doc::<()>(doc_core::Doc::new(doc_core::Tol::DEFAULT), size, Preset::Una)
                .map(|(v, m)| (v, m, Some(path.to_string()))),
            (Kind::Photo, _) => Err(String::from("PHOTO: NOT ON THIS FACE")),
            (_, Err(e)) => Err(format!("{name}: cannot be read (error {e})")),
            (Kind::Other, Ok(_)) => Err(format!("{name}: not a Vug document or a mesh")),
        };
        match opened {
            Ok((v, m, target)) => {
                let claimed = kind == Kind::Doc; // a .vug is the face's own; a mesh's document beside it is not yet
                self.view = v;
                self.model = m;
                self.s = Session { name: leaf(target.as_deref().unwrap_or(path)).to_string(), target, claimed };
                line(&format!("[vugcad] open path={path} -> ok title=\"{}\"", self.s.title(&self.view.design.journal)));
            }
            Err(e) => {
                line(&format!("[vugcad] open path={path} -> refused \"{e}\""));
                self.view.design.journal.disk = Some(Err(e));
            }
        }
    }

    /// Render, blit, present. A frame the room cannot hold is refused on the corner, the document untouched.
    fn draw(&mut self) {
        let verts = self.view.design.shown().map_or(self.model.triangle_count() * 3, |m| m.triangle_count() * 3);
        if let Err(e) = preflight_frame(self.view.size.0, self.view.size.1, verts) {
            line(&format!("[vugcad] refused cause=room \"{e}\""));
            return;
        }
        let f = raster::render(&self.model, &self.view);
        self.win.present_rgba(&f.rgba, f.width, f.height);
    }

    /// The program's mailbox: a running instance's launch argument (OPEN_ARG) opens it, asking first when dirty.
    fn mail(&mut self) -> bool {
        let mut rx = [0u8; una_abi::BUS_FRAME_MAX];
        let mut r = false;
        loop {
            let n = una_abi::mbox_recv(&mut rx, MRECV_NOWAIT, vein_ring3::bus::keep(), sys);
            if n < BUS_HDR_LEN as i64 {
                return r;
            }
            if rx[0..4] != BUS_MAGIC || rx[5] != BUS_KIND_REPLY || rx[6] != una_abi::BUS_VERB_OPEN_ARG {
                continue;
            }
            let blen = u32::from_le_bytes([rx[48], rx[49], rx[50], rx[51]]) as usize;
            let body = &rx[BUS_HDR_LEN..(BUS_HDR_LEN + blen).min(n as usize)];
            if let Ok(p) = core::str::from_utf8(body) {
                if p.starts_with('/') {
                    let p = p.to_string();
                    r |= self.close(Ask::Open(p)) != Step::Redraw(false);
                }
            }
        }
    }
}

/// The close sheet's DIALOG2 body for `name` (VUGF2 review condition 9): sized from the bus frame (`BUS_FRAME_MAX` less
/// the header) and what `bus::ask` sends (`vein_ring3::bus::BODY_MAX`); a name too long for it is cut at a character
/// boundary and marked with ASCII "..." (VUGF2 C3), so a long file name still raises the sheet instead of a refusal. `None` only
/// when even an empty name cannot fit.
fn sheet_body(token: u8, name: &str) -> Option<Vec<u8>> {
    let cap = (una_abi::BUS_FRAME_MAX - una_abi::BUS_HDR_LEN).min(vein_ring3::bus::BODY_MAX);
    let btns: [&[u8]; 3] = [session::SHEET_BUTTONS[0].as_bytes(), session::SHEET_BUTTONS[1].as_bytes(), session::SHEET_BUTTONS[2].as_bytes()];
    let mut out = alloc::vec![0u8; cap];
    let mut cut = name.len();
    loop {
        let shown = if cut == name.len() { String::from(name) } else { format!("{}...", &name[..cut]) };
        if let Some(n) = una_abi::dialog_body(token, session::sheet_text(&shown).as_bytes(), b"", &btns, &mut out) {
            out.truncate(n);
            return Some(out);
        }
        if cut == 0 {
            return None;
        }
        cut -= 1;
        while !name.is_char_boundary(cut) {
            cut -= 1;
        }
    }
}

/// APPMENU: File > Save, Close.
fn publish_menu() -> i64 {
    let items = [
        una_abi::MenuWireItem::new(MENU_FILE, 0, una_abi::MENU_FLAG_SUBMENU, b"File"),
        una_abi::MenuWireItem::new(MENU_SAVE, MENU_FILE, 0, b"Save"),
        una_abi::MenuWireItem::new(MENU_CLOSE, MENU_FILE, 0, b"Close"),
    ];
    let mut body = Vec::with_capacity(una_abi::MENU_HDR_LEN + items.len() * una_abi::MENU_ITEM_LEN);
    body.extend_from_slice(&[una_abi::MENU_WIRE_VERSION, items.len() as u8, 0, 0]);
    for it in &items {
        body.extend_from_slice(&it.to_bytes());
    }
    vein_ring3::bus::ask(una_abi::BUS_VERB_MENU_PUBLISH, &body, &mut []).map(|_| 0).unwrap_or_else(|e| e)
}

// ---- the selftest (DESIGN §R2.9 legs, §R3.3 leg 6; §C-K1 C7 without K1) ----

fn selftest(app: &mut App, t0: u64, base_brk: u64) -> u64 {
    let mut fails = 0u32;
    let mut skips = 0u32;
    let mut out = String::from(":: VUGCAD: selftest");
    let (w, h) = app.granted();
    out += &format!(" geom={w}x{h} stride={}", app.win.row.stride);
    // 2. open: POCKET through the reader and the core's open, at the granted size.
    let opened = doc_core::read(vugface_core::fixtures::POCKET).map_err(|r| format!("{:?}", r.what)).and_then(|d| session::open_doc::<()>(d, (w, h), Preset::Una));
    let vol = match opened {
        Ok((v, m)) => {
            app.view = v;
            app.model = m;
            app.s = Session { target: None, claimed: false, name: String::from("vugcad-selftest.vug") };
            app.view.design.body.as_ref().and_then(|b| b.volume().ok()).unwrap_or(f64::NAN)
        }
        Err(_) => f64::NAN,
    };
    let want = 12000.0 - 100.0 * core::f64::consts::PI;
    let vol_ok = libm_abs(vol - want) <= 1e-9 * want;
    fails += !vol_ok as u32;
    out += &format!(" open={} vol={vol:.9}", if vol_ok { "ok" } else { "wrong" });
    // 3. blit: render, present, read EVERY pixel back.
    let f = raster::render(&app.model, &app.view);
    app.win.present_rgba(&f.rgba, f.width, f.height);
    let bg = raster::rgba(raster::BACKGROUND);
    let bgw = argb(bg[0], bg[1], bg[2]);
    let (mut bad, mut drawn) = (0u32, 0u32);
    for y in 0..f.height.min(h) {
        for x in 0..f.width.min(w) {
            let i = ((y * f.width + x) * 4) as usize;
            let want = argb(f.rgba[i], f.rgba[i + 1], f.rgba[i + 2]);
            let got = app.win.read_pixel(x, y);
            bad += (got != want) as u32;
            drawn += (got != bgw) as u32;
        }
    }
    let blit_ok = bad == 0 && drawn > 0;
    fails += !blit_ok as u32;
    out += &if blit_ok { format!(" blit=ok drawn={drawn}") } else { format!(" blit=differs({bad}) drawn={drawn}") };
    // 4. wheel: through the loop's own decode; one detent away must bring the eye closer, one toward farther.
    let (cx, cy) = ((w / 2) as i16, (h / 2) as i16);
    app.on_event(input_ev_pack(INPUT_EV_MOUSE_ABS, input_ev_xy_payload(cx as i32, cy as i32)));
    let centre = |a: &App| a.view.design.shown().map(|m| m.centre()).unwrap_or([0.0; 3]);
    let dist = |a: &App| {
        let c = centre(a);
        let e = a.view.camera.eye;
        libm_sqrt(((e.x - c[0]) * (e.x - c[0]) + (e.y - c[1]) * (e.y - c[1]) + (e.z - c[2]) * (e.z - c[2])) as f64)
    };
    let d0 = dist(app);
    app.on_event(input_ev_pack(INPUT_EV_WHEEL, 0x01));
    let d1 = dist(app);
    app.on_event(input_ev_pack(INPUT_EV_WHEEL, 0xFF));
    let d2 = dist(app);
    let wheel_ok = d1 < d0 && d2 > d1;
    fails += !wheel_ok as u32;
    out += &format!(" wheel={}({d0:.3},{d1:.3},{d2:.3})", if wheel_ok { "ok" } else { "wrong-way" });
    // 5. pick: a bit-0 click at the centre picks the body's top face. Then the typed keys through the loop's own decode:
    //    `t` (0x74) shows the tree panel and a second `t` hides it; Ctrl+t (0x14, a chord) is dropped and changes nothing.
    if let Some(m) = app.view.design.shown() {
        app.view.home(&m);
    }
    let shown = app.view.design.shown();
    let hit = shown.as_deref().and_then(|m| app.view.hit(m, cx as f64, cy as f64));
    app.on_event(input_ev_pack(INPUT_EV_MOUSE_ABS, input_ev_xy_payload(cx as i32, cy as i32)));
    app.on_event(input_ev_pack(INPUT_EV_BUTTON, 1));
    app.on_event(input_ev_pack(INPUT_EV_BUTTON, 0));
    let pick_ok = matches!(hit, Some((p, t)) if libm_abs(p.z as f64 - 10.0) < 1e-3 && app.view.picked == Some(t));
    fails += !pick_ok as u32;
    out += &match hit {
        Some((p, _)) => format!(" pick={}(z={:.4})", if pick_ok { "ok" } else { "wrong" }, p.z),
        None => String::from(" pick=wrong(no-hit)"),
    };
    let p0 = app.view.design.journal.panel;
    app.on_event(input_ev_pack(INPUT_EV_KEY_DOWN, b't' as u64));
    let p1 = app.view.design.journal.panel;
    app.on_event(input_ev_pack(INPUT_EV_KEY_DOWN, 0x14));
    let p2 = app.view.design.journal.panel;
    app.on_event(input_ev_pack(INPUT_EV_KEY_DOWN, b't' as u64));
    let p3 = app.view.design.journal.panel;
    let keys_ok = p1 != p0 && p2 == p1 && p3 == p0;
    fails += !keys_ok as u32;
    out += &format!(" keys={}(t={}{}{}{})", if keys_ok { "ok" } else { "wrong" }, p0 as u8, p1 as u8, p2 as u8, p3 as u8);
    // 6. save: ONE replace through the core's save. Without K1 the kernel answers -EINVAL: a named SKIP that must
    //    have seen -EINVAL and the "cannot save yet" sentence; any other answer without a landed save is FAIL.
    let mut home = Home { b: [0; 256], n: 0 };
    let surf = files::probe(&mut home);
    app.disk.f = surf;
    match surf {
        Files::Path => {
            let target = format!("{}/vugcad-selftest.vug", core::str::from_utf8(&home.b[..home.n]).unwrap_or(""));
            app.s.target = Some(target.clone());
            app.s.claimed = true;
            app.view.design.journal.doc.stmts.pop(); // an edit, so the save has a change to write
            let r = app.s.save(&mut app.view.design.journal, &mut app.disk);
            let said = match &app.view.design.journal.disk {
                Some(Ok(t)) | Some(Err(t)) => t.clone(),
                None => String::new(),
            };
            let no_k1 = app.disk.last == una_abi::EINVAL && said.starts_with("This system cannot save yet.");
            if r.is_err() && no_k1 {
                skips += 1;
                out += &format!(" save=skip(no-K1 einval={} said=\"{said}\")", una_abi::EINVAL);
            } else if r.is_ok() {
                // K1 is in: read back, compare, unlink, absent.
                let back = files::read_whole(target.as_bytes(), usize::MAX);
                let text = app.view.design.journal.save_text();
                let same = back.as_deref() == Ok(text.as_bytes());
                let gone = files::unlink(target.as_bytes()) == 0 && files::stat(target.as_bytes()).is_err();
                fails += !(same && gone) as u32;
                out += &format!(" save={}", if same && gone { "ok" } else { "read-back-differs" });
            } else {
                fails += 1;
                out += &format!(" save=fail(said=\"{said}\")");
            }
        }
        Files::Open => {
            skips += 1;
            out += " save=skip(open-surface)";
        }
        Files::None(e) => {
            skips += 1;
            out += &format!(" save=skip(no-surface:{e})");
        }
    }
    // 7. heap: the footprint is the break, the peak is the size classes'.
    out += &format!(" foot={} peak={} stack={} ms={}", brk().saturating_sub(base_brk), HEAP.usage().1, stack_bytes(), now_ms().saturating_sub(t0));
    let (verdict, code) = if fails > 0 { ("FAIL", 1) } else if skips > 0 { ("SKIP", 2) } else { ("PASS", 0) };
    out += &format!(" -> {verdict} ::");
    line(&out);
    code
}

fn libm_abs(x: f64) -> f64 {
    if x < 0.0 { -x } else { x }
}

fn libm_sqrt(x: f64) -> f64 {
    // Newton on f64 (the core's libm is not this crate's dependency); exact enough for a distance compare.
    if !(x > 0.0) {
        return 0.0;
    }
    let mut r = if x > 1.0 { x } else { 1.0 };
    for _ in 0..64 {
        r = 0.5 * (r + x / r);
    }
    r
}

#[no_mangle]
#[link_section = ".text.entry"]
pub extern "C" fn _start() -> ! {
    let _ = &APP_NOTE;
    let base_brk = brk();
    let t0 = now_ms();
    let arg1 = una_abi::args().and_then(|a| a.get(1)).and_then(|b| core::str::from_utf8(b).ok());
    let win = match Win::create(session::OPEN_SIZE) {
        Ok(w) => w,
        Err(e) => {
            line(&format!(":: VUGCAD: no window ({e:?}) ::"));
            exit(1)
        }
    };
    line(&format!("[vugcad] window id={} geom={}x{} stride={} room={} stack={}", win.id, win.row.w, win.row.h, win.row.stride, room(), stack_bytes()));
    let size = (win.row.w, win.row.h);
    let ground = session::ground().unwrap_or_else(|_| exit(1));
    let mut home = Home { b: [0; 256], n: 0 };
    let surf = files::probe(&mut home);
    let mut app = App {
        view: View::new(&ground, size, Preset::Una),
        model: ground,
        s: Session { target: None, claimed: false, name: String::from("Untitled") },
        win,
        disk: UnaDisk { f: surf, last: 0 },
        ptr: (0.0, 0.0),
        buttons: 0,
        asking: None,
        token: { let t = now_ms(); (t ^ (t >> 8) ^ (t >> 16)) as u8 }, // VUGF2 review condition 1: a first token salted by the clock (SYS_GETPID is aarch64-only), so a stale answer to a previous tenant's sheet does not match this one
        hold: false,
        key_held: 0,
    };
    if arg1 == Some("--selftest") {
        let code = selftest(&mut app, t0, base_brk);
        exit(code);
    }
    let m = publish_menu();
    line(&format!("[vugcad] menu publish -> {m}"));
    match arg1 {
        Some("--closehold") => {
            // K2's gate leg 3: POCKET with an unsaved edit, so a close request raises the sheet.
            if let Ok((v, mdl)) = doc_core::read(vugface_core::fixtures::POCKET).map_err(|_| String::new()).and_then(|d| session::open_doc::<()>(d, size, Preset::Una)) {
                app.view = v;
                app.model = mdl;
            }
            app.s.name = String::from("pocket.vug");
            app.view.design.journal.doc.stmts.pop();
            app.hold = true;
            line(&format!(":: VUGCAD: closehold ready dirty={} ::", Session::must_ask(&app.view.design.journal) as u8));
        }
        Some(p) => app.open(p),
        None => {}
    }
    let mut redraw = true;
    loop {
        if redraw {
            app.draw();
            redraw = false;
        }
        // Park until the ring MAY be non-empty (dequeues nothing), then drain it to -EAGAIN; the mailbox after.
        if sys(una_abi::SYS_INPUT_WAIT, 0, 0, 0, 0) < 0 {
            sleep_ms(16); // VUGF2 review condition 8: a refused wait (-EINVAL off a private slot) must not spin the loop
        }
        loop {
            let ev = sys(una_abi::SYS_INPUT_POLL, 0, 0, 0, 0);
            if ev == EAGAIN || ev < 0 {
                break;
            }
            match app.on_event(ev as u64) {
                Step::Exit => {
                    line("[vugcad] exit 0");
                    exit(0)
                }
                Step::Redraw(r) => redraw |= r,
            }
        }
        redraw |= app.mail();
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    // The session ends named on the wire (the refusal strip of DESIGN §R2.3 is owed; a second panic cannot reach here
    // twice: the exit below never returns).
    let msg = info.message().as_str().unwrap_or("panic");
    write(b"[vugcad] refused cause=panic msg=\"");
    write(msg.as_bytes());
    write(b"\"\n");
    exit(3)
}

/// EXECNAME (B322, R82): the launch declaration — it opens a window, so a bare `vugcad` detaches like `bg`.
#[used]
#[link_section = ".note.unaos.app"]
static APP_NOTE: una_abi::AppNote = una_abi::AppNote::new(una_abi::APP_FLAG_WINDOWED);
