//! CHARTER: Principia — kernel-by-ruling (ABIMAGE B683, BP-bar-8: an update stages a second image; the loader switches only after a user restart)
//!
//! ABIMAGE (rmbp-ledger B683) — the kernel's half of the A/B image: STAGE, the user's SHUTDOWN record, PROMOTE. The
//! records and the loader's decision are `install::abslot` (one file, compiled by both the kernel and the loader);
//! the mechanism is `docs/dev/OS/10_INSTALL/ab-image.md`. Every ESP write here is the UPDATER's, through
//! `bootfat::fat_unlock(Writer::Updater, …)` (BP-storage-4, R99), and is said on the wire.
//!
//! * [`stage_image`]`(path)`: the image copied to [`NXT`] in 1 MiB chunks and re-read against its CRC-32 while an update
//!   staged earlier stays as it is, then [`swap_on`]: `KERNEL.NEW` in one step that a failure undoes (STAGEKEEP SR10991), `SHUTDOWN.REC := why=staged` (a stale `why=user` from
//!   an earlier restart never arms THIS stage), and `STAGE.REC` written LAST. `[update] staged kelf=<max_vaddr> …`.
//! * [`note_user_shutdown`]: from `power::prelude` — the one funnel of the user's Restart / Shut Down (shell verbs and
//!   the crystal menu; the panic screen's reset bypasses it on purpose) — `SHUTDOWN.REC := why=user`, only when a
//!   stage is present (no write on an ordinary restart).
//! * [`desktop_built`]`(pass)`: at the boot's DESKTOPBUILT verdict. A PASS on a TRIAL boot (stage present, `why=trial`,
//!   which only the loader writes, only when it jumped to `KERNEL.NEW`) promotes: rename ELF->OLD, NEW->ELF, unlink
//!   OLD, remove `STAGE.REC`, `SHUTDOWN.REC := why=promoted`. The loader opens the other slot when its pick is
//!   missing, so a promotion torn between the two renames still boots the image that just passed.
//!
//! * [`verb`]: `stage <path>` (STAGEVERB B690) — the operator's word over [`stage_image`]; it prints what was staged
//!   or why it was refused, and the switch stays the loader's after the user's own restart.
//!
//! `tests abimage` (`fs/notrun/updwit.rs`): stage a copy of the running kernel, assert the record, assert `abslot::decide`'s four cases,
//! then remove the stage it made; then the same through the `stage` verb (its printed line and the record it left).
//!
//! KELFSTAGE (rmbp-ledger B720, BP-boot-17): `KELF.SHA` follows the slots. The stage writes the slot-B row (sha256 of
//! the RE-READ `KERNEL.NEW`, keyed — STAGEWINDOW) before `STAGE.REC`; the promotion respells it as the slot-A row
//! (`kelfsha::promoted`; STAGEWINDOW: as `KELF.SHA.NEW` before the renames, committed after) so `hash=ok` survives an
//! update; a failed rename leaves the old row; the unstage drops the B row. The promotion is decided by [`should_promote`]: a trial that the running kernel
//! is slot B (the loader's verdict) — which is also how the loader's A->B hash fallback (`why=trial`, no stage) ends.
//! `tests kelfstage` (tests.rs tail).
//! UPDATEUI (rmbp-ledger B726, BP-bar-8) — the FACE of the above, for Settings > About > System image:
//! * [`status`]: the running image's KELF verdict (slot, hash, sha256 head; `tests::kelf_kept`), the staged image (its
//!   `STAGE.REC` plus the [`SIDECAR`] the stage wrote: the stick's build sha, when, from where), and a SET-ASIDE image
//!   (no stage, `SHUTDOWN.REC why=fallback` — the loader's write — and `KERNEL.NEW` still on the ESP).
//! * [`volumes`] / [`candidates_in`]: the removable volumes (`fs::removable::mounted_names`, `/volumes/<stick>`) whose
//!   root carries `KERNEL.ELF` (or an `UnaOS-*.img`) AND `SRC.SHA` (the stick's own build).
//! * [`stage_from`]`(vol)` / [`stage_from_in`]: the administrator gate the `stage` verb's arm asks, then
//!   [`stage_image`]'s own path; `[update] ui stage from=<vol> sha=<8> -> staged|refused:<why>`.
//! * [`SIDECAR`] `UPDATE.REC` (`src= sha= at= kelf= [fell=<boot n>]`): the kernel's note beside the loader's two
//!   records; written before `STAGE.REC`, read only when its `kelf=` matches; the loader never reads it. `fell=` is
//!   written once, at the first DESKTOPBUILT after the loader's fallback ([`desktop_built`] -> `settle`).
//! * [`remove_set_aside`]: the pane's Remove — [`unstage`], said on the wire.
//!
//! STAGEWINDOW (rmbp-ledger B733, BP-boot-17): the record write is ATOMIC with the promotion. [`promote_on`] writes
//! `KELF.SHA.NEW` (`kelfsha::NEXT`: the promoted A row, no B row) and reads it back BEFORE the kernel renames, and
//! renames it over `KELF.SHA` after them; the loader takes `KELF.SHA.NEW` as the record whenever it is present, so
//! every power cut boots `ok` or `unverified`, never the halt. [`heal_on`] settles a cut (stage, unstage, and
//! [`desktop_built`] when `KELF.SHA.NEW` is present). Both run over [`Esp`], so `tests kelfstage` runs THE sequence on
//! a RAM directory that loses power after N writes. Rows are keyed (`kelf=`, `size=`, `head=`), one spelling
//! (`kelfsha::row`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::abslot::{self, Slot, Why, Write};
use crate::fs::bootfat::{self, Writer};
use crate::fs::vfs::{DirEnt, MountTable, NodeKind, Stat, VfsBackend, VfsError, KERNEL_PRINCIPAL};

/// UPDATEUI (B726): the kernel's note beside the loader's records — where a stage came from (never read by the loader).
pub const SIDECAR: &str = "UPDATE.REC";
/// STAGEKEEP (SR10991): the image being staged, until it is whole and checked.
pub const NXT: &str = "KERNEL.NXT";
/// The update staged earlier, while [`swap_on`] puts the new one in its place.
pub const PRV: &str = "KERNEL.PRV";
/// What a person is told, before anything is touched, when the new update and the earlier one do not both fit.
pub const ONE_ROOM: &str = "The startup partition has room for only one update. Staging this one replaces the one already set aside.";

// KELFSTAGE (B720): the KELF.SHA record — the very file the UEFI loader checks and the builder writes, compiled here by
// path (`crates/bootloader/src/kelfsha.rs`), so the stage's row and the loader's check cannot disagree.
#[allow(dead_code)]
#[path = "../../../bootloader/src/kelfsha.rs"]
pub(crate) mod kelfsha;

const CHUNK: usize = 1 << 20;

fn esp(name: &str) -> String {
    format!("/boot/{}", name)
}

/// BUSYLEFT (SR10242): `Ok(false)` only when the name is absent; a stat that fails is `Err`, never "absent" (heal,
/// promote and drop decided on it).
fn exists(mt: &MountTable, name: &str) -> Result<bool, &'static str> {
    match mt.stat(&esp(name)) {
        Ok(_) => Ok(true),
        Err(VfsError::NoSuchPath | VfsError::NoSuchVolume) => Ok(false),
        Err(_) => Err("esp-unreadable"),
    }
}

/// BUSYLEFT (SR10242): one small ESP file whole, through the ONE whole-file reader (`MountTable::read_whole`):
/// `Ok(None)` absent, `Err` unreadable, short or larger than `max` (the loader reads an oversized record as a prefix;
/// the kernel refuses it, so it neither promotes nor arms from it — fails closed).
fn read_small(mt: &MountTable, name: &str, max: usize) -> Result<Option<Vec<u8>>, &'static str> {
    match mt.read_whole(&esp(name), max) {
        Ok(b) => Ok(Some(b)),
        Err(VfsError::NoSuchPath | VfsError::NoSuchVolume) => Ok(None),
        Err(_) => Err("esp-unreadable"),
    }
}

/// One record off the ESP: `Ok(None)` absent, `Err` unreadable (BUSYLEFT SR10242: was one `None`).
pub(crate) fn read_rec(mt: &MountTable, name: &str) -> Result<Option<Vec<u8>>, &'static str> {
    read_small(mt, name, abslot::REC_MAX)
}

/// Replace a whole small file (create, or truncate to 0) and write `bytes`.
fn put(mt: &MountTable, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
    let p = esp(name);
    if mt.stat(&p).is_ok() {
        mt.truncate(&p, 0, KERNEL_PRINCIPAL).map_err(|e| on_esp(e, "truncate"))?;
    } else {
        mt.create(&p, NodeKind::File, KERNEL_PRINCIPAL).map_err(|e| on_esp(e, "create"))?;
    }
    mt.write_all_at(&p, 0, bytes, KERNEL_PRINCIPAL).map(|_| ()).map_err(|e| on_esp(e, "write")) // VFSPUTSWEEP (B983)
}

fn drop_file(mt: &MountTable, name: &str) -> Result<(), &'static str> {
    if !exists(mt, name)? {
        return Ok(());
    }
    mt.unlink(&esp(name), KERNEL_PRINCIPAL).map_err(|e| on_esp(e, "unlink"))
}

/// The loader's `KELF max=`: the highest `vaddr + memsz` over the image's PT_LOAD segments (`elf_core`, the one reader).
fn kelf_of(head: &[u8]) -> Option<u64> {
    let mut segs = [elf_core::Seg::default(); elf_core::MAX_SEGS];
    let (n, _) = elf_core::read_phdrs(head, &mut segs)?;
    segs[..n].iter().map(|s| s.vaddr.checked_add(s.memsz)).try_fold(0u64, |m, e| e.map(|e| m.max(e)))
}

/// STAGEWINDOW (B733): the ESP as the promotion and the heal see it — five verbs over 8.3/VFAT names in its root, so
/// the one sequence runs on the boot FAT ([`Fat`]) and on `tests kelfstage`'s RAM directory, which loses power after N
/// mutations. `rm` of an absent file is `Ok` and mutates nothing; `mv` onto an existing name is refused (FAT's rule).
pub(crate) trait Esp {
    /// BUSYLEFT (SR10242): `Err` when the name could not be stat'ed — never "absent".
    fn has(&mut self, name: &str) -> Result<bool, &'static str>;
    /// A small record, whole (at most `kelfsha::MAX` bytes); `Ok(None)` when absent, `Err` when unreadable.
    fn get(&mut self, name: &str) -> Result<Option<Vec<u8>>, &'static str>;
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str>;
    fn mv(&mut self, from: &str, to: &str) -> Result<(), &'static str>;
    fn rm(&mut self, name: &str) -> Result<(), &'static str>;
}

/// The boot FAT through the namespace (`/boot/<name>`), the caller holding the updater's unlock.
struct Fat<'a>(&'a MountTable);

impl Esp for Fat<'_> {
    fn has(&mut self, name: &str) -> Result<bool, &'static str> {
        exists(self.0, name)
    }
    fn get(&mut self, name: &str) -> Result<Option<Vec<u8>>, &'static str> {
        read_small(self.0, name, kelfsha::MAX)
    }
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        put(self.0, name, bytes)
    }
    fn mv(&mut self, from: &str, to: &str) -> Result<(), &'static str> {
        self.0.rename(&esp(from), &esp(to), KERNEL_PRINCIPAL).map_err(|e| on_esp(e, "rename"))
    }
    fn rm(&mut self, name: &str) -> Result<(), &'static str> {
        drop_file(self.0, name)
    }
}

/// What a stage wrote.
#[derive(Clone, Copy, Debug)]
pub struct Staged {
    pub kelf: u64,
    pub bytes: u64,
    pub crc: u32,
    /// KELFSTAGE: the sha256 of `KERNEL.NEW` as re-read, the slot-B row's.
    pub sha: [u8; 32],
}

/// KELFSTAGE: `KELF.SHA`'s bytes (at most `kelfsha::MAX`); `Ok(None)` when absent, `Err` unreadable (BUSYLEFT SR10242).
fn read_kelf(mt: &MountTable) -> Result<Option<Vec<u8>>, &'static str> {
    read_small(mt, kelfsha::NAME, kelfsha::MAX)
}

/// KELFSTAGE: `KELF.SHA` as the namespace holds it (`tests kelfstage`).
pub fn kelf_record() -> Result<Option<Vec<u8>>, &'static str> {
    read_kelf(&crate::shell::vfs_mount_table())
}

/// KELFSTAGE: replace `slot`'s row (`None` drops it). No record and nothing to add = nothing written.
fn kelf_put_row<E: Esp>(e: &mut E, slot: u8, row: Option<&[u8]>) -> Result<(), &'static str> {
    let old = e.get(kelfsha::NAME)?; // BUSYACCOUNTS (SR10241): an unreadable record is never "no record" — rebuilt from nothing it would drop the other slot's row (that image then boots unverified); nothing is written
    if old.is_none() && row.is_none() {
        return Ok(());
    }
    let mut out = [0u8; kelfsha::MAX];
    let n = kelfsha::with_row(old.as_deref().unwrap_or(&[]), slot, row, &mut out).ok_or("kelfsha-full")?;
    e.put(kelfsha::NAME, &out[..n])
}

/// KELFSTAGE: the record after KERNEL.NEW became KERNEL.ELF — the B row respelled as A; with no B row the A row would
/// describe the outgoing image, so the record is removed (`no-record` = `unverified`, never a lockout). The word says
/// which.
/// STAGEWINDOW: the heal's path for a torn promotion that wrote no `KELF.SHA.NEW` (a kernel before STAGEWINDOW).
/// BUSYLEFT (SR10242): `old` is the record as read BEFORE the rename (an unreadable record stopped the heal there).
fn kelf_promote_on<E: Esp>(e: &mut E, old: Option<Vec<u8>>) -> &'static str {
    let Some(old) = old else { return "none" };
    let mut out = [0u8; kelfsha::MAX];
    match kelfsha::promoted(&old, &mut out) {
        Some(n) => match e.put(kelfsha::NAME, &out[..n]) {
            Ok(()) => "row-A",
            Err(_) => "write-FAILED",
        },
        None => match e.rm(kelfsha::NAME) {
            Ok(()) => "dropped-no-B-row",
            Err(_) => "drop-FAILED",
        },
    }
}

/// STAGEWINDOW: the commit — `KELF.SHA.NEW` becomes `KELF.SHA`. The FAT refuses a rename onto an existing name, so the
/// old record goes first; between the two the loader reads `KELF.SHA.NEW` alone, which is the record either way.
fn commit_on<E: Esp>(e: &mut E) -> Result<(), &'static str> {
    e.rm(kelfsha::NAME).map_err(|_| "kelfsha-commit-drop")?;
    e.mv(kelfsha::NEXT, kelfsha::NAME).map_err(|_| "kelfsha-commit-rename")
}

/// KELFSTAGE: THE PROMOTION DECISION. `booted` is the slot the loader jumped to (`BootInfo::kelf`, 0 = A, 1 = B;
/// `None` for a loader older than KELFHASH). With a verdict: a trial (`why=trial`) promotes iff the kernel running is
/// slot B — the user-restart trial and the loader's A->B hash fallback alike, and never a B->A fallback (the torn
/// KERNEL.NEW stays where it is). Without one: ABIMAGE's rule, staged and a trial.
pub fn should_promote(staged: bool, trial: bool, booted: Option<u8>) -> bool {
    trial && match booted {
        Some(slot) => slot == 1,
        None => staged,
    }
}

/// Stage `path` (any readable path in the namespace) as `KERNEL.NEW`. The running image is untouched; the switch is
/// the loader's, after the user's own restart.
pub fn stage_image(path: &str) -> Result<Staged, &'static str> {
    let mt = crate::shell::vfs_mount_table();
    stage_core(&mt, path, path, "-", false)
}

/// Is an update staged, whole?
pub(crate) fn pending<E: Esp>(e: &mut E) -> Result<bool, &'static str> {
    Ok(abslot::staged(e.get(abslot::STAGE)?.as_deref()) && e.has(abslot::NEW)?)
}

/// The room for a new image of `need` bytes with `free` bytes free (`None`: not known, the write will say) beside a
/// `KERNEL.NEW` of `old` bytes: `Ok(false)` both fit, `Ok(true)` the old one goes first. An update staged earlier
/// (`earlier`) goes only when the person said so (`replace`).
pub(crate) fn room(free: Option<u64>, old: u64, need: u64, earlier: bool, replace: bool) -> Result<bool, &'static str> {
    let need = need.saturating_add(CHUNK as u64); // whole clusters, the records
    match free {
        None => Ok(false),
        Some(f) if f >= need => Ok(false),
        Some(f) if f.saturating_add(old) < need => Err("esp-full"),
        _ if earlier && !replace => Err(ONE_ROOM),
        _ => Ok(true),
    }
}

/// The startup partition's free bytes: its size less its files.
fn free_of(mt: &MountTable) -> Option<u64> {
    fn used(mt: &MountTable, dir: &str, depth: u32) -> Option<u64> {
        let mut t = 0;
        for e in mt.read_dir(dir).ok()? {
            t += if e.kind != NodeKind::Dir { e.size } else if depth == 0 { return None } else { used(mt, &format!("{}/{}", dir, e.name), depth - 1)? };
        }
        Some(t)
    }
    let total = mt.resolve("/boot").ok()?.0.volume_bytes()?;
    Some(total.saturating_sub(used(mt, "/boot", 8)?))
}

/// Remove what is staged or set aside: the record first, so half a removal is no stage.
fn clear(mt: &MountTable) -> Result<(), &'static str> {
    drop_file(mt, abslot::STAGE)?;
    drop_file(mt, SIDECAR)?;
    drop_file(mt, abslot::NEW)?;
    kelf_put_row(&mut Fat(mt), kelfsha::SLOT_B, None)
}

/// Copy `path` to [`NXT`] and read it back: its CRC-32, sha256 and key. A copy that fails leaves no file.
fn copy(src: &MountTable, mt: &MountTable, path: &str, size: u64) -> Result<(u32, [u8; 32], kelfsha::Key), &'static str> {
    let new = esp(NXT);
    let r = (|| {
        mt.create(&new, NodeKind::File, KERNEL_PRINCIPAL).map_err(|e| on_esp(e, "new-create"))?;
        let mut crc = crate::hash::Crc32::new();
        let mut off = 0u64;
        while off < size {
            let want = ((size - off) as usize).min(CHUNK);
            let buf = src.read(path, off, want).map_err(|e| on_src(e, "source-read"))?;
            if buf.len() != want {
                return Err("source-short");
            }
            crc.update(&buf);
            if mt.write(&new, off, &buf, KERNEL_PRINCIPAL).map_err(|e| on_esp(e, "new-write"))? != want {
                return Err("new-write");
            }
            off += want as u64;
        }
        let crc = crc.finish();
        let mut back = crate::hash::Crc32::new();
        let mut sha = crypto_core::sha2::Sha256::new();
        let mut key = None; // STAGEWINDOW: the B row's key, from the RE-READ first chunk (phdrs and the 4 KiB head)
        let mut off = 0u64;
        while off < size {
            let want = ((size - off) as usize).min(CHUNK);
            let buf = mt.read(&new, off, want).map_err(|e| on_esp(e, "new-reread"))?;
            if off == 0 {
                key = kelfsha::key_of(&buf, size, &crypto_core::sha2::sha256(kelfsha::head(&buf)));
            }
            back.update(&buf);
            sha.update(&buf);
            off += want as u64;
        }
        if back.finish() != crc || mt.stat(&new).map(|s| s.size).ok() != Some(size) {
            return Err("new-verify");
        }
        Ok((crc, sha.finalize(), key.ok_or("new-verify")?))
    })();
    if r.is_err() {
        let _ = drop_file(mt, NXT); // half an image keeps no room
    }
    r
}

/// STAGEKEEP (SR10991): the checked image in [`NXT`] becomes `KERNEL.NEW` with its row, its record and its note. An
/// update staged earlier waits in [`PRV`] until the new record is written; a step that fails puts it back with its own
/// records, and a power cut between the steps is settled by [`heal_on`]. STAGE.REC is written after the row
/// (a stage whose row is not written is no stage); the note last, and a note that fails costs only the "from where".
pub(crate) fn swap_on<E: Esp>(e: &mut E, row: &[u8], rec: &[u8], side: &[u8]) -> Result<(), &'static str> {
    const RECS: [&str; 4] = [kelfsha::NAME, SIDECAR, abslot::SHUTDOWN, abslot::STAGE];
    let earlier = pending(e)?;
    let mut was = Vec::new();
    for n in RECS {
        was.push(e.get(n)?);
    }
    let r = (|| {
        e.put(abslot::SHUTDOWN, abslot::REC_STAGED)?; // a stale `why=user` never arms this stage
        e.rm(SIDECAR)?;
        if earlier {
            e.mv(abslot::NEW, PRV)?;
        } else {
            e.rm(abslot::STAGE)?;
            e.rm(abslot::NEW)?;
        }
        e.mv(NXT, abslot::NEW)?;
        kelf_put_row(e, kelfsha::SLOT_B, Some(row))?;
        e.put(abslot::STAGE, rec)?;
        e.rm(PRV)
    })();
    if let Err(w) = r {
        let back = if earlier { e.has(PRV).and_then(|p| if p { e.rm(abslot::NEW).and_then(|()| e.mv(PRV, abslot::NEW)) } else { Ok(()) }) } else { e.rm(abslot::STAGE).and_then(|()| e.rm(abslot::NEW)) };
        let mut ok = back.is_ok() & e.rm(NXT).is_ok();
        for (n, b) in RECS.iter().zip(&was) {
            if earlier || *n == kelfsha::NAME {
                ok &= match b {
                    Some(b) => e.put(n, b),
                    None => e.rm(n),
                }
                .is_ok();
            }
        }
        serial_println!("[update] stage undone at {}: earlier={} put_back={}", w, earlier as u8, ok as u8);
        return Err(w);
    }
    if let Err(w) = e.put(SIDECAR, side) {
        serial_println!("[update] staged, but the note of where it came from was not written: {}", w);
    }
    Ok(())
}

/// [`stage_image`]'s body: the source is read through `src` (the namespace, or the fixture's RAM volume), every ESP
/// write goes through the namespace's `/boot`. `from` and `sha` land in the [`SIDECAR`] (the pane's "from where").
/// `replace`: the person was told [`ONE_ROOM`] and went on.
fn stage_core(src: &MountTable, path: &str, from: &str, src_sha: &str, replace: bool) -> Result<Staged, &'static str> {
    if let Some(w) = bootfat::no_update() { return Err(w); } // said before anything is read or unlocked
    let mt = crate::shell::vfs_mount_table();
    let st = src.stat(path).map_err(|e| on_src(e, "source-missing"))?;
    if st.kind != NodeKind::File || st.size == 0 {
        return Err("source-not-a-file");
    }
    let head = src.read(path, 0, (st.size as usize).min(64 << 10)).map_err(|e| on_src(e, "source-read"))?;
    let kelf = kelf_of(&head).ok_or("not-a-kernel-elf")?;
    let _unlock = bootfat::fat_unlock(Writer::Updater, "KERNEL.NEW + KELF.SHA + STAGE.REC");
    if !bootfat::allows() {
        return Err("esp-locked");
    }
    heal(&mt)?;
    drop_file(&mt, abslot::OLD)?;
    let earlier = pending(&mut Fat(&mt))?;
    let old = mt.stat(&esp(abslot::NEW)).map_or(0, |s| s.size);
    let first = room(free_of(&mt), old, st.size, earlier, replace)?;
    if first {
        clear(&mt)?;
    }
    let got = match copy(src, &mt, path, st.size) {
        // fuller than its files say
        Err("esp-full") if old != 0 && !first => {
            if earlier && !replace {
                return Err(ONE_ROOM);
            }
            clear(&mt)?;
            copy(src, &mt, path, st.size)
        }
        r => r,
    };
    let (crc, sha, key) = got?;
    let mut row = [0u8; kelfsha::ROW_MAX];
    let rn = kelfsha::row(&kelfsha::Row::new(sha, kelfsha::SLOT_B, key), &mut row); // STAGEWINDOW: the one keyed spelling
    let side = format!("src={} sha={} at={} kelf={:#x}\n", clean(from, 40), clean(src_sha, 8), crate::clock::unix_now().unwrap_or(0), kelf);
    let mut rec = [0u8; abslot::REC_MAX];
    let n = abslot::stage_record(kelf, st.size, crc, &mut rec);
    swap_on(&mut Fat(&mt), &row[..rn], &rec[..n], side.as_bytes())?;
    let short = kelfsha::short(&sha);
    serial_println!("[update] staged kelf={:#x} bytes={} crc={:#010x} row=B sha={} from={} (loader switches after a user restart)", kelf, st.size, crc, core::str::from_utf8(&short).unwrap_or("?"), path);
    Ok(Staged { kelf, bytes: st.size, crc, sha })
}

/// Run a stage; when it fails, the sentence for a person: [`says`], and that nothing is staged now if an update staged
/// earlier is gone.
fn told(from: &str, need: impl Fn() -> u64, f: impl FnOnce() -> Result<Staged, &'static str>) -> Result<Staged, (&'static str, String)> {
    let mt = crate::shell::vfs_mount_table();
    let had = pending(&mut Fat(&mt)) == Ok(true);
    f().map_err(|w| {
        let gone = had && pending(&mut Fat(&mt)) != Ok(true);
        (w, after(says(w, from, need()), gone))
    })
}

/// `s`, and what became of the update staged earlier.
pub(crate) fn after(s: String, gone: bool) -> String {
    if gone { s + " No update is set aside now." } else { s }
}

/// `stage <path>` (STAGEVERB B690, BP-bar-8): stage a kernel ELF as `KERNEL.NEW` through [`stage_image`]. The shell's
/// arm (`shell.rs`) and `tests abimage`'s verb leg call this one fn; `out` is the console line.
pub fn verb(out: &mut dyn FnMut(&str), args: &[&str]) {
    let (path, replace) = match args {
        [p] => (*p, false),
        [p, "replace"] => (*p, true),
        _ => {
            out("usage: stage <path> [replace]   (copies a kernel ELF to /boot/KERNEL.NEW; your next Restart boots it, and the current image comes back if it never reaches the desktop)");
            return;
        }
    };
    let mt = crate::shell::vfs_mount_table();
    match told(path, || mt.stat(path).map_or(0, |s| s.size), || stage_core(&mt, path, path, "-", replace)) {
        Ok(s) => out(&format!("stage {}: staged kelf={:#x} bytes={} crc={:#010x} — Restart when you choose; nothing restarts on its own", path, s.kelf, s.bytes, s.crc)),
        Err((w, said)) => {
            serial_println!("[update] stage {} -> refused:{}", path, w);
            out(&said);
            if w == ONE_ROOM {
                out(&format!("To go on: stage {} replace", path));
            }
        }
    }
}

/// FIXTURESAFE (SR10275): the first slot file now on the ESP that [`unstage`] would remove, with why (`name-exists name=…`), or `None`. The two fixtures
/// that stage and unstage (`tests abimage`, `tests kelfstage`) run only on `None`.
pub fn slot_taken() -> Option<String> {
    let mt = crate::shell::vfs_mount_table();
    [abslot::STAGE, abslot::NEW, NXT, PRV, SIDECAR, abslot::SHUTDOWN].into_iter().find(|n| crate::fs::fixture::taken(&mt, &esp(n)))
        .map(|n| format!("{} name={}", crate::fs::fixture::taken_word(&mt, &esp(n)), n))
}

/// Remove a stage (`tests abimage`'s cleanup; also an operator's "never mind").
pub fn unstage() -> Result<(), &'static str> {
    let mt = crate::shell::vfs_mount_table();
    let _unlock = bootfat::fat_unlock(Writer::Updater, "unstage");
    if !bootfat::allows() {
        return Err("esp-locked");
    }
    heal(&mt)?;
    drop_file(&mt, abslot::STAGE)?;
    drop_file(&mt, abslot::NEW)?;
    kelf_put_row(&mut Fat(&mt), kelfsha::SLOT_B, None)?; // KELFSTAGE: no KERNEL.NEW, no B row
    drop_file(&mt, SIDECAR)?;
    drop_file(&mt, abslot::SHUTDOWN)
}

/// `power::prelude`: the user asked for this restart / shut down. Arms the staged image (only when one is staged).
pub fn note_user_shutdown(action: &str) {
    let mt = crate::shell::vfs_mount_table();
    let stage = match read_rec(&mt, abslot::STAGE) {
        Ok(s) => s,
        Err(e) => {
            serial_println!("[update] shutdown record why=user act={} -> not armed: STAGE.REC {} (the current image boots next)", action, e); // BUSYLEFT (SR10242)
            return;
        }
    };
    if !abslot::staged(stage.as_deref()) {
        return;
    }
    let _unlock = bootfat::fat_unlock(Writer::Updater, "SHUTDOWN.REC why=user");
    let r = if bootfat::allows() { put(&mt, abslot::SHUTDOWN, abslot::REC_USER) } else { Err("esp-locked") };
    match r {
        Ok(()) => serial_println!("[update] shutdown record why=user act={} (the staged image boots next)", action),
        Err(e) => serial_println!("[update] shutdown record why=user act={} -> FAILED {} (the current image boots next)", action, e),
    }
}

/// The boot's DESKTOPBUILT verdict. A PASS on the loader's TRIAL boot of `KERNEL.NEW` promotes it to `KERNEL.ELF`.
pub fn desktop_built(pass: bool) {
    let mt = crate::shell::vfs_mount_table();
    let next = match [kelfsha::NEXT, PRV, NXT].iter().try_fold(false, |a, n| Ok::<_, &'static str>(a | exists(&mt, n)?)) {
        Ok(n) => n,
        Err(e) => {
            serial_println!("[update] desktopbuilt: startup partition {} -> nothing settled or promoted this boot", e); // BUSYLEFT (SR10242)
            return;
        }
    };
    if next {
        // STAGEWINDOW: a promotion or a stage was cut between its steps — settle it before anything reads it.
        let _unlock = bootfat::fat_unlock(Writer::Updater, "settle a cut update");
        if bootfat::allows() {
            if let Err(e) = heal(&mt) {
                serial_println!("[update] settle a cut update -> FAILED {}", e);
            }
        }
    }
    settle(&mt);
    let (stage, shut) = match (read_rec(&mt, abslot::STAGE), read_rec(&mt, abslot::SHUTDOWN)) {
        (Ok(a), Ok(b)) => (a, b),
        _ => {
            serial_println!("[update] desktopbuilt: a record is unreadable -> not promoted this boot (the next boot asks again)"); // BUSYLEFT (SR10242)
            return;
        }
    };
    let staged = abslot::staged(stage.as_deref());
    let trial = shut.as_deref().and_then(|r| abslot::field(r, b"why")) == Some(&b"trial"[..]);
    let booted = crate::tests::kelf_booted_slot();
    if !should_promote(staged, trial, booted) {
        if trial && booted == Some(0) {
            // KELFSTAGE: the loader fell back from a torn KERNEL.NEW to A on its own trial: never promote the torn file.
            serial_println!("[update] trial ran slot=A (the loader fell back from KERNEL.NEW): not promoted");
        }
        return; // no trial, or this boot is the current image: nothing to promote
    }
    let kelf = stage.as_deref().and_then(|r| abslot::field(r, b"kelf")).and_then(abslot::parse_hex).unwrap_or(0);
    let via = if staged { "stage" } else { "kelf-fallback" };
    if !pass {
        serial_println!("[update] trial kelf={:#x} via={} desktopbuilt=FAIL: not promoted (the loader falls back next boot)", kelf, via);
        return;
    }
    match promote(&mt) {
        Ok(k) => serial_println!("[update] promoted NEW -> ELF kelf={:#x} via={} kelfsha={} (desktopbuilt PASS on the trial boot)", kelf, via, k),
        Err(e) => serial_println!("[update] promote kelf={:#x} via={} -> FAILED {} (the loader falls back next boot)", kelf, via, e),
    }
}

/// What [`heal_on`] did (the word on the wire).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Healed {
    Nothing,
    /// A promotion torn between its two renames finished: `KERNEL.NEW -> KERNEL.ELF`, then the record (the word).
    Renamed(&'static str),
    /// `KELF.SHA.NEW` beside a `KERNEL.NEW`: the promotion never reached its renames — the next record dropped.
    NextDropped,
    /// `KELF.SHA.NEW` with no `KERNEL.NEW`: the renames held — the next record committed over `KELF.SHA`.
    NextCommitted,
    /// STAGEKEEP (SR10991): a stage cut inside [`swap_on`]: the update staged earlier is in its place again.
    Earlier,
}

/// Finish a promotion torn between its two renames (no `KERNEL.ELF`, `KERNEL.NEW` present — the image the loader
/// booted in that state) BEFORE anything overwrites or removes `KERNEL.NEW`, which is then the only kernel; and
/// (STAGEWINDOW) settle a `KELF.SHA.NEW` the promotion was cut beside.
pub(crate) fn heal_on<E: Esp>(e: &mut E) -> Result<Healed, &'static str> {
    // BUSYLEFT (SR10242): every read before the first mutation; an unreadable name stops the heal with nothing changed.
    let next = e.has(kelfsha::NEXT)?;
    let elf = e.has(abslot::ELF)?;
    let new = e.has(abslot::NEW)?;
    let prv = e.has(PRV)?;
    let nxt = e.has(NXT)?;
    if elf && prv {
        // Which records were already the new image's is not known: the row and the note go, the record is written plain.
        let rec = e.get(abslot::STAGE)?;
        if new {
            kelf_put_row(e, kelfsha::SLOT_B, None)?;
            e.rm(SIDECAR)?;
            e.rm(abslot::NEW)?;
        }
        if new || !abslot::staged(rec.as_deref()) {
            let mut b = [0u8; abslot::REC_MAX];
            let n = abslot::stage_record(0, 0, 0, &mut b);
            e.put(abslot::STAGE, &b[..n])?;
        }
        e.mv(PRV, abslot::NEW)?;
        e.rm(NXT)?;
        return Ok(Healed::Earlier);
    }
    if nxt {
        e.rm(NXT)?; // a copy that was cut
    }
    if !elf && new {
        let old = if next { None } else { e.get(kelfsha::NAME)? };
        e.mv(abslot::NEW, abslot::ELF).map_err(|_| "heal-rename")?;
        // KELFSTAGE: the record follows the rename. STAGEWINDOW: the next record was written before the renames.
        let k = if next {
            commit_on(e)?;
            "row-A-next"
        } else {
            kelf_promote_on(e, old)
        };
        e.rm(abslot::OLD)?;
        return Ok(Healed::Renamed(k));
    }
    if !next {
        return Ok(Healed::Nothing);
    }
    if new {
        e.rm(kelfsha::NEXT)?;
        Ok(Healed::NextDropped)
    } else {
        commit_on(e)?;
        Ok(Healed::NextCommitted)
    }
}

fn heal(mt: &MountTable) -> Result<(), &'static str> {
    match heal_on(&mut Fat(mt))? {
        Healed::Nothing => {}
        Healed::Renamed(k) => serial_println!("[update] healed a torn promotion: KERNEL.NEW -> KERNEL.ELF kelfsha={}", k),
        Healed::NextDropped => serial_println!("[update] healed a cut promotion: renames never ran, KELF.SHA.NEW dropped (KELF.SHA stands)"),
        Healed::Earlier => serial_println!("[update] healed a cut stage: the update staged earlier is in its place again"),
        Healed::NextCommitted => serial_println!("[update] healed a cut promotion: renames held, KELF.SHA.NEW -> KELF.SHA"),
    }
    Ok(())
}

/// THE PROMOTION (STAGEWINDOW B733: the record write is atomic with it). P1 `KELF.SHA.NEW` := the promoted record
/// (the B row as the A row, no B row), read back — or, with no B row, `KELF.SHA` dropped (`no-record`, never stale);
/// P2 ELF->OLD; P3 NEW->ELF (a failed rename drops `KELF.SHA.NEW`, so the old record stands beside the slots it
/// describes); P4 commit `KELF.SHA.NEW` over `KELF.SHA`; P5 drop OLD and STAGE.REC, `SHUTDOWN.REC := why=promoted`.
/// The loader reads `KELF.SHA.NEW` as the record while it exists: every cut boots `ok` or `unverified` (the state
/// table is in the STAGEWINDOW commit; `tests kelfstage` cuts power after every write). Ok carries the record's word.
pub(crate) fn promote_on<E: Esp>(e: &mut E) -> Result<&'static str, &'static str> {
    if !e.has(abslot::NEW)? {
        return Err("new-missing");
    }
    let cur = e.get(kelfsha::NAME)?; // BUSYLEFT (SR10242): an unreadable record stops the promotion before any change (never "no record")
    e.rm(abslot::OLD)?;
    let word = match cur {
        None => {
            e.rm(kelfsha::NEXT)?;
            "none"
        }
        Some(cur) => {
            let mut out = [0u8; kelfsha::MAX];
            match kelfsha::promoted(&cur, &mut out) {
                Some(n) => {
                    let next = &out[..n];
                    if e.put(kelfsha::NEXT, next).is_err() || e.get(kelfsha::NEXT).ok().flatten().as_deref() != Some(next) {
                        let _ = e.rm(kelfsha::NEXT);
                        return Err("kelfsha-next-write");
                    }
                    "row-A"
                }
                None => {
                    e.rm(kelfsha::NEXT)?;
                    e.rm(kelfsha::NAME).map_err(|_| "kelfsha-drop")?;
                    "dropped-no-B-row"
                }
            }
        }
    };
    let renamed = e
        .mv(abslot::ELF, abslot::OLD)
        .map_err(|_| "rename-elf-old")
        .and_then(|()| e.mv(abslot::NEW, abslot::ELF).map_err(|_| "rename-new-elf"));
    if let Err(w) = renamed {
        let _ = e.rm(kelfsha::NEXT);
        return Err(w);
    }
    if word == "row-A" {
        commit_on(e)?;
    }
    e.rm(abslot::OLD)?;
    e.rm(abslot::STAGE)?;
    e.put(abslot::SHUTDOWN, abslot::REC_PROMOTED).map(|()| word)
}

fn promote(mt: &MountTable) -> Result<&'static str, &'static str> {
    let _unlock = bootfat::fat_unlock(Writer::Updater, "promote KERNEL.NEW -> KERNEL.ELF");
    if !bootfat::allows() {
        return Err("esp-locked");
    }
    drop_file(mt, SIDECAR)?; // UPDATEUI (B726): the kernel's note goes with the stage
    promote_on(&mut Fat(mt))
}

// ── UPDATEUI (rmbp-ledger B726, BP-bar-8) — the System image row's model: status, the sticks, the stage, the set-aside ──

/// A record field's text (`-` when absent).
fn field_str(rec: Option<&[u8]>, key: &[u8]) -> String {
    rec.and_then(|r| abslot::field(r, key)).and_then(|v| core::str::from_utf8(v).ok()).map(String::from).unwrap_or_else(|| String::from("-"))
}

/// A decimal record field.
fn field_dec(rec: Option<&[u8]>, key: &[u8]) -> Option<u64> {
    let v = rec.and_then(|r| abslot::field(r, key))?;
    if v.is_empty() || v.len() > 20 || !v.iter().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(v.iter().fold(0u64, |a, &c| a.wrapping_mul(10).wrapping_add((c - b'0') as u64)))
}

/// A record value: `[A-Za-z0-9._/-]` kept, anything else `_` (a space would end the field), at most `max` bytes.
fn clean(s: &str, max: usize) -> String {
    let mut o: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-') { c } else { '_' }).take(max).collect();
    if o.is_empty() {
        o.push('-');
    }
    o
}

/// The running image, as the loader handed it over (`[boot] kelf slot= hash= sha=`).
#[derive(Clone, Debug)]
pub struct Running {
    pub slot: &'static str,
    pub hash_ok: bool,
    /// The first 8 hex of the sha256 the loader computed over the bytes it jumped to.
    pub sha: String,
}

/// A staged image: `STAGE.REC` and, when its `kelf=` matches, the [`SIDECAR`]'s provenance.
#[derive(Clone, Debug)]
pub struct StageInfo {
    pub kelf: u64,
    pub bytes: u64,
    /// The volume (or path) it was staged from; `-` when the sidecar does not match.
    pub src: String,
    /// The stick's build sha (`SRC.SHA`'s `commit`, 8 hex); `-` from the verb.
    pub sha: String,
    /// Unix seconds of the stage; 0 = the clock was not set.
    pub at: u64,
}

/// What Settings > About > System image shows.
#[derive(Clone, Debug)]
pub struct Status {
    /// `None` = no verdict (a loader older than KELFHASH).
    pub running: Option<Running>,
    pub staged: Option<StageInfo>,
    /// The loader set the trial aside: `Some(boot n)` (0 = the boot is not numbered on this build).
    pub set_aside: Option<u64>,
}

/// The System image row's status (a few small ESP reads: the settings service pass, never a painter).
pub fn status() -> Status {
    let mt = crate::shell::vfs_mount_table();
    let running = crate::tests::kelf_kept().filter(|v| v.present()).map(|v| Running {
        slot: unaos_boot_info::KELF_SLOT_NAMES[v.slot as usize],
        hash_ok: v.hash == unaos_boot_info::KELF_HASH_OK,
        sha: format!("{:02x}{:02x}{:02x}{:02x}", v.sha[0], v.sha[1], v.sha[2], v.sha[3]),
    });
    let stage = read_rec(&mt, abslot::STAGE).unwrap_or(None); // display only: an unreadable record shows as none here and writes nothing
    let side = read_rec(&mt, SIDECAR).unwrap_or(None);
    let shut = read_rec(&mt, abslot::SHUTDOWN).unwrap_or(None);
    let kelf_of_rec = |r: Option<&[u8]>| r.and_then(|r| abslot::field(r, b"kelf")).and_then(abslot::parse_hex);
    let staged = abslot::staged(stage.as_deref()).then(|| {
        let kelf = kelf_of_rec(stage.as_deref()).unwrap_or(0);
        let mine = kelf_of_rec(side.as_deref()) == Some(kelf);
        let s = if mine { side.as_deref() } else { None };
        StageInfo { kelf, bytes: field_dec(stage.as_deref(), b"bytes").unwrap_or(0), src: field_str(s, b"src"), sha: field_str(s, b"sha"), at: field_dec(s, b"at").unwrap_or(0) }
    });
    let fell = staged.is_none() && shut.as_deref().and_then(|r| abslot::field(r, b"why")) == Some(&b"fallback"[..]) && exists(&mt, abslot::NEW).unwrap_or(false);
    let set_aside = fell.then(|| field_dec(side.as_deref(), b"fell").unwrap_or(0));
    Status { running, staged, set_aside }
}

/// This boot's number (SELFDIAG's), 0 when the build does not number its boots.
fn boot_n() -> u64 {
    #[cfg(feature = "selfdiag")]
    {
        crate::bootwit::state().1
    }
    #[cfg(not(feature = "selfdiag"))]
    {
        0
    }
}

/// At the boot's DESKTOPBUILT verdict: the first boot after the loader's fallback notes which boot it was (`fell=` in
/// the [`SIDECAR`], once) — the row then says "set aside (boot <n>)" on every later boot. `Some(n)` when it wrote.
fn settle(mt: &MountTable) -> Option<u64> {
    // BUSYLEFT (SR10242): any record unreadable -> nothing written (the provenance note is never rebuilt from nothing).
    let (Ok(stage), Ok(shut), Ok(new), Ok(side)) = (read_rec(mt, abslot::STAGE), read_rec(mt, abslot::SHUTDOWN), exists(mt, abslot::NEW), read_rec(mt, SIDECAR)) else {
        serial_println!("[update] set-aside note: a record is unreadable -> not written this boot");
        return None;
    };
    if abslot::staged(stage.as_deref()) || shut.as_deref().and_then(|r| abslot::field(r, b"why")) != Some(&b"fallback"[..]) || !new {
        return None;
    }
    if side.as_deref().and_then(|r| abslot::field(r, b"fell")).is_some() {
        return None;
    }
    let n = boot_n();
    let base = side.as_deref().map(|r| String::from(core::str::from_utf8(r).unwrap_or("").trim_end())).filter(|s| !s.is_empty()).unwrap_or_else(|| String::from("src=- sha=- at=0 kelf=0x0"));
    let line = format!("{} fell={}\n", base, n);
    let _unlock = bootfat::fat_unlock(Writer::Updater, "UPDATE.REC fell=");
    let r = if bootfat::allows() { put(mt, SIDECAR, line.as_bytes()) } else { Err("esp-locked") };
    let kelf = side.as_deref().and_then(|r| abslot::field(r, b"kelf")).and_then(abslot::parse_hex).unwrap_or(0);
    match r {
        Ok(()) => serial_println!("[update] set aside kelf={:#x} boot={} (the trial never reached the desktop; Settings > About offers Remove)", kelf, n),
        Err(e) => serial_println!("[update] set aside kelf={:#x} boot={} -> note FAILED {}", kelf, n, e),
    }
    r.ok().map(|_| n)
}

/// A removable volume carrying a stageable image and its build stamp.
#[derive(Clone, Debug)]
pub struct Candidate {
    /// The leaf under `/volumes`.
    pub vol: String,
    /// The image's full path.
    pub image: String,
    /// The stick's build sha (8 hex): `SRC.SHA`'s `commit` line, else the head of its digest line.
    pub sha: String,
}

/// `SRC.SHA` (selfhost's stamp: line 1 `<64 hex>  SRC.TGZ`, then `commit <sha>`): its 8-hex build sha.
fn src_sha(text: &[u8]) -> Option<String> {
    let t = core::str::from_utf8(text).ok()?;
    let mut lines = t.lines();
    let digest = lines.next()?.split_whitespace().next()?;
    if digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let commit = lines.find_map(|l| {
        let mut it = l.split_whitespace();
        match (it.next(), it.next()) {
            (Some("commit"), Some(v)) if v.len() >= 8 && v.bytes().all(|c| c.is_ascii_hexdigit()) => Some(v),
            _ => None,
        }
    });
    Some(String::from(&commit.unwrap_or(digest)[..8]).to_ascii_lowercase())
}

/// One volume's verdict: its image (`KERNEL.ELF`, else an `UnaOS-*.img`) and its `SRC.SHA`.
fn probe(src: &MountTable, vol: &str) -> Result<Candidate, &'static str> {
    let root = format!("/volumes/{}", vol);
    let rows = src.read_dir(&root).map_err(|e| on_src(e, "volume-unreadable"))?;
    let file = |e: &&DirEnt| e.kind == NodeKind::File;
    let image = rows.iter().filter(file).find(|e| e.name.eq_ignore_ascii_case(abslot::ELF)).or_else(|| {
        rows.iter().filter(file).find(|e| {
            let n = e.name.to_ascii_lowercase();
            n.starts_with("unaos-") && n.ends_with(".img")
        })
    });
    let image = image.ok_or("no-image")?;
    let sha = rows.iter().filter(file).find(|e| e.name.eq_ignore_ascii_case("SRC.SHA")).ok_or("no-src-sha")?;
    let text = src.read(&format!("{}/{}", root, sha.name), 0, 512).map_err(|e| on_src(e, "src-sha-unreadable"))?;
    let sha = src_sha(&text).ok_or("src-sha-bad")?;
    Ok(Candidate { vol: String::from(vol), image: format!("{}/{}", root, image.name), sha })
}

/// The volumes among `vols` (leaves under `/volumes` in `src`) that carry a stageable image and its `SRC.SHA`.
pub fn candidates_in(src: &MountTable, vols: &[String]) -> Vec<Candidate> {
    vols.iter().filter_map(|v| probe(src, v).ok()).collect()
}

/// The pane's list: the removable volumes mounted now that carry a stageable image and its `SRC.SHA`.
pub fn volumes() -> Vec<Candidate> {
    let mt = crate::shell::vfs_mount_table();
    candidates_in(&mt, &crate::fs::removable::mounted_names())
}

/// Stage `/volumes/<vol>`'s image through `src`: the administrator gate the `stage` verb's arm asks (R100), the
/// volume's probe (an image and its `SRC.SHA`), then [`stage_image`]'s own path. One wire line either way; `Err` is the
/// sentence for a person ([`says`]), the code goes to the wire only.
pub fn stage_from_in(src: &MountTable, vol: &str, replace: bool) -> Result<Staged, String> {
    let mut sha = String::from("-");
    let need = core::cell::Cell::new(0);
    let r = told(vol, || need.get(), || {
        #[cfg(feature = "login")]
        crate::fs::users::admin_authority("stage")?;
        let c = probe(src, vol)?;
        sha = c.sha.clone();
        need.set(src.stat(&c.image).map_or(0, |s| s.size));
        stage_core(src, &c.image, &c.vol, &c.sha, replace)
    });
    match &r {
        Ok(_) => serial_println!("[update] ui stage from={} sha={} -> staged", vol, sha),
        Err((w, _)) => serial_println!("[update] ui stage from={} sha={} -> refused:{}", vol, sha, w),
    }
    r.map_err(|(_, said)| said)
}

/// A write to the startup partition failed: full and busy are told apart, anything else keeps the step's own word.
fn on_esp(e: VfsError, step: &'static str) -> &'static str {
    match e {
        VfsError::Backend("nospace") => "esp-full",
        VfsError::Backend(crate::fs::vfs::BUSY) => "esp-busy",
        _ => step,
    }
}

/// The same for a read of the volume the image comes from.
fn on_src(e: VfsError, step: &'static str) -> &'static str {
    if e == VfsError::Backend(crate::fs::vfs::BUSY) { "source-busy" } else { step }
}

/// NOUPDATEWORDS (LEDGER SR10718): what a person is told when the stage of an image from `from` stopped with the code
/// `w`; `need` = the image's size in bytes.
pub fn says(w: &'static str, from: &str, need: u64) -> String {
    const SAME: &str = "The UnaOS you are running was not changed.";
    match w {
        w if w.contains(' ') => String::from(w), // a sentence already (`bootfat::no_update`)
        "not-admin" => String::from("Only an administrator can update UnaOS."),
        "no-admin-session" => String::from("Log in as an administrator to update UnaOS."),
        "no-image" | "source-missing" | "source-not-a-file" => format!("There is no UnaOS image on {}.", from),
        "no-src-sha" | "src-sha-bad" => format!("{} does not say which UnaOS it holds: its SRC.SHA file is missing or damaged. Make it again.", from),
        "not-a-kernel-elf" => format!("The image on {} is damaged or is not UnaOS. Make it again.", from),
        "source-busy" => format!("{} is busy. Try again.", from),
        "volume-unreadable" | "src-sha-unreadable" | "source-read" | "source-short" => format!("{} could not be read. Connect it again and try again. {}", from, SAME),
        "esp-full" => format!("The startup partition is full. The update needs {} MB free there. {}", (need >> 20) + 1, SAME),
        "esp-busy" => format!("The startup partition is busy. Try again. {}", SAME),
        "esp-unreadable" | "kelfsha-unreadable" => format!("The startup partition could not be read. Try again. {}", SAME),
        "new-reread" | "new-verify" => format!("The update was not copied correctly to the startup partition and will not be used. Try again. {}", SAME),
        _ => format!("The update could not be written to the startup partition. Try again. {}", SAME),
    }
}

/// [`says`] for the pane's Remove.
pub fn says_remove(w: &'static str) -> String {
    match w {
        "not-admin" | "no-admin-session" | "esp-busy" => says(w, "", 0),
        _ => String::from("The set-aside image could not be removed from the startup partition. Try again."),
    }
}

/// The pane's Remove on a set-aside image: [`unstage`] (`KERNEL.NEW`, the records and the sidecar go).
pub fn remove_set_aside() -> Result<(), &'static str> {
    #[cfg(feature = "login")]
    let r = crate::fs::users::admin_authority("unstage").and_then(|()| unstage()); // review R1 (SR10298): it picks the next boot's kernel
    #[cfg(not(feature = "login"))]
    let r = unstage();
    match r {
        Ok(()) => serial_println!("[update] ui remove -> removed"),
        Err(w) => serial_println!("[update] ui remove -> refused:{}", w),
    }
    r
}

/// The fixture's stand-in for the LOADER's fallback write (`abslot::Write::Fallback`: `why=fallback`, `STAGE.REC`
/// removed), then the next boot's [`settle`]. `Some(boot n)` when the note was written.
pub fn fixture_fallback() -> Option<u64> {
    let mt = crate::shell::vfs_mount_table();
    {
        let _unlock = bootfat::fat_unlock(Writer::Updater, "fixture: the loader's fallback write");
        if !bootfat::allows() || drop_file(&mt, abslot::STAGE).is_err() || put(&mt, abslot::SHUTDOWN, abslot::REC_FALLBACK).is_err() {
            return None;
        }
    }
    settle(&mt)
}
