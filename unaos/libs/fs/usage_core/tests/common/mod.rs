// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! The AMBERUSAGE fixture: a UnaFS volume BUILT HERE (nothing outside the test is touched): a home with documents
//! and a media folder, a big old video, files with kept versions, a Trash filled through trash_core's own `trash`, a
//! program under /apps. The clock is fixed (unafs's clock hook) so the volume is the same bytes on every run.

#![allow(dead_code)]

use trash_core::{Attr, Ctx, Node, TrashFs};
use unafs::fs::FileSystemError;
use unafs::{AttributeValue, BLOCK_SIZE, FileKind, MemDevice, UnaFS};
use usage_core::model::{Budget, Config, Usage, build};
use usage_core::unafs_walk::UnaFsHeld;

/// The fixture's "now" (2027-01-15).
pub const NOW: u64 = 1_800_000_000;
pub const DAY: u64 = 86_400;
pub const BS: usize = BLOCK_SIZE as usize;

fn clock() -> u64 {
    NOW
}

pub fn fixed_clock() {
    unafs::clock::set_clock_hook(clock);
}

/// trash_core's I/O seam over the test's own volume (the shape of Matrix's `Vault`; a test cannot link Matrix
/// without a dependency cycle).
pub struct TestVault<'a>(pub &'a mut UnaFS<MemDevice>);

fn e<E: core::fmt::Debug>(x: E) -> String {
    format!("{x:?}")
}

impl TestVault<'_> {
    /// Absent is `Ok(None)`; any other refusal is said (trash_core's contract, SR10242).
    fn find(&mut self, path: &str) -> Result<Option<u64>, String> {
        match self.0.resolve_path(path) {
            Ok(id) => Ok(Some(id)),
            Err(FileSystemError::NotFound | FileSystemError::RootMissing) => Ok(None), // a name miss (unafs::presence)
            Err(x) => Err(e(x)),
        }
    }
    fn at(&mut self, path: &str) -> Result<(u64, String), String> {
        Ok((self.0.resolve_path(trash_core::parent(path)).map_err(e)?, trash_core::leaf(path).to_string()))
    }
}

impl TrashFs for TestVault<'_> {
    fn stat(&mut self, path: &str) -> Result<Option<Node>, String> {
        let Some(id) = self.find(path)? else { return Ok(None) };
        let dir = self.0.read_inode(id).map_err(e)?.kind == FileKind::Directory;
        Ok(Some(Node { dir, id: Some(id) }))
    }
    fn mkdir(&mut self, path: &str) -> Result<(), String> {
        let (p, n) = self.at(path)?;
        self.0.mkdir(p, n).map(|_| ()).map_err(e)
    }
    fn rename(&mut self, src: &str, dst: &str) -> Result<(), String> {
        let (sp, sn) = self.at(src)?;
        let (dp, dn) = self.at(dst)?;
        self.0.rename(sp, &sn, dp, &dn).map(|_| ()).map_err(e)
    }
    fn set_attr(&mut self, path: &str, key: &str, v: Attr) -> Result<(), String> {
        let id = self.0.resolve_path(path).map_err(e)?;
        let v = match v {
            Attr::Str(s) => AttributeValue::String(s),
            Attr::Int(i) => AttributeValue::Int(i),
        };
        self.0.set_attribute(id, key.into(), v).map(|_| ()).map_err(e)
    }
    fn get_attr(&mut self, path: &str, key: &str) -> Result<Option<Attr>, String> {
        let Some(id) = self.find(path)? else { return Ok(None) };
        Ok(match self.0.get_attribute(id, key).map_err(e)? {
            Some(AttributeValue::String(s)) => Some(Attr::Str(s)),
            Some(AttributeValue::Int(i)) => Some(Attr::Int(i)),
            _ => None,
        })
    }
    fn remove_attr(&mut self, path: &str, key: &str) {
        if let Ok(id) = self.0.resolve_path(path) {
            let _ = self.0.remove_attribute(id, key);
        }
    }
    fn query(&mut self, q: &str) -> Result<Vec<(u64, String)>, String> {
        Ok(self.0.query(q).map_err(e)?.into_iter().map(|h| (h.inode_id, h.path)).collect())
    }
    fn list(&mut self, dir: &str) -> Result<Vec<String>, String> {
        let id = self.0.resolve_path(dir).map_err(e)?;
        Ok(self.0.ls(id).map_err(e)?.into_iter().map(|c| c.name).collect())
    }
    fn unlink(&mut self, path: &str) -> Result<(), String> {
        let (p, n) = self.at(path)?;
        self.0.unlink(p, &n).map(|_| ()).map_err(e)
    }
    fn rmdir(&mut self, path: &str) -> Result<(), String> {
        let (p, n) = self.at(path)?;
        self.0.rmdir(p, &n).map(|_| ()).map_err(e)
    }
    fn read_file(&mut self, path: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(id) = self.find(path)? else { return Ok(None) };
        let size = self.0.read_inode(id).map_err(e)?.size;
        self.0.read_data(id, 0, size).map(Some).map_err(e)
    }
    fn write_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        if self.0.resolve_path(path).is_ok() {
            self.unlink(path)?;
        }
        self.append_file(path, bytes)
    }
    fn append_file(&mut self, path: &str, bytes: &[u8]) -> Result<(), String> {
        let id = match self.0.resolve_path(path) {
            Ok(id) => id,
            Err(_) => {
                let (p, n) = self.at(path)?;
                self.0.create_file(p, n).map_err(e)?
            }
        };
        let off = self.0.read_inode(id).map_err(e)?.size;
        self.0.write_data(id, off, bytes).map_err(e)
    }
}

pub fn dir(fs: &mut UnaFS<MemDevice>, path: &str) -> u64 {
    if let Ok(id) = fs.resolve_path(path) {
        return id;
    }
    let (p, n) = path.rsplit_once('/').unwrap();
    let pid = dir(fs, if p.is_empty() { "/" } else { p });
    fs.mkdir(pid, n.into()).unwrap()
}

/// A file of `blocks` blocks of byte `b`, its times set to `mtime`.
pub fn file(fs: &mut UnaFS<MemDevice>, path: &str, blocks: usize, b: u8, mtime: u64) -> u64 {
    let (p, n) = path.rsplit_once('/').unwrap();
    let pid = dir(fs, p);
    let id = fs.create_file(pid, n.into()).unwrap();
    if blocks > 0 {
        fs.write_data(id, 0, &vec![b; blocks * BS]).unwrap();
    }
    fs.set_times(id, mtime, mtime, mtime).unwrap();
    id
}

/// Replace `count` blocks at block `at` of the file (a version is kept of the old contents, dated `old_mtime`).
pub fn overwrite(fs: &mut UnaFS<MemDevice>, id: u64, at: usize, count: usize, b: u8, old_mtime: u64) {
    fs.set_times(id, old_mtime, old_mtime, old_mtime).unwrap();
    fs.write_data(id, (at * BS) as u64, &vec![b; count * BS]).unwrap();
}

/// Trash `path` at time `when` through trash_core's own body.
pub fn trash(fs: &mut UnaFS<MemDevice>, path: &str, when: u64) {
    let cx = Ctx { home: "/home/una", user: "una", now: when };
    trash_core::trash(&mut TestVault(fs), &cx, path).unwrap();
}

/// The fixture volume (8 MiB, 2048 blocks of 4096 bytes), versioning on (as every bound kernel mount).
pub fn volume() -> UnaFS<MemDevice> {
    fixed_clock();
    let mut fs = UnaFS::format(MemDevice::new(), 8).unwrap();
    fs.set_versioning(true);
    file(&mut fs, "/apps/TOOL.ELF", 2, 0x7f, NOW - 400 * DAY);
    file(&mut fs, "/home/una/Documents/report.pdf", 3, 1, NOW - 40 * DAY);
    let notes = file(&mut fs, "/home/una/Documents/notes.txt", 4, 2, NOW - 90 * DAY);
    overwrite(&mut fs, notes, 0, 1, 3, NOW - 90 * DAY); // version 1: kept 1
    overwrite(&mut fs, notes, 1, 1, 4, NOW - 30 * DAY); // version 2: kept 1
    let draft = file(&mut fs, "/home/una/Documents/draft.odt", 2, 5, NOW - 200 * DAY);
    overwrite(&mut fs, draft, 0, 2, 6, NOW - 200 * DAY); // version: kept 2
    file(&mut fs, "/home/una/Media/photo.jpg", 6, 7, NOW - 3 * DAY);
    file(&mut fs, "/home/una/Media/song.mp3", 10, 8, NOW - 20 * DAY);
    file(&mut fs, "/home/una/Media/holiday-2019.mp4", 60, 9, NOW - 3 * 365 * DAY);
    // A disk about three quarters full (recent things: none of them is an "old" candidate).
    for (i, b) in [400usize, 300, 200].into_iter().enumerate() {
        file(&mut fs, &format!("/home/una/Films/film-{i}.mkv"), b, 20 + i as u8, NOW - (10 + 20 * i as u64) * DAY);
    }
    for i in 0..10u64 {
        file(&mut fs, &format!("/home/una/Music/track-{i:02}.flac"), 12, 30, NOW - (5 + i) * DAY);
    }
    for i in 0..30u64 {
        file(&mut fs, &format!("/home/una/Pictures/img-{i:02}.jpg"), 4, 31, NOW - (1 + i) * DAY);
    }
    file(&mut fs, "/home/una/Downloads/installer.dmg", 150, 32, NOW - 200 * DAY);
    file(&mut fs, "/home/una/old-scan.png", 5, 10, NOW - 100 * DAY);
    file(&mut fs, "/home/una/old-project/a.txt", 3, 11, NOW - 300 * DAY);
    file(&mut fs, "/home/una/old-project/b.txt", 1, 12, NOW - 300 * DAY);
    trash(&mut fs, "/home/una/old-scan.png", NOW - 10 * DAY);
    trash(&mut fs, "/home/una/old-project", NOW - 5 * DAY);
    let t = fs.resolve_path("/home/una/.Trash").unwrap();
    fs.set_times(t, NOW, NOW, NOW).unwrap();
    fs
}

pub fn config() -> Config {
    Config { now: NOW, old_days: Some(365), old_min_blocks: 8, whole_volume: true }
}

pub fn usage_of(fs: &mut UnaFS<MemDevice>) -> Usage {
    build(&mut UnaFsHeld::new(fs), "/", &Budget::default(), config()).unwrap()
}

/// A clone of the volume (mounted again from its bytes): a test removes on the clone and compares.
pub fn clone_of(fs: &UnaFS<MemDevice>) -> UnaFS<MemDevice> {
    let mut f = UnaFS::mount(MemDevice::from_bytes(fs.device().as_bytes().to_vec())).unwrap();
    f.set_versioning(true);
    f
}

pub fn unlink(fs: &mut UnaFS<MemDevice>, path: &str) -> Result<u64, FileSystemError> {
    let (p, n) = path.rsplit_once('/').unwrap();
    let pid = fs.resolve_path(if p.is_empty() { "/" } else { p })?;
    fs.unlink(pid, n)
}

/// Fill the volume with one appended file (versioning OFF while filling, so the fill removes no version — the
/// unattended-drop finding) until `free_blocks()` is `left`.
pub fn fill_to(fs: &mut UnaFS<MemDevice>, left: u64) {
    fs.set_versioning(false);
    let pid = dir(fs, "/fill");
    let id = fs.create_file(pid, "fill.bin".into()).unwrap();
    let mut off = 0u64;
    while fs.free_blocks() > left {
        if fs.write_data(id, off, &vec![0xEE; BS]).is_err() {
            break;
        }
        off += BLOCK_SIZE;
    }
    fs.set_versioning(true);
}

// ---- the frames for Peter (moved here from tests/card.rs by AMBERTHUMBS SR1484: cards and cells share them) ----

/// The words drawn by the kernel's own text engine with the repo's Inter (the labelled frames; never pinned).
pub struct FontText(font_core::ui::Engine<'static>);

impl FontText {
    pub fn new() -> FontText {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../fonts/inter/InterVariable.ttf");
        let bytes: &'static [u8] = Box::leak(std::fs::read(path).expect("fonts/inter").into_boxed_slice());
        let mut e = font_core::ui::Engine::new(8 << 20);
        e.set_px_per_pt(1.0);
        e.add_face("Inter", font_core::ui::Role::Sans, false, font_core::Font::parse(bytes).unwrap());
        FontText(e)
    }
}

impl usage_core::face::Text for FontText {
    fn text(&mut self, px: &mut [u8], w: u32, h: u32, s: &str, x: i32, baseline: i32, rgba: [u8; 4], clip: (i32, i32)) {
        let ink = ((rgba[0] as u32) << 16) | ((rgba[1] as u32) << 8) | rgba[2] as u32;
        let style = font_core::ui::Style::new(font_core::ui::Role::Sans, false, 11.0);
        let mut put = |qx: i32, qy: i32, a: u8| {
            if qx < clip.0 || qx >= clip.1 || qx < 0 || qy < 0 || qx as u32 >= w || qy as u32 >= h {
                return;
            }
            let o = ((qy as u32 * w + qx as u32) * 4) as usize;
            for k in 0..3 {
                let (fg, bg) = (rgba[k] as u32, px[o + k] as u32);
                px[o + k] = ((fg * a as u32 + bg * (255 - a as u32) + 127) / 255) as u8;
            }
        };
        self.0.draw_with(s.as_bytes(), style, x as f32, baseline as f32, Some(clip.1 as f32), None, ink, &mut put);
    }
    fn width(&mut self, s: &str) -> Option<i32> {
        Some(self.0.measure(s.as_bytes(), font_core::ui::Style::new(font_core::ui::Role::Sans, false, 11.0)).ceil() as i32)
    }
}

/// A frame as PNG, by pixel_core's own encoder.
pub fn png(px: &[u8], w: i32, h: i32) -> Vec<u8> {
    let mut e = pixel_core::png::encode::PngEncoder::new_rgba(w as u32, h as u32).unwrap();
    let (mut out, mut piece) = (Vec::new(), Vec::new());
    for row in px.chunks(w as usize * 4) {
        e.push_row(row).unwrap();
        while e.next_piece(&mut piece) {
            out.extend_from_slice(&piece);
        }
    }
    e.finish().unwrap();
    while e.next_piece(&mut piece) {
        out.extend_from_slice(&piece);
    }
    out
}
