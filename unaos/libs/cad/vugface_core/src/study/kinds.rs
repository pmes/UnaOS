// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The study screen: natural frequencies and buckling on the screen (FEA-KINDS) (VUGFACE-STUDY-SPLIT SR1507: moved whole from study.rs).

use super::*;

// ---- FEA-KINDS (SR1495): natural frequencies and buckling on the screen ----

/// A shown natural-frequency or buckling result: the study and the document text it ran on, the solve (doc_core's), the
/// seconds, the mode shown, the surface (each boundary T6 as four triangles), the shown mode drawn at `scale` (mm for
/// the shape's largest motion: fea_core `SHAPE_DRAWN` of the bounding diagonal; a mode has no size) and each node's
/// colour (the shown mode's motion relative to its largest: never stress).
#[derive(Clone)]
pub struct ShownKind {
    pub id: String,
    pub text: String,
    pub solved: KindSolved,
    pub secs: f64,
    pub at: usize,
    pub surface: Arc<Model>,
    pub tris: Vec<[u32; 3]>,
    pub drawn: Option<Arc<Model>>,
    pub colours: Vec<[u8; 3]>,
    pub scale: f64,
}

/// The shown kind result is the open screen's study, on the document's text it ran on.
pub fn kind_current<X: Face>(view: &View<X>) -> bool {
    let Some(k) = &view.study.kind else { return false };
    current(view).is_some_and(|(_, id, ..)| id == k.id) && k.text == text_of(view)
}

/// A kind result made showable.
pub fn kind_of_shown(id: String, text: String, solved: KindSolved, secs: f64) -> Result<ShownKind, String> {
    let m = solved.mesh.mesh();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    for b in &m.boundary {
        let n = b.nodes;
        tris.extend([[n[0], n[3], n[5]], [n[3], n[1], n[4]], [n[5], n[4], n[2]], [n[3], n[4], n[5]]]);
    }
    let pos: Vec<[f64; 3]> = m.nodes.iter().map(|p| [p.x, p.y, p.z]).collect();
    let surface = Arc::new(Model::from_triangles(&pos, &tris).map_err(|e| format!("{e:?}"))?);
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &m.nodes {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    let diag = libm::sqrt((0..3).map(|k| (hi[k] - lo[k]) * (hi[k] - lo[k])).sum());
    let scale = step125(fea_core::kinds::SHAPE_DRAWN * diag).max(f64::MIN_POSITIVE);
    let n = m.nodes.len();
    // FEA-CONDUCTION (SR1736): temperatures are coloured from the coldest to the hottest, once.
    let colours = heat::colours(&solved.answer).unwrap_or_else(|| vec![ramp(0.0); n]);
    Ok(ShownKind { id, text, solved, secs, at: 0, surface, tris, drawn: None, colours, scale })
}

/// Show mode `j`: its relative colours and, when drawn, its shape.
pub(super) fn set_mode<X: Face>(view: &mut View<X>, j: usize) {
    let deformed = view.study.deformed;
    let Some(k) = view.study.kind.as_mut() else { return };
    if matches!(k.solved.answer, KindAnswer::Heat(_)) {
        return;
    }
    if j >= k.solved.answer.count() {
        k.colours = vec![ramp(0.0); k.colours.len()];
        k.drawn = None;
        return;
    }
    k.at = j;
    let shape = k.solved.answer.shape(j);
    k.colours = shape.iter().map(|u| ramp(u.mag())).collect();
    k.drawn = None;
    if deformed {
        let m = k.solved.mesh.mesh();
        let pos: Vec<[f64; 3]> = m.nodes.iter().zip(shape).map(|(p, u)| [p.x + u.x * k.scale, p.y + u.y * k.scale, p.z + u.z * k.scale]).collect();
        k.drawn = Model::from_triangles(&pos, &k.tris).ok().map(Arc::new);
    }
}

/// The pointer's reading on a mode: the motion there relative to the mode's largest (never MPa).
pub(super) fn kind_reading(k: &ShownKind, tri: u32) -> String {
    let Some(t) = k.tris.get(tri as usize) else { return String::new() };
    if let KindAnswer::Heat(h) = &k.solved.answer {
        return heat::reading(h, t);
    }
    if k.at >= k.solved.answer.count() {
        return String::new();
    }
    let shape = k.solved.answer.shape(k.at);
    let r = t.iter().map(|&i| shape.get(i as usize).map_or(0.0, |u| u.mag())).sum::<f64>() / 3.0;
    format!("relative motion {:.2} of the most (mode {})", r, k.at + 1)
}

/// The kind result's sentences in order: fea_core's result lines, the shown mode's own, its trust, how it is drawn, the
/// keys, the size.
pub fn kind_lines<X: Face>(view: &View<X>, k: &ShownKind) -> Vec<String> {
    let a = &k.solved.answer;
    let mut out = k.solved.lines();
    if a.count() > 0 {
        out.extend(a.mode_lines(k.at));
        out.extend(doc_core::kind_trust_lines(&k.solved, k.at));
        let others = if a.count() > 1 { "; [ ] the other modes" } else { "" };
        out.push(match view.study.deformed {
            true => format!("drawn: its largest motion shown as {} mm (a mode has no size){others}", plain(k.scale)),
            false => format!("drawn: as designed (v: the shape){others}"),
        });
    }
    if let KindAnswer::Heat(h) = a {
        out.extend(doc_core::kind_trust_lines(&k.solved, 0));
        out.push(format!("{} temperatures, solved in {} s; a support that holds the part gives its stress too", h.temperatures.at.len(), num(k.secs)));
        return out;
    }
    out.push(format!("{} degrees of freedom, solved in {} s", a.dofs(), num(k.secs)));
    out
}

pub(super) const KIND_TITLE: &str = "relative motion (a mode has no size)";

pub(super) fn kind_legend_foot<X: Face>(view: &View<X>, k: &ShownKind) -> f32 {
    if !k.solved.answer.draws() {
        return 8.0;
    }
    let h = view.size.1 as f32;
    let tcols = (((panel_x0(view.size.0) - 24.0) / ADV) as usize).min(((LEGEND_PX - 12.0) / ADV) as usize);
    let ncols = ((LEGEND_PX - 12.0) / ADV) as usize;
    let title = wrap(&kind_title(k).to_uppercase(), tcols).len() as f32;
    let notes: usize = kind_notes(k).iter().map(|n| wrap(&n.to_uppercase(), ncols).len()).sum();
    8.0 + title * LINE_PX + 4.0 + (h * 0.22).clamp(80.0, 240.0) + 10.0 + notes as f32 * LINE_PX
}

pub(super) fn kind_title(k: &ShownKind) -> &'static str {
    if matches!(k.solved.answer, KindAnswer::Heat(_)) { heat::TITLE } else { KIND_TITLE }
}

pub(super) fn kind_notes(k: &ShownKind) -> Vec<String> {
    if matches!(k.solved.answer, KindAnswer::Heat(_)) {
        return vec!["cividis: dark blue cold, yellow hot".to_string()];
    }
    vec!["not stress: the colours are the shown mode's motion against its largest".to_string()]
}

/// The kind sentences shown, paged as [`sentence_page`] pages the stress result's.
pub fn kind_page<X: Face>(view: &View<X>, k: &ShownKind, ly: f32) -> (Vec<String>, f32) {
    let h = view.size.1 as f32;
    let fcols = ((panel_x0(view.size.0) - 24.0) / ADV) as usize;
    let mut lines: Vec<String> = Vec::new();
    for sen in kind_lines(view, k) {
        lines.extend(wrap(&sen.to_uppercase(), fcols));
    }
    let fit = libm::floorf((h - 6.0 - ly) / LINE_PX).max(2.0) as usize;
    if lines.len() <= fit {
        let top = h - 6.0 - LINE_PX * lines.len() as f32;
        return (lines, top);
    }
    let per = fit - 1;
    let pages = lines.len().div_ceil(per);
    let page = view.study.page.min(pages - 1);
    let first = page * per;
    let mut shown: Vec<String> = lines[first..(first + per).min(lines.len())].to_vec();
    let more = format!("lines {}-{} of {}: PageDown / PageUp", first + 1, first + shown.len(), lines.len());
    shown.extend(wrap(&more.to_uppercase(), fcols));
    let top = h - 6.0 - LINE_PX * shown.len() as f32;
    (shown, top)
}

/// The kind result's free area: the relative legend, its notes, the sentences.
pub(super) fn kind_free<X: Face>(view: &View<X>, k: &ShownKind, l: &mut Layout) {
    let h = view.size.1 as f32;
    let x0 = panel_x0(view.size.0);
    let ink = rgba(palette_core::TEXT_PRIMARY.1);
    let dim = rgba(palette_core::TEXT_SECONDARY.1);
    let fcols = ((x0 - 24.0) / ADV) as usize;
    let mut ly = 8.0;
    // SR1505: with no mode shape (the core's `draws`), the sentences only: no motion legend, no bar, no notes.
    if !k.solved.answer.draws() {
        let _ = (h, dim);
        let (shown, top) = kind_page(view, k, ly);
        let mut sy = top;
        for line in shown {
            l.runs.push(Run { x: 12.0, y: sy, text: line, col: ink, halo: true });
            sy += LINE_PX;
        }
        return;
    }
    for line in wrap(&kind_title(k).to_uppercase(), fcols.min(((LEGEND_PX - 12.0) / ADV) as usize)) {
        l.runs.push(Run { x: 12.0, y: ly, text: line, col: ink, halo: true });
        ly += LINE_PX;
    }
    let bh = (h * 0.22).clamp(80.0, 240.0);
    let by = ly + 4.0;
    l.bar = Some((14.0, by, 14.0, bh));
    let relative = ["1 the most", "0.8", "0.6", "0.4", "0.2", "0 none"];
    let labels = heat::labels(&k.solved.answer).unwrap_or_else(|| relative.map(String::from).to_vec());
    for (i, lab) in labels.iter().enumerate() {
        l.runs.push(Run { x: 34.0, y: by + bh * i as f32 / 5.0 - 5.0, text: lab.to_uppercase(), col: ink, halo: true });
    }
    ly = by + bh + 10.0;
    let ncols = ((LEGEND_PX - 12.0) / ADV) as usize;
    for n in kind_notes(k) {
        for line in wrap(&n.to_uppercase(), ncols) {
            l.runs.push(Run { x: 12.0, y: ly, text: line, col: dim, halo: true });
            ly += LINE_PX;
        }
    }
    let (shown, top) = kind_page(view, k, ly);
    let mut sy = top;
    for line in shown {
        l.runs.push(Run { x: 12.0, y: sy, text: line, col: ink, halo: true });
        sy += LINE_PX;
    }
}
