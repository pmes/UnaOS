//! CHARTER: Kernel — fs-core
//!
//! FILETYPE (B307, audit B293) — every file has a TYPE, and the type is an ATTRIBUTE on the file.
//!
//! The type attribute is `una:type`, a MIME string (`BEOS:TYPE`'s role). [`type_of`] answers a path's
//! type and says WHICH SOURCE decided it, in this order:
//!
//! 1. **Attribute** — `una:type` on the object (UnaFS volumes; ATTRSURF's `MountTable::get_attr`).
//! 2. **Sniffed** — the first [`SNIFF_LEN`] bytes: `type_core::sniff_magic` (PNG, `RIFF....WAVE`, ELF split,
//!    gzip, `ustar`, GIF), the cores' own magics, then `type_core::sniff_text`. Content beats the name.
//! 3. **Extension** — ONE static table (`type_core::EXT_TABLE`, re-exported as [`EXT_TABLE`]), then the
//!    FILETYPES registry's user-added `una:extensions` (TYPECORE, B423's owed leg).
//! 4. **Unknown** — `application/octet-stream`.
//!
//! On a FAT volume every attribute call answers `-ENOTSUP`, so leg 1 is skipped there and the answer
//! comes from the sniff or the table — and the source printed says so. Nothing here keeps a store of
//! its own: the attribute IS the type (R79 — the seam is the volume, not a second table on disk).
//!
//! THE ELF SPLIT (`type_core::elf_flavour`, over `elf_core::read_phdrs` — the loaders' own parse) is the one the two loaders already make. A UnaOS image (`arch/*/elf.rs`) is linked at
//! vaddr 0 and biased into a slot window, so its lowest `PT_LOAD` vaddr is below the 64 KiB floor; a
//! static Linux image (`arch/x86_64/linuxabi/elf.rs`, `IMAGE_FLOOR`) is mapped at its own fixed vaddrs,
//! at or above it. The floor is the test.
//!
//! Design: `docs/dev/evidence/rmbp-1004/FILETYPE.md`.
use alloc::string::String;
use alloc::vec::Vec;

use crate::fs::vfs::{AttrValue, MountTable, NodeKind, VfsError, KERNEL_PRINCIPAL};

/// The type attribute's key.
pub const TYPE_KEY: &str = una_abi::attr_keys::TYPE;

// TYPECORE (B450, R79): the MIME strings, THE extension table, the built-in magics and their order, the text heads
// and the ELF split are `type_core`'s — the one table the host's bandy reads too. This file keeps what needs a volume.
pub use type_core::{
    by_extension, ext_of, looks_json, looks_markdown, looks_text, APP_JSON, AUDIO_AAC, AUDIO_AIFF, AUDIO_FLAC, AUDIO_MP4, AUDIO_MPEG, AUDIO_OGG,
    AUDIO_WAV, DIRECTORY, EXT_TABLE, GZIP, IMAGE_ARW, IMAGE_BMP, IMAGE_GIF, IMAGE_JPEG, IMAGE_PNG, IMAGE_QOI, IMAGE_SVG, IMAGE_TIFF, IMAGE_WEBP, LINUX_ELF, OCTET, TAR,
    TEXT_EDL, TEXT_MARKDOWN, TEXT_PLAIN, UNAOS_BIN, UNAOS_ELF, VIDEO_MATROSKA, VIDEO_MP4, VIDEO_WEBM,
};
pub const IMAGE_CR2: &str = pixel_core::raw::raw_core::MIME_CR2; // RAWCOLOR (B724): raw_core types a CR2 by its header
pub const IMAGE_NEF: &str = pixel_core::raw::raw_core::MIME_NEF; // RAWCOLOR (B724): raw_core types a NEF by IFD0's Make

/// How many leading bytes the sniff reads (`ustar` sits at 257..262, so a tar needs 263).
pub const SNIFF_LEN: usize = 512;

/// Which leg of [`type_of`] decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Attribute,
    Sniffed,
    Extension,
    Unknown,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Attribute => "attribute",
            Source::Sniffed => "sniffed",
            Source::Extension => "extension",
            Source::Unknown => "unknown",
        }
    }
}

/// The sniff over a file's leading bytes. `None` = nothing recognised (the table decides). Pure.
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    sniff_strength(b).map(|(m, _)| m)
}

/// OPENERS (B379) — [`sniff`] with its STRENGTH: `true` for a magic a format defines, `false` for a shape a file
/// of another kind could have by accident (the Markdown/JSON heads, a bare MPEG-audio/ADTS/FLAC frame sync, an
/// ISO box type other than `ftyp`/`moov` at offset 4). [`type_of_in`] lets a name the table types otherwise
/// overrule a weak answer. Pure.
pub fn sniff_strength(b: &[u8]) -> Option<(&'static str, bool)> {
    if let Some(m) = sniff_core(b) {
        let weak = matches!(m, TEXT_MARKDOWN | APP_JSON | TEXT_EDL);
        return Some((m, !weak));
    }
    // Weak, and only for bytes that are not text: an ISO-BMFF head that opens with `free`/`mdat`/…, a bare frame sync.
    if let Some(m) = demux_core::mime::mime_of(b) {
        return Some((m, false));
    }
    audio_core::mime_of(b).map(|(m, _)| (m, false))
}

/// The sniff order: `type_core`'s built-in magics, then the cores' own strong magics (images, an `ftyp`/`moov`/EBML
/// container head, audio), then `type_core`'s text heads. Pure.
fn sniff_core(b: &[u8]) -> Option<&'static str> {
    if let Some(m) = type_core::sniff_magic(b) {
        return Some(m);
    }
    if let Some(m) = pixel_core::mime_of(b) {
        return Some(m);
    }
    if type_core::container_head(b) {
        if let Some(m) = demux_core::mime::mime_of(b) {
            return Some(m);
        }
    }
    if let Some((m, true)) = audio_core::mime_of(b) {
        return Some(m);
    }
    type_core::sniff_text(b)
}

/// QUARRY2 (B336) — the type the text editor stamps on a save: `text/markdown` / `application/json` when
/// the name says so (a `.md` saved from the editor stays Markdown), else `text/plain`. Pure.
pub fn saved_text_type(path: &str) -> &'static str {
    match by_extension(path) {
        Some(m @ (TEXT_MARKDOWN | APP_JSON | TEXT_EDL)) => m,
        _ => TEXT_PLAIN,
    }
}

/// [`type_of`] against a mount table the caller already holds (Quarry asks inside its model lock and
/// builds the table once per activation). BUSYLEFT (SR10242): DISPLAY only — when a read fails it answers the name's
/// type (or octet); a STAMP decides through [`type_of_checked`], never through this.
pub fn type_of_in(mt: &MountTable, path: &str) -> (String, Source) {
    match type_of_checked(mt, path) {
        Ok(t) => t,
        Err(_) => match by_extension(path) {
            Some(m) => (String::from(m), Source::Extension),
            None => (String::from(OCTET), Source::Unknown),
        },
    }
}

/// BUSYLEFT (SR10242): THE type decision, from reads that all succeeded: `Err` when the stat, the `una:type` read
/// (other than absent / a volume without attributes), the sniff read (or a short one), the ISO/TIFF walk read or the
/// user-extension table read fails — so a failed read never leads to a type stamped on a file (the extension type
/// included: a busy sniff used to fall through to it).
pub fn type_of_checked(mt: &MountTable, path: &str) -> Result<(String, Source), VfsError> {
    let s = mt.stat(path)?;
    if matches!(s.kind, NodeKind::Dir) {
        return Ok((String::from(DIRECTORY), Source::Sniffed));
    }
    match mt.get_attr(path, TYPE_KEY, KERNEL_PRINCIPAL) {
        Ok(AttrValue::Str(m)) if !m.is_empty() => return Ok((m, Source::Attribute)),
        Ok(_) | Err(VfsError::Backend("no-attr")) | Err(VfsError::Unsupported) => {}
        Err(e) => return Err(e),
    }
    if s.size > 0 {
        let want = core::cmp::min(s.size, SNIFF_LEN as u64) as usize;
        let head = mt.read(path, 0, want)?;
        if head.len() != want {
            return Err(VfsError::Backend("short-read"));
        }
        if let Some((m, strong)) = sniff_strength(&head) {
            // STRIACUT (SR10301): a cut list whose head names no title is plain text by its bytes; its name says what it is.
            if m == TEXT_PLAIN && by_extension(path) == Some(TEXT_EDL) {
                return Ok((String::from(TEXT_EDL), Source::Extension));
            }
            // QUARRY2 (B336): the Markdown/JSON shapes are WEAK (a `# comment` config is not a
            // document) — a name the table types otherwise keeps its table type. OPENERS (B379): so is
            // every weak shape `sniff_strength` names (a bare frame sync, an ISO head without `ftyp`).
            if let (false, Some(e)) = (strong, by_extension(path)) {
                if e != m {
                    return Ok((String::from(e), Source::Extension));
                }
            }
            // RAWCORE (B444): IFD0's Make may lie past the sniff window.
            if m == IMAGE_TIFF && s.size > SNIFF_LEN as u64 {
                return Ok((String::from(tiff_walk(mt, path, s.size)?.unwrap_or(m)), Source::Sniffed));
            }
            // OPENERS (B379): an ISO-BMFF file's `moov` may lie past the sniff window (after the `mdat`):
            // walk the top-level boxes to it so its tracks decide audio/mp4 against video/mp4.
            if matches!(m, AUDIO_MP4 | VIDEO_MP4) {
                return Ok((String::from(iso_walk(mt, path, s.size)?.unwrap_or(m)), Source::Sniffed));
            }
            return Ok((String::from(m), Source::Sniffed));
        }
    }
    if let Some(m) = by_extension(path) {
        return Ok((String::from(m), Source::Extension));
    }
    if let Some(m) = by_user_extension_in(mt, path)? {
        return Ok((m, Source::Extension));
    }
    Ok((String::from(OCTET), Source::Unknown))
}

/// The type of `path` and the leg that decided it.
pub fn type_of(path: &str) -> (String, Source) {
    type_of_in(&crate::shell::vfs_mount_table(), path)
}

/// Write `una:type = mime` on `path`. `Ok(true)` stamped, `Ok(false)` the volume takes no attributes
/// (FAT: the skip is printed once per call, never silent).
pub fn stamp_as_in(mt: &MountTable, path: &str, mime: &str) -> Result<bool, VfsError> {
    stamp_as_who(mt, path, mime, KERNEL_PRINCIPAL)
}

/// [`stamp_as_in`] as `who` (QUARRYPRINCIPAL C6, SR10298: a person's file is stamped as the person).
pub fn stamp_as_who(mt: &MountTable, path: &str, mime: &str, who: &str) -> Result<bool, VfsError> {
    match mt.set_attr(path, TYPE_KEY, AttrValue::Str(String::from(mime)), who) {
        Ok(()) => {
            serial_println!("[filetype] stamp path={} type={}", path, mime);
            Ok(true)
        }
        Err(VfsError::Unsupported) => {
            serial_println!("[filetype] stamp=skip reason=enotsup path={} type={}", path, mime);
            Ok(false)
        }
        Err(e) => {
            serial_println!("[filetype] stamp=fail path={} type={} ({})", path, mime, crate::fs::attrsys::refusal(&e));
            Err(e)
        }
    }
}

/// Stamp `path` with a type its WRITER knows (a screenshot is `image/png` whatever its name says).
pub fn stamp_as(path: &str, mime: &str) -> bool {
    matches!(stamp_as_in(&crate::shell::vfs_mount_table(), path, mime), Ok(true))
}

/// Stamp `path` with what the sniff/table says (an attribute already present is kept).
pub fn stamp(path: &str) -> bool {
    let mt = crate::shell::vfs_mount_table();
    let (m, src) = match type_of_checked(&mt, path) {
        Ok(t) => t,
        Err(e) => {
            serial_println!("[filetype] stamp=skip reason=unreadable path={} ({})", path, crate::fs::attrsys::refusal(&e)); // BUSYLEFT (SR10242): no type from a failed read
            return false;
        }
    };
    if src == Source::Attribute {
        return true;
    }
    matches!(stamp_as_in(&mt, path, &m), Ok(true))
}

/// Carry `src`'s `una:type` to `dst` (the `cp` leg; `rename` keeps attributes by inode). Copies
/// `una:preferred` too WITHIN one volume (a per-file opener choice belongs to the file); across volumes it is
/// stripped (OPENERTRUST B447). Silent when there is nothing to carry or the destination takes no attributes.
pub fn carry_in(mt: &MountTable, src: &str, dst: &str) {
    carry_as(mt, src, dst, KERNEL_PRINCIPAL)
}

/// [`carry_in`] as `who` (QUARRYPRINCIPAL C7, SR10298).
pub fn carry_as(mt: &MountTable, src: &str, dst: &str, who: &str) {
    for k in [TYPE_KEY, crate::fs::assoc::PREFERRED_KEY] {
        let got = mt.get_attr(src, k, who);
        if let Err(e) = &got {
            if !matches!(e, VfsError::Backend("no-attr") | VfsError::Unsupported | VfsError::NoSuchPath) {
                serial_println!("[filetype] carry=fail reason=unreadable key={} {} -> {} ({})", k, src, dst, crate::fs::attrsys::refusal(e)); // BUSYLEFT (SR10242): the loss is said, never silent
            }
        }
        if let Ok(v) = got {
            // OPENERTRUST (B447): a per-file opener does not cross volumes — a file brought in from a card or another
            // disk does not bring its own program. An unknown storage identity counts as foreign (`same_storage`).
            if k == crate::fs::assoc::PREFERRED_KEY && !matches!(mt.same_volume(src, dst), Ok(true)) {
                serial_println!("[filetype] carry=strip key={} reason=foreign-volume {} -> {}", k, src, dst);
                continue;
            }
            match mt.set_attr(dst, k, v, who) {
                Ok(()) => serial_println!("[filetype] carry {} {} -> {}", k, src, dst),
                Err(VfsError::Unsupported) => serial_println!("[filetype] carry=skip reason=enotsup key={} dst={}", k, dst),
                Err(_) => {}
            }
        }
    }
}

/// `file <path>` — `<path>: <type> <source>` (the Unix name, R26). `file -s <path>` also stamps it.
pub fn shell_verb(args: &[&str], console: &mut crate::console::Console) {
    let (do_stamp, rest): (bool, Vec<&str>) = match args.first() {
        Some(&"-s") => (true, args[1..].to_vec()),
        _ => (false, args.to_vec()),
    };
    if rest.is_empty() {
        console.println("usage: file [-s] <path>...   (type and the leg that decided it; -s stamps una:type)");
        return;
    }
    let mt = match crate::fs::pathauth::Actor::for_line() { // QUARRYPRINCIPAL C6 (SR10298): whoever typed the line
        Ok(a) => a,
        Err(w) => return console.println(&alloc::format!("file: {} (-EACCES)", w.clause())),
    };
    for a in rest {
        let path = crate::shell::vfs_path(a);
        if let Err(e) = mt.stat(&path) {
            console.println(&alloc::format!("file: {}: {}", path, crate::fs::attrsys::refusal(&e)));
            continue;
        }
        let (m, src) = match mt.type_of(&path) { Ok(t) => t, Err(_) => continue };
        let line = alloc::format!("{}: {} {}", path, m, src.name());
        console.println(&line);
        serial_println!("[filetype] file {}", line);
        if do_stamp && src != Source::Attribute {
            let checked = mt.type_of_checked(&path); // BUSYLEFT (SR10242): the stamp decides only from reads that succeeded
            let r = match checked {
                Err(_) => "skip (a read failed: nothing stamped)",
                Ok((cm, _)) => match mt.stamp_type(&path, &cm) {
                    Ok(true) => "stamped",
                    Ok(false) => "skip (this volume carries no typed attributes, -ENOTSUP)",
                    Err(_) => "failed",
                },
            };
            console.println(&alloc::format!("file: {}: una:type {}", path, r));
        }
    }
}

/// `tests filetype` registration, once (the fixture decides PASS or SKIP legs itself).
pub fn ensure_tests() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register("filetype", selftest);
        #[cfg(all(feature = "facet", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
        crate::tests::register("rawcore", crate::video::facet::raw::selftest); // RAWCORE (B444)
        #[cfg(any(target_arch = "aarch64", feature = "unafs"))] crate::fs::nameindex::ensure_tests(); // NAMEINDEX (B432): `tests nameindex` rides this registration
        crate::fs::attrfacts::ensure_tests(); // ATTRCOLUMNS (B402): `tests attrcolumns` rides this registration
        // QUARRY2 (B336): `tests quarry2` rides this registration (no tests.rs line).
        #[cfg(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
        crate::video::quarry::live::columns::ensure_tests();
        #[cfg(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))] crate::video::quarry::live::quarry3_tests(); crate::fs::appres::ensure_tests(); crate::tests::register("filetypes", crate::fs::assoc::selftest); crate::tests::register("assocstamp", crate::fs::assoc::stamp_selftest); // QUARRY3 (B413): `tests quarry3` rides this · FILETYPES (B423): `tests filetypes` too registration too. APPRES (B398): `tests appres` rides this registration (no tests.rs line).
        crate::tests::register("openertrust", crate::fs::assoc::openertrust_selftest); // OPENERTRUST (B447): `tests openertrust` rides this registration (no tests.rs line)
    }
}

/// M4 — `tests filetype`. Creates one file of each kind under `/home` (else `/`), and checks:
/// the sniff on content, the table on a contentless name, unknown on neither, the attribute after a
/// stamp (UnaFS) or the skip (FAT), the association source, an opener changed with an ordinary
/// attribute write being followed, a per-file `una:preferred` winning, and Quarry's own handler
/// function agreeing with `opener_for` on every file.
///
/// `:: FILETYPE: typed=<n> sniffed=<n> ext=<n> assoc=<src> override=<ok> quarry=<ok> -> PASS ::`
pub fn selftest() {
    use crate::fs::assoc;
    let mt = crate::shell::vfs_mount_table();
    let dir = ["/home", "/"].iter().copied().find(|d| matches!(mt.stat(d), Ok(s) if matches!(s.kind, NodeKind::Dir)));
    let Some(dir) = dir else {
        serial_println!(":: FILETYPE: typed=0 sniffed=0 ext=0 assoc=- override=- quarry=- reason=no-volume -> SKIP ::");
        return;
    };
    if let Some(k) = crate::fs::vfs::home_unwritable(&mt, dir) { serial_println!(":: FILETYPE: typed=0 sniffed=0 ext=0 assoc=- override=- quarry=- dir={} -> SKIP reason=home-not-writable({}) ::", dir, k); return; } // QEMUSKIP (B613): a store that refuses writes cannot stage FTPIC.DAT
    // FIXTURESAFE (SR10275): every case file is an exclusive create in the fixture's own fresh folder `<dir>/FTYPEFX`;
    // a taken name SKIPs and nothing is touched (before, each `<dir>/<leaf>` was unlinked first).
    let mut fx = match crate::fs::fixture::Fx::open(&mt, dir, "FTYPEFX") {
        Ok(f) => f,
        Err(why) => {
            serial_println!(":: FILETYPE: typed=0 sniffed=0 ext=0 assoc=- override=- quarry=- dir={} -> SKIP reason={} ::", dir, why);
            return;
        }
    };
    let fxdir = String::from(fx.dir());
    let p = |leaf: &str| alloc::format!("{}/{}", fxdir, leaf);
    let (png, wav, lnx, una) = (&type_core::fixture::PNG[..], &type_core::fixture::WAV[..], type_core::fixture::elf(0x40_0000), type_core::fixture::elf(0));
    // (leaf, content, the type it must come out as, the leg that must decide it before any stamp)
    let cases: [(&str, &[u8], &str, Source); 8] = [
        ("FTPIC.DAT", png, IMAGE_PNG, Source::Sniffed),
        ("FTSND", wav, AUDIO_WAV, Source::Sniffed),
        ("FTNOTE", b"hello, typed world\n", TEXT_PLAIN, Source::Sniffed),
        ("FTLNX.ELF", &lnx, LINUX_ELF, Source::Sniffed),
        ("FTUNA", &una, UNAOS_ELF, Source::Sniffed),
        ("FTCONF.CFG", b"", TEXT_PLAIN, Source::Extension),
        ("FTBLOB.BIN", b"", UNAOS_BIN, Source::Extension),
        ("FTMYSTERY", b"", OCTET, Source::Unknown),
    ];
    let k = KERNEL_PRINCIPAL;
    let (mut sniffed, mut ext, mut unknown, mut wrong) = (0u32, 0u32, 0u32, 0u32);
    for (leaf, body, want, src_want) in cases.iter() {
        let path = p(leaf);
        if !fx.file_at(&mt, &path, body) {
            let _ = fx.close(&mt);
            serial_println!(":: FILETYPE: typed=0 sniffed=0 ext=0 assoc=- override=- quarry=- dir={} reason=create {} -> FAIL ::", dir, leaf);
            return;
        }
        let (m, src) = type_of_in(&mt, &path);
        if m != *want || src != *src_want {
            serial_println!("[filetype] fixture MISMATCH {} -> {} {} (want {} {})", path, m, src.name(), want, src_want.name());
            wrong += 1;
        }
        match src {
            Source::Sniffed => sniffed += 1,
            Source::Extension => ext += 1,
            Source::Unknown => unknown += 1,
            Source::Attribute => {}
        }
    }
    // The attribute leg: stamp the text file and read it back as `attribute`.
    let note = p("FTNOTE");
    let attrs = !matches!(mt.list_attrs(&note, k), Err(VfsError::Unsupported));
    let mut typed = 0u32;
    let attr_ok = if attrs {
        for (leaf, _, want, _) in cases.iter() {
            let path = p(leaf);
            if matches!(stamp_as_in(&mt, &path, want), Ok(true)) && type_of_in(&mt, &path) == (String::from(*want), Source::Attribute) {
                typed += 1;
            }
        }
        typed == cases.len() as u32
    } else {
        let skipped = matches!(stamp_as_in(&mt, &note, TEXT_PLAIN), Ok(false));
        serial_println!("[filetype] fixture attribute legs SKIP (this volume carries no typed attributes; the builtin table is exercised)");
        skipped
    };
    // The association: source, then an opener changed with an ordinary attribute write.
    let _ = assoc::seed_in(&mt);
    let (op0, asrc) = assoc::opener_for_in(&mt, &note, TEXT_PLAIN);
    let assoc_ok;
    let override_ok;
    if attrs && asrc == "db" {
        let obj = assoc::object_path(TEXT_PLAIN);
        let was = mt.get_attr(&obj, assoc::PREFERRED_KEY, k).ok();
        let changed = mt.set_attr(&obj, assoc::PREFERRED_KEY, AttrValue::Str(String::from("org.unaos.fileview")), k).is_ok()
            && assoc::opener_for_in(&mt, &note, TEXT_PLAIN).0 == "fileview"; // FILETYPES (B423): the registry names a signature
        match was { Some(v) => { let _ = mt.set_attr(&obj, assoc::PREFERRED_KEY, v, k); } None => { let _ = mt.remove_attr(&obj, assoc::PREFERRED_KEY, k); } } // FIXTURESAFE (SR10275): no choice before is no choice after (it used to stay set to fileview)
        assoc_ok = changed && op0 == "textedit";
        // Per-file override wins over the database.
        let set = mt.set_attr(&note, assoc::PREFERRED_KEY, AttrValue::Str(String::from("fileview")), k).is_ok();
        let (op1, s1) = assoc::opener_for_in(&mt, &note, TEXT_PLAIN);
        override_ok = set && op1 == "fileview" && s1 == "override";
    } else {
        assoc_ok = !attrs && asrc == "registrant" && op0 == "textedit"; // FILETYPES (B423): no registry → the first registrant
        override_ok = !attrs; // SKIP leg on FAT: there is nowhere to put a per-file choice
    }
    // Quarry's handler function agrees with `opener_for` on every case file.
    #[cfg(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let quarry = {
        let mut agree = true;
        for (leaf, _, _, _) in cases.iter() {
            let path = p(leaf);
            let (m, _) = type_of_in(&mt, &path);
            let want = crate::video::quarry::live::openers::effective(&assoc::opener_for_in(&mt, &path, &m).0, &path);
            let got = crate::video::quarry::live::open_handler_path(&path);
            if got != want {
                serial_println!("[filetype] fixture QUARRY MISMATCH {} handler={} opener_for={}", path, got, want);
                agree = false;
            }
        }
        if agree { "ok" } else { "MISMATCH" }
    };
    #[cfg(not(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
    let quarry = "skip(no-quarry)";
    let _ = fx.close(&mt);
    let pass = wrong == 0 && sniffed == 5 && ext == 2 && unknown == 1 && attr_ok && assoc_ok && override_ok && quarry != "MISMATCH";
    serial_println!(
        ":: FILETYPE: typed={} sniffed={} ext={} assoc={} override={} quarry={} dir={} attrs={} -> {} ::",
        typed,
        sniffed,
        ext,
        asrc,
        if !attrs { "skip" } else if override_ok { "ok" } else { "FAIL" },
        quarry,
        dir,
        if attrs { "unafs" } else { "none(fat)" },
        if pass { "PASS" } else { "FAIL" }
    );
}

/// OPENERS (B379) — the ISO-BMFF type of `path` from its `ftyp` and `moov` wherever they lie: one 16-byte read
/// per top-level box (at most [`ISO_WALK_BOXES`]), then the `moov` payload whole if it is at most
/// [`ISO_MOOV_CAP`]; `demux_core::mime::iso_mime` decides. `None` (the head's answer stands) when the walk
/// breaks. The media (`mdat`) is never read.
/// BUSYLEFT (SR10242): `Err` when a box read fails (never the weaker head answer from a failed read).
fn iso_walk(mt: &MountTable, path: &str, size: u64) -> Result<Option<&'static str>, VfsError> {
    let (mut ftyp, mut moov): (Option<Vec<u8>>, Option<Vec<u8>>) = (None, None);
    let mut off = 0u64;
    for _ in 0..ISO_WALK_BOXES {
        // DEMUXSIZE (SR10609): `off` is what a 64-bit box size made it, up to 2^64 - 1: held against the file by subtraction
        let left = size.saturating_sub(off);
        if left < 8 {
            break;
        }
        let hdr = mt.read(path, off, core::cmp::min(16, left) as usize)?;
        let Some((ty, bsize, hl)) = demux_core::mime::iso_box_header(&hdr) else { return Ok(None) };
        let end = if bsize == 0 { size } else {
            let Some(e) = off.checked_add(bsize) else { return Ok(None) };
            e
        };
        let body_len = end.min(size).saturating_sub(off.saturating_add(hl as u64));
        match ty {
            type_core::ISO_FTYP if body_len <= 1024 => ftyp = Some(mt.read(path, off + hl as u64, body_len as usize)?),
            type_core::ISO_MOOV if body_len <= ISO_MOOV_CAP => {
                moov = Some(mt.read(path, off + hl as u64, body_len as usize)?);
                break;
            }
            type_core::ISO_MOOV => break,
            _ => {}
        }
        off = end;
    }
    if ftyp.is_none() && moov.is_none() {
        return Ok(None);
    }
    Ok(Some(demux_core::mime::iso_mime(ftyp.as_deref(), moov.as_deref())))
}

/// How many top-level boxes [`iso_walk`] reads past before giving up.
const ISO_WALK_BOXES: usize = 64;
/// The largest `moov` payload [`iso_walk`] reads (sample tables of a long film run to a few MiB).
const ISO_MOOV_CAP: u64 = 4 << 20;

/// OPENERS (B379) — the witness `tests testf` prints after its TESTF line: for every claimed sample in `dir`,
/// its type (and the leg that decided), its opener (and that opener's source), the handler that would run in
/// THIS build, and whether the core that handler decodes with recognises the bytes. One line per sample, then
///
/// `:: OPENERS: test_f=<present> typed=<n> unhandled=<n> -> PASS :: opened=<n> cores=<ok>/<n> owed=<list> ::`
///
/// `unhandled` = a file with no type (`application/octet-stream`), or whose opener is not compiled into this
/// build. A type the database itself gives `none` is OWED, named on the line,
/// and does not count as unhandled — it is typed, and the gap is the tree's, said by name. R80: a test, run
/// only when asked.
pub fn openers_witness(dir: &str, names: &[&str]) {
    let mt = crate::shell::vfs_mount_table();
    let (mut present, mut typed, mut unhandled, mut opened, mut cores_ok, mut cores_n) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
    let mut owed: Vec<String> = Vec::new();
    for n in names {
        let path = alloc::format!("{}/{}", dir, n);
        let Ok(st) = mt.stat(&path) else { continue };
        present += 1;
        let (m, src) = type_of_in(&mt, &path);
        let (op, osrc) = crate::fs::assoc::opener_for_in(&mt, &path, &m);
        #[cfg(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
        let handler = crate::video::quarry::live::openers::effective(&op, &path);
        #[cfg(not(all(feature = "quarry", any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))))]
        let handler = op.clone();
        let is_typed = m != OCTET;
        typed += is_typed as u32;
        let is_owed = is_typed && op == "none";
        let is_unhandled = !is_typed || (!is_owed && handler == "none");
        unhandled += is_unhandled as u32;
        if is_owed {
            owed.push(alloc::format!("{}({})", n, m));
        }
        // The decoding core the handler uses must recognise the bytes (the type and the decoder agree).
        let head = mt.read(&path, 0, core::cmp::min(st.size, SNIFF_LEN as u64) as usize).unwrap_or_default();
        let core: Option<(&str, bool)> = match handler.as_str() {
            "facet" => Some(("pixel_core", pixel_core::sniff(&head).is_some() || pixel_core::raw::is_raw(&head))),
            "textedit" | "fileview" | "markdown" | "json" => Some(("text", looks_text(&head))),
            // STRIACUT (SR10301): film and sound open in a program; the shared cores it links must know the bytes.
            _ if m.starts_with("video/") => Some(("demux_core", demux_core::probe(&head).is_some())),
            _ if m.starts_with("audio/") => Some(("audio_core", audio_core::route(&head).is_some())),
            _ => None,
        };
        if handler != "none" {
            opened += 1;
        }
        if let Some((_, ok)) = core {
            cores_n += 1;
            cores_ok += ok as u32;
        }
        serial_println!(
            "[openers] {} type={} src={} opener={}({}) handler={} core={}{}",
            n,
            m,
            src.name(),
            op,
            osrc,
            handler,
            core.map_or("-", |c| c.0),
            match core { Some((_, true)) => "=ok", Some((_, false)) => "=REFUSED", None => "" }
        );
    }
    let pass = present as usize == names.len() && typed == present && unhandled == 0 && cores_ok == cores_n;
    serial_println!(
        ":: OPENERS: test_f={} typed={} unhandled={} -> {} :: opened={} cores={}/{} owed={}{} dir={} ::",
        present,
        typed,
        unhandled,
        if pass { "PASS" } else { "FAIL" },
        opened,
        cores_ok,
        cores_n,
        if owed.is_empty() { String::from("-") } else { owed.join(",") },
        if owed.is_empty() { "" } else { " reason=no-registrant(the type has no program that declares it in this build)" },
        dir
    );
}

/// RAWCORE (B444): a TIFF's type from a longer head (IFD0's Make string may lie past [`SNIFF_LEN`]):
/// `image/x-sony-arw` when the make is SONY, else `image/tiff`.
fn tiff_walk(mt: &MountTable, path: &str, size: u64) -> Result<Option<&'static str>, VfsError> {
    let head = mt.read(path, 0, core::cmp::min(size, 64 << 10) as usize)?; // BUSYLEFT (SR10242): a failed read is Err
    Ok(pixel_core::mime_of(&head))
}

/// TYPECORE (B450; B423's owed leg) — a name the built-in table does not type, typed by a USER-ADDED extension: the
/// first FILETYPES object under `type_core::TYPES_DIR` whose `una:extensions` lists it (`setfattr
/// /system/filetypes/text-plain una:extensions=txt,foo` makes `x.foo` text). Read only on a table miss; `None` when
/// the registry is absent (a FAT root, before the first login). One `[filetype] ext=user` line when it decides.
/// BUSYLEFT (SR10242): `Err` when the registry folder or an entry's list could not be read (never "no user type").
pub fn by_user_extension_in(mt: &MountTable, path: &str) -> Result<Option<String>, VfsError> {
    let Some(e) = ext_of(path) else { return Ok(None) };
    if !crate::fs::assoc::registry_readable() { return Ok(None); } // FILETYPES2 (B513): unpublished (a stamp miss, the worker's build owed) reads as absent
    let ents = match mt.read_dir(type_core::TYPES_DIR) {
        Ok(v) => v,
        Err(VfsError::NoSuchPath | VfsError::NoSuchVolume) => return Ok(None),
        Err(x) => return Err(x),
    };
    for d in ents {
        let Some((t, st)) = type_core::mime_leaf(&d.name) else { continue };
        let obj = alloc::format!("{}/{}", type_core::TYPES_DIR, d.name);
        let list = match mt.get_attr(&obj, type_core::EXTENSIONS_KEY, KERNEL_PRINCIPAL) {
            Ok(AttrValue::Str(l)) => l,
            Ok(_) | Err(VfsError::Backend("no-attr")) | Err(VfsError::Unsupported) => continue,
            Err(x) => return Err(x),
        };
        if type_core::ext_in_list(&list, e) {
            let mime = alloc::format!("{}/{}", t, st);
            serial_println!("[filetype] ext=user {} -> {} (from {})", e, mime, obj);
            return Ok(Some(mime));
        }
    }
    Ok(None)
}
