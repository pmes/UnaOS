// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD4 (B356) — LAZY execve images for the Linux ABI shim (the compatibility box, as SELFBUILD3's `vm.rs`).
//!
//! Before this arc `linux` and `execve` read the WHOLE ELF into the kernel heap (128 MiB cap) and copied every segment
//! into eagerly allocated pages. Now only the image's head (the ELF header and the program-header table) is read, and
//! each `PT_LOAD` becomes VMAs — the SELFBUILD3 fault hook pages the image in from the file on first touch:
//!
//! * a page wholly inside ONE segment's file bytes = a MAP_PRIVATE file VMA at that segment's offset (lazy);
//! * a page wholly past a segment's file bytes (its .bss) = an anonymous VMA (lazy, zero);
//! * every other page — the page holding a segment's first byte when the segment does not start on a page, the page
//!   holding the .data tail and the .bss head (the file bytes past `p_filesz` there are other sections, never .bss), or a
//!   page two segments share — is EAGER: allocated now and filled with exactly the segments' file bytes.
//!
//! The image window stays `0x10000..64 MiB` (WINDOW2; was 16 MiB) in PML4[0] (checked to be free RAM, never the kernel or its heap; a static-PIE
//! is placed at `elf::PIE_BASE` in PML4[2] instead); until a page is
//! touched the process's tables there are the kernel's identity map (present, not USER), which the fault hook treats as
//! not-present for a VMA page. Pages already USER there would be someone else's: the load refuses them.

use super::{elf, AddrSpace, PAGE};
use super::vm::Vma;
use alloc::string::String;
use core::sync::atomic::{AtomicU64, Ordering};

/// The head read at exec: enough for the ELF header and a program-header table that starts in the first page.
const HEAD: u64 = 4096;
/// A program-header table further in is read up to here.
const HEAD_MAX: u64 = 65536;

// ---- counters (the `tests selfbuild4` exec line; the LAST image loaded) ----
pub static LAZY_EXECS: AtomicU64 = AtomicU64::new(0);
pub static LAST_FILE_BYTES: AtomicU64 = AtomicU64::new(0);
pub static LAST_READ_BYTES: AtomicU64 = AtomicU64::new(0);
pub static LAST_LAZY_PAGES: AtomicU64 = AtomicU64::new(0);
pub static LAST_EAGER_PAGES: AtomicU64 = AtomicU64::new(0);
pub static LAST_VMAS: AtomicU64 = AtomicU64::new(0);

/// An image ready to load: its VFS path, the plan, the file size and the head bytes read.
pub struct Image {
    pub full: String,
    /// PATHAUTH3 R2.4 (SR10269): the image object, bound (and read-authorized) before anything was torn down.
    pub pin: crate::fs::openobj::ObjRef,
    pub plan: elf::Plan,
    pub size: u64,
    pub read: u64,
}

/// PATHAUTH3 R2.4 (SR10269): bind the image object at VFS path `full` for `who` — read-authorized, pinned. Run before
/// anything of the calling process is torn down. `-ENOENT` absent, `-EACCES` refused (a Doubt too), `-EIO` otherwise.
pub fn bind(full: &str, who: &str) -> Result<crate::fs::openobj::ObjRef, i64> {
    use crate::fs::vfs::VfsError;
    // Review c10cdcc19 C3 (SR10269): an absent image where the caller may not look answers -EACCES, as the open door
    // does (`hide_absent`): execve of a guessed name in another person's home does not tell present from absent.
    super::sys::pin(|| crate::fs::openobj::open_obj(full, true, false, who)).map_err(|e| match e {
        VfsError::NoSuchPath => super::sys::hide(full, who, -2),
        VfsError::Denied => -13,
        VfsError::Backend(crate::fs::vfs::BUSY) => -11, // SR10299
        _ => -5,
    })
}

/// The first line of the script `pin`: the program that runs it and its one argument. `None` = not a script. As Linux: 256 bytes are
/// looked at, a longer line or one that names nothing is -ENOEXEC.
pub fn script(pin: &crate::fs::openobj::ObjRef) -> Result<Option<(String, Option<String>)>, i64> {
    const LOOK: usize = 256;
    let head = super::sys::pin(|| crate::fs::openobj::read_obj(pin, 0, LOOK)).map_err(|e| super::sys::errno(e, -5))?;
    let Some(line) = head.strip_prefix(b"#!") else { return Ok(None) };
    let end = match line.iter().position(|&c| c == b'\n') {
        Some(i) => i,
        None if head.len() < LOOK => line.len(),
        None => return Err(-8),
    };
    let line = core::str::from_utf8(&line[..end]).map_err(|_| -8i64)?.trim_matches([' ', '\t']);
    let (interp, arg) = line.split_once([' ', '\t']).map_or((line, ""), |(i, a)| (i, a.trim_start_matches([' ', '\t'])));
    if interp.is_empty() || interp.contains('\0') {
        return Err(-8);
    }
    Ok(Some((String::from(interp), (!arg.is_empty()).then(|| String::from(arg)))))
}

/// Read the head of the bound image `pin` only, parse it. Errors read as `read_image`'s did (`-ENOENT`, `-EISDIR`,
/// `-E2BIG`, `-EIO`). PATHAUTH3 R2.4: every byte comes from the pinned object, never the name.
pub fn image(pin: &crate::fs::openobj::ObjRef) -> Result<Image, String> {
    let full = pin.path.clone();
    let (dir, size, _) = super::sys::pin(|| crate::fs::openobj::stat_obj(pin)).map_err(|e| match super::sys::look_errno(e) {
        -2 => alloc::format!("{}: no such file or not readable (-ENOENT)", full),
        -11 => alloc::format!("{}: {} (-EAGAIN)", full, crate::fs::vfs::BUSY_WORDS),
        _ => alloc::format!("{}: read failed (-EIO)", full),
    })?;
    if dir {
        return Err(alloc::format!("{}: is a directory (-EISDIR)", full));
    }
    let st = Sized { size };
    if st.size < 64 {
        return Err(alloc::format!("{}: size {} out of range (-E2BIG)", full, st.size));
    }
    let mut want = st.size.min(HEAD);
    let mut head = super::sys::pin(|| crate::fs::openobj::read_obj(pin, 0, want as usize)).map_err(|_| alloc::format!("{}: read failed (-EIO)", full))?;
    if (head.len() as u64) != want {
        return Err(alloc::format!("{}: short read (-EIO)", full));
    }
    // A program-header table past the first page: read up to its end (bounded).
    if head.len() >= 64 {
        let phoff = u64::from_le_bytes(head[32..40].try_into().unwrap_or([0; 8]));
        let phnum = u16::from_le_bytes([head[56], head[57]]) as u64;
        let end = phoff.saturating_add(phnum * 56);
        if end > head.len() as u64 && end <= st.size.min(HEAD_MAX) {
            want = end;
            head = super::sys::pin(|| crate::fs::openobj::read_obj(pin, 0, want as usize)).map_err(|_| alloc::format!("{}: read failed (-EIO)", full))?;
            if head.len() as u64 != want {
                return Err(alloc::format!("{}: short read (-EIO)", full)); // LNXZEROPAGE (SR10336)
            }
        }
    }
    let read = head.len() as u64;
    let plan = elf::parse_sized(&head, st.size).map_err(String::from)?;
    Ok(Image { full, pin: pin.clone(), plan, size: st.size, read })
}

struct Sized {
    size: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    File(usize),
    Anon(usize),
    Eager,
}

/// The image's pages `[from, to)`, all alike: the same segments touch each of them in the same way.
#[derive(Clone, Copy)]
struct Piece {
    from: u64,
    to: u64,
    kind: Kind,
    w: bool,
    x: bool,
}

/// The pieces of an image in address order, reckoned from the ends of its segments (at most 16) and nothing kept: it was a
/// map with an entry for every page, some 25 MB of kernel heap for the largest image, on nobody's books (SR10958).
fn pieces(segs: &[elf::Seg]) -> impl Iterator<Item = Piece> + '_ {
    let down = |a: u64| a & !(PAGE - 1);
    let up = move |a: u64| down(a + PAGE - 1);
    let ends = move |s: &elf::Seg| (down(s.vaddr), up(s.vaddr + s.memsz));
    let first = segs.iter().map(|s| ends(s).0).min();
    let next = move |a: u64| segs.iter().flat_map(|s| [down(s.vaddr), up(s.vaddr), down(s.vaddr + s.filesz), up(s.vaddr + s.filesz), up(s.vaddr + s.memsz)]).filter(|e| *e > a).min();
    core::iter::successors(first.and_then(|a| Some((a, next(a)?))), move |(_, a)| Some((*a, next(*a)?))).filter_map(move |(from, to)| {
        let mut here = segs.iter().enumerate().filter(|(_, s)| (ends(s).0..ends(s).1).contains(&from));
        let (i, s) = here.next()?;
        let file_end = s.vaddr + s.filesz;
        let (mut w, mut x) = (s.flags & 2 != 0, s.flags & 1 != 0);
        let mut kind = if from >= s.vaddr && from + PAGE <= file_end {
            Kind::File(i)
        } else if from >= file_end {
            Kind::Anon(i)
        } else {
            Kind::Eager
        };
        for (_, s) in here {
            (w, x, kind) = (w | (s.flags & 2 != 0), x | (s.flags & 1 != 0), Kind::Eager);
        }
        Some(Piece { from, to, kind, w, x })
    })
}

/// Can its segments lie where it wants them? `execve` asks before the old program goes (SR11126).
pub fn fits(img: &Image) -> Result<(), &'static str> {
    let segs = &img.plan.segs;
    let (Some(lo), Some(end)) = (pieces(segs).next().map(|p| p.from), pieces(segs).last().map(|p| p.to)) else { return Err("no PT_LOAD segments") };
    if !img.plan.pie && !elf::low_window_ok(lo, end - lo) {
        return Err("load range is not free RAM on this machine (would overlay the kernel or its heap)"); // WINDOW2: a static-PIE sits at elf::PIE_BASE in PML4[2], not RAM
    }
    if pieces(segs).any(|p| p.w && p.x) {
        return Err("segments share a page with conflicting W/X");
    }
    Ok(())
}

/// Map `img` into `asp` (empty, or just `reset`): lazy VMAs + the eager boundary pages (module note).
pub fn load(asp: &mut AddrSpace, img: &Image) -> Result<(), &'static str> {
    fits(img)?;
    let segs = &img.plan.segs;
    let file = img.pin.clone(); // PATHAUTH3 R2.5: the image's file VMAs hold the bound object
    let (mut lazy, mut eager, mut vmas) = (0u64, 0u64, 0u64);
    for Piece { from, to, kind, w, x } in pieces(segs) {
        if let Kind::File(i) | Kind::Anon(i) = kind {
            if (from..to).step_by(PAGE as usize).any(|va| asp.is_mapped(va)) {
                return Err("image page already mapped USER (not free for this process)");
            }
            if !asp.vm.grow() {
                return Err("no memory for the image's ranges");
            }
            let s = &segs[i];
            let (file, foff) = if matches!(kind, Kind::File(_)) { (Some(file.clone()), s.off + (from - s.vaddr)) } else { (None, 0) };
            asp.vm.insert(Vma { start: from, end: to, r: true, w, x, shared: false, file, foff });
            vmas += 1;
            lazy += (to - from) / PAGE;
            continue;
        }
        for va in (from..to).step_by(PAGE as usize) {
            if !asp.map_new(va, w, x) {
                return Err("out of pages mapping the image");
            }
            for s in segs {
                let (a, b) = (va.max(s.vaddr), (va + PAGE).min(s.vaddr + s.filesz));
                if a >= b {
                    continue;
                }
                if crate::arch::sched::current_kill_armed() {
                    return Err("the program is being ended"); // F66 (SR10523)
                }
                let bytes = super::sys::pin(|| crate::fs::openobj::read_obj(&img.pin, s.off + (a - s.vaddr), (b - a) as usize)).map_err(|_| "image read failed")?; // PATHAUTH3 R2.4: the pinned image
                if bytes.len() as u64 != b - a || !asp.copy_out(a, &bytes, true) {
                    return Err("image read failed");
                }
                LAST_READ_BYTES.fetch_add(b - a, Ordering::Relaxed);
            }
            eager += 1;
        }
    }
    LAZY_EXECS.fetch_add(1, Ordering::Relaxed);
    LAST_FILE_BYTES.store(img.size, Ordering::Relaxed);
    LAST_LAZY_PAGES.store(lazy, Ordering::Relaxed);
    LAST_EAGER_PAGES.store(eager, Ordering::Relaxed);
    LAST_VMAS.store(vmas, Ordering::Relaxed);
    Ok(())
}

/// Reset the per-image read counter (the head) before a load; `load` adds the eager pages' bytes.
pub fn begin(img: &Image) {
    LAST_READ_BYTES.store(img.read, Ordering::Relaxed);
}
