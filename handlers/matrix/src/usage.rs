// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Matrix — shared-core. AMBERUSAGE (SR1358; R140: "it should integrate with the file browser and be fully
//! interactive"): the Finder's BY-SIZE VIEW. Every behaviour (the walk, the map, the list, the selection, the
//! outdated-first list, the words, the pixels) is `usage_core`'s; this file is the platform arm only: it builds the
//! model over the Finder's own walker (`StdVolume`) or a UnaFS vault, and turns the view's requests into the
//! Finder's EXISTING verbs.
//!
//! The interlock is the Finder's own: the view's Delete is `Finder::run_verb(FsVerb::Delete, path, None, false)`,
//! which answers `NeedsConfirm`; only the person's confirmation re-issues it with `confirmed: true`, and a confirmed
//! Delete is the ONE Trash (trash_core through the attached vault), refused with no vault. Nothing here deletes.
//!
//! AMBERHOVER (SR1380): [`BusPreviews`] answers the card's preview hook on the host over the roads that already
//! exist — Facet decodes a picture (`FacetCommand::ImageOpen` / `ImageRender`, the delegation Matrix already makes,
//! finder.rs `facet_delegation`), Stria opens a film or a sound paused (`SMessage::MediaPoster`: its length and its
//! first picture), and a text's head is read through this handler's own `StdVolume`. It NEVER waits: a request goes
//! out on the bus and the hook answers Pending until the answer has come in; an answer that never comes is Pending
//! forever; a refusal is no preview (the card's facts stand, no error words). One request in flight.

use std::path::PathBuf;

use bandy::state::{FsOutcome, FsVerb};
use usage_core::model::{Budget, Config, Refusal, build};
use usage_core::{Effect, Face, Input, Plan};

use crate::finder::Finder;
use crate::volume::StdVolume;

/// What the view's request became.
#[derive(Debug, Clone, PartialEq)]
pub enum Routed {
    /// The Finder's answer to a Delete of `path` (`NeedsConfirm` until the person confirms).
    Delete { path: String, outcome: FsOutcome },
    /// Show `path`: the Finder lists the folder it is in.
    Reveal { path: String, folder: String },
    /// The person opened this file's kept versions (the view shows them; restoring is Quarry's / the shell's verb).
    Versions(String),
    /// The person asked to remove these candidates: the plan, for a performer. Not carried out here.
    Plan(Plan),
}

/// The by-size view of one folder or vault.
pub struct UsageView {
    pub face: Face,
}

fn folder_of(path: &str) -> String {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some((p, _)) => p.to_string(),
        None => String::new(),
    }
}

impl UsageView {
    /// The view of a folder under a host root (workspace-relative `rel`, `""` = the root), through the Finder's walker.
    pub fn of_folder(root: PathBuf, rel: &str, config: Config, w: i32, h: i32) -> Result<UsageView, Refusal> {
        let mut vol = StdVolume::new(root);
        let usage = build(&mut vol, rel, &Budget::default(), Config { whole_volume: false, ..config })?;
        Ok(UsageView { face: Face::new(usage, w, h) })
    }

    /// The view of a whole UnaFS vault (the hidden parts included).
    pub fn of_vault<D: unafs::BlockDevice>(fs: &mut unafs::UnaFS<D>, config: Config, w: i32, h: i32) -> Result<UsageView, Refusal> {
        let usage = build(&mut usage_core::unafs_walk::UnaFsHeld::new(fs), "/", &Budget::default(), Config { whole_volume: true, ..config })?;
        Ok(UsageView { face: Face::new(usage, w, h) })
    }

    /// One event: the view's requests routed into the Finder's verbs. `confirmed` is the person's answer to the
    /// Finder's confirmation (false on every first ask).
    pub fn input(&mut self, finder: &Finder, ev: Input, confirmed: bool) -> Vec<Routed> {
        self.face.input(ev).into_iter().flat_map(|fx| route(finder, fx, confirmed)).collect()
    }
}

/// Route one effect into the Finder.
pub fn route(finder: &Finder, fx: Effect, confirmed: bool) -> Vec<Routed> {
    match fx {
        Effect::Trash(paths) => paths
            .into_iter()
            .map(|path| {
                let outcome = finder.run_verb(FsVerb::Delete, &path, None, confirmed);
                Routed::Delete { path, outcome }
            })
            .collect(),
        Effect::Reveal(path) => {
            let folder = folder_of(&path);
            vec![Routed::Reveal { path, folder }]
        }
        Effect::Versions(p) => vec![Routed::Versions(p)],
        Effect::Plan(p) => vec![Routed::Plan(p)],
    }
}

// ---------------------------------------------------------------------------------------------------------------
// AMBERHOVER (SR1380): the host's answer to the card's preview hook.

use bandy::{FacetCommand, FacetView, FacetZoom, Origin, SMessage};
use usage_core::card::{Ask, Preview, PreviewKind, Previews, Still};

/// A request the face's loop puts on the bus (Matrix speaks the existing verbs: no new message).
#[derive(Debug, Clone)]
pub enum Outgoing {
    Facet(FacetCommand),
    Media(SMessage),
}

#[derive(Debug, Clone)]
struct Flight {
    path: String,
    kind: PreviewKind,
    receipt: u64,
    url: String,
    handle: Option<u64>,
    box_w: u32,
    box_h: u32,
    length: Option<u64>,
    answer: Option<Preview>,
}

/// The host's [`Previews`]: requests out on the bus, answers folded in, never a wait.
pub struct BusPreviews {
    root: PathBuf,
    principal: Origin,
    next: u64,
    flight: Option<Flight>,
    out: Vec<Outgoing>,
}

impl BusPreviews {
    /// Previews for the folder view anchored at `root` (the paths the card asks are relative to it), asked for by
    /// `principal`.
    pub fn new(root: PathBuf, principal: Origin) -> BusPreviews {
        BusPreviews { root, principal, next: 0, flight: None, out: Vec::new() }
    }

    /// What to put on the bus now.
    pub fn take_outgoing(&mut self) -> Vec<Outgoing> {
        std::mem::take(&mut self.out)
    }

    fn abs(&self, rel: &str) -> PathBuf {
        let r = rel.trim_start_matches('/');
        if r.is_empty() { self.root.clone() } else { self.root.join(r) }
    }

    /// Close what the current request holds open (a Facet handle, a paused Stria session).
    fn release(&mut self) {
        if let Some(f) = self.flight.take() {
            match f.kind {
                PreviewKind::Picture => {
                    if let (Some(handle), None) = (f.handle, &f.answer) {
                        self.out.push(Outgoing::Facet(FacetCommand::ImageClose { handle }));
                    }
                }
                PreviewKind::Film | PreviewKind::Sound if f.answer.is_none() => self.out.push(Outgoing::Media(SMessage::MediaStop { url: f.url })),
                _ => {}
            }
        }
    }

    /// Facet's answers (anything not ours is ignored).
    pub fn on_facet(&mut self, c: &FacetCommand) {
        let Some(f) = self.flight.as_mut() else { return };
        match c {
            FacetCommand::ImageOpened { receipt_id, handle, .. } if *receipt_id == f.receipt && f.answer.is_none() => {
                f.handle = Some(*handle);
                let view = FacetView { zoom: FacetZoom::Fit, pan_x: 0, pan_y: 0, quarter_turns: 0, flip_h: false, flip_v: false };
                self.out.push(Outgoing::Facet(FacetCommand::ImageRender { receipt_id: f.receipt, handle: *handle, width: f.box_w, height: f.box_h, view }));
            }
            FacetCommand::ImageRendered { receipt_id, handle, width, height, rgba } if *receipt_id == f.receipt && f.answer.is_none() => {
                f.answer = Some(match fit_still(*width, *height, rgba, f.box_w, f.box_h) {
                    Some(still) => Preview::Still { still, length_ns: None },
                    None => Preview::None,
                });
                self.out.push(Outgoing::Facet(FacetCommand::ImageClose { handle: *handle }));
            }
            FacetCommand::ImageError { receipt_id, handle, .. } if *receipt_id == f.receipt && f.answer.is_none() => {
                f.answer = Some(Preview::None);
                if let Some(h) = handle.or(f.handle) {
                    self.out.push(Outgoing::Facet(FacetCommand::ImageClose { handle: h }));
                }
            }
            _ => {}
        }
    }

    /// Stria's answers (anything not ours is ignored).
    pub fn on_media(&mut self, m: &SMessage) {
        let Some(f) = self.flight.as_mut() else { return };
        match m {
            SMessage::MediaOpened { url, duration_ns, width, .. } if *url == f.url && f.answer.is_none() => {
                f.length = Some(*duration_ns);
                if f.kind == PreviewKind::Sound || *width == 0 {
                    f.answer = Some(Preview::Length(*duration_ns));
                    self.out.push(Outgoing::Media(SMessage::MediaStop { url: f.url.clone() }));
                }
            }
            SMessage::MediaFrame { url, width, height, rgba, .. } if *url == f.url && f.answer.is_none() && *width > 0 && *height > 0 => {
                f.answer = Some(match fit_still(*width, *height, rgba, f.box_w, f.box_h) {
                    Some(still) => Preview::Still { still, length_ns: f.length },
                    None => Preview::None,
                });
                self.out.push(Outgoing::Media(SMessage::MediaStop { url: f.url.clone() }));
            }
            SMessage::MediaError { url, .. } if *url == f.url && f.answer.is_none() => {
                f.answer = Some(Preview::None);
            }
            _ => {}
        }
    }
}

impl Previews for BusPreviews {
    fn preview(&mut self, ask: &Ask) -> Preview {
        if ask.kind == PreviewKind::Text {
            let vol = StdVolume::new(self.root.clone());
            let Some(bytes) = vol.head(ask.path.trim_start_matches('/'), ask.max_bytes as u64) else { return Preview::None };
            let text = String::from_utf8_lossy(&bytes);
            return Preview::Lines(text.lines().take(ask.max_lines as usize).map(|l| l.replace('\t', "    ")).collect());
        }
        if let Some(f) = &self.flight {
            if f.path == ask.path && f.kind == ask.kind {
                return f.answer.clone().unwrap_or(Preview::Pending);
            }
        }
        // A new item: what the last one held open is closed; ONE request in flight.
        self.release();
        self.next += 1;
        let receipt = crate::finder::FACET_RECEIPT_TAG | (1 << 48) | self.next;
        let abs = self.abs(&ask.path);
        let url = format!("file://{}", abs.display());
        match ask.kind {
            PreviewKind::Picture => self.out.push(Outgoing::Facet(FacetCommand::ImageOpen {
                receipt_id: receipt,
                principal: self.principal.clone(),
                path: abs.to_string_lossy().into_owned(),
            })),
            PreviewKind::Film | PreviewKind::Sound => self.out.push(Outgoing::Media(SMessage::MediaPoster { url: url.clone() })),
            PreviewKind::Text => {}
        }
        self.flight = Some(Flight {
            path: ask.path.clone(),
            kind: ask.kind,
            receipt,
            url,
            handle: None,
            box_w: ask.max_w,
            box_h: ask.max_h,
            length: None,
            answer: None,
        });
        Preview::Pending
    }
}

/// A `w x h` RGBA picture fitted inside `bw x bh` (aspect kept) with THE one nearest resampler, `yuv_core::scale`
/// (a packed RGBA frame sampled as a mono `Picture<u32>`). `None` for a picture whose bytes do not match its size.
pub fn fit_still(w: u32, h: u32, rgba: &[u8], bw: u32, bh: u32) -> Option<Still> {
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || bw == 0 || bh == 0 || rgba.len() != w * h * 4 {
        return None;
    }
    if w <= bw as usize && h <= bh as usize {
        return Some(Still { w: w as u32, h: h as u32, rgba: rgba.to_vec() });
    }
    let r = yuv_core::scale::fit(w, h, bw as usize, bh as usize);
    let packed: Vec<u32> = rgba.chunks_exact(4).map(|p| u32::from_ne_bytes([p[0], p[1], p[2], p[3]])).collect();
    let pic = yuv_core::Picture { w, h, y: &packed, u: &[], v: &[], y_stride: w, uv_stride: 0, ss: (0, 0), mono: true, bit_depth: 8, full: true };
    let (mut ry, mut ru, mut rv) = (vec![0u32; r.w], vec![0u32; r.w], vec![0u32; r.w]);
    let mut out = vec![0u8; r.w * r.h * 4];
    yuv_core::scale::nearest_rows(&pic, r.w, r.h, &mut ry, &mut ru, &mut rv, |row, p| {
        for (c, px) in p.y[..r.w].iter().enumerate() {
            out[(row * r.w + c) * 4..(row * r.w + c) * 4 + 4].copy_from_slice(&px.to_ne_bytes());
        }
    });
    Some(Still { w: r.w as u32, h: r.h as u32, rgba: out })
}
