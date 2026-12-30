// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The study screen: the words of a result, the layout and the paint (VUGFACE-STUDY-SPLIT SR1507: moved whole from study.rs).

use super::*;

// ---- the words of a result ----

/// Where the estimate E the safety band uses came from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EstimateFrom {
    /// The coarser mesh's check (fea_core `Check::Done`'s estimate).
    Check,
    /// The patch gap alone (no coarser mesh was checked).
    PatchGap,
    /// The patch gap alone: a coarser mesh was checked and the peak is somewhere else on it (SR1589).
    Moved,
}

/// MEASURE C3: THE SAFETY SENTENCE, one place. `factor` against `strength` (MPa, `field` "yield" or "ultimate") of
/// material `lib`, `e` the peak's estimate: within [1 / (1 + e), 1 / (1 - e)] it is "close to 1" and nothing is said
/// of yielding; below, "the part yields at the peak"; above, "the part does not yield". The band's figure is named.
pub fn safety_words(factor: f64, strength: f64, field: &str, lib: &str, recalled: bool, e: f64, from: EstimateFrom) -> String {
    safety_words_of("the part", &num(factor), factor, strength, field, lib, recalled, e, from)
}

/// [`safety_words`] of `who` (FEA-MULTIMATERIAL SR1588: one body of several, by its id), its number said as `figure`
/// (SR1589: with the places it is read away from).
#[allow(clippy::too_many_arguments)]
fn safety_words_of(who: &str, figure: &str, factor: f64, strength: f64, field: &str, lib: &str, recalled: bool, e: f64, from: EstimateFrom) -> String {
    let lo = 1.0 / (1.0 + e);
    let hi = if e < 1.0 { 1.0 / (1.0 - e) } else { f64::INFINITY };
    let est = match from {
        EstimateFrom::Check => format!("the estimate {}", fea_core::peak::percent(e, true)),
        EstimateFrom::PatchGap => format!("the patch gap {} (no coarser mesh was checked)", fea_core::peak::percent(e, true)),
        EstimateFrom::Moved => format!("the patch gap {} (the peak moved on the coarser mesh)", fea_core::peak::percent(e, true)),
    };
    let head = format!("factor of safety {figure} against {field} {} MPa ({lib}{})", plain(strength), if recalled { ", recalled" } else { "" });
    if factor < lo {
        format!("{head}: below 1 by more than {est}: {who} yields at the peak")
    } else if factor > hi {
        format!("{head}: above 1 by more than {est}: {who} does not yield")
    } else {
        format!("{head}: close to 1: within {est}, it cannot be said whether {who} yields")
    }
}

/// A face of `mesh` as the document writes it.
pub(super) fn face_said<X: Face>(view: &View<X>, mesh: &volmesh_core::VolMesh, id: Id) -> String {
    mesh.face_ref(id).ok().and_then(|rf| doc_core::face_word(&view.design.journal.doc, &rf)).unwrap_or_else(|| "a face".into())
}

/// SR1589: the figures a person reads, of the part or of one body, with everything that must travel with them.
pub(super) struct Said<'a> {
    pub who: &'a str,
    pub lib: &'a str,
    /// The peak (MPa) and the safety as READ (away from `settled`'s places when it names any).
    pub peak: f64,
    pub safety: &'a Result<fea_core::Safety, material_core::MaterialError>,
    pub trust: &'a PeakTrust,
    pub settled: Option<&'a fea_core::Settled>,
    /// The factor governs where the peak is not a reliable number.
    pub at_singular: bool,
    pub face: &'a dyn Fn(Id) -> String,
}

impl Said<'_> {
    /// The peak, never without the places it is read away from; None when it is not a reliable number.
    pub fn peak_line(&self) -> Option<String> {
        let f = format!("peak stress {} MPa", num(self.peak));
        self.trust.singular.is_none().then(|| self.settled.map(|x| x.away_words(&f, self.face)).unwrap_or(f))
    }

    /// The factor of safety, never without the places it is read away from; what was left out; what to do about a corner.
    pub fn safety_lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        let left = self.settled.and_then(|x| x.left_out_words(self.who));
        if let Some(w) = self.settled.and_then(|x| x.silent_words(self.face)) {
            out.push(format!("factor of safety: {w}"));
            out.extend(left);
            return out;
        }
        let (e, from) = match &self.trust.check {
            Check::Done { estimate, .. } => (*estimate, EstimateFrom::Check),
            Check::Moved { .. } => (self.trust.patch_gap, EstimateFrom::Moved),
            _ => (self.trust.patch_gap, EstimateFrom::PatchGap),
        };
        let places = self.settled.filter(|_| left.is_some());
        out.push(match self.safety {
            Ok(_) if self.at_singular => "factor of safety: not given: it governs at the same point as the peak, which is not a reliable number".to_string(),
            Ok(sf) => match sf.factor {
                Some(f) => {
                    let field = match sf.strength.field {
                        material_core::Field::Yield => "yield",
                        material_core::Field::Ultimate => "ultimate strength",
                        _ => "strength",
                    };
                    let figure = places.map(|x| x.away_words(&num(f), self.face)).unwrap_or_else(|| num(f));
                    let who = if left.is_some() { format!("{}, away from those places,", self.who) } else { self.who.to_string() };
                    // MATERIAL-HOT (SR1913): what is left of it, and where.
                    let (strength, lib) = match sf.strength.at {
                        Some(at) => (num(sf.strength.value).parse().unwrap_or(sf.strength.value), format!("{} at {} C", self.lib, num(at))),
                        None => (sf.strength.value, self.lib.to_string()),
                    };
                    safety_words_of(&who, &figure, f, strength, field, &lib, sf.recalled, e, from)
                }
                None => format!("{}: nothing is in tension", places.map(|x| x.away_words("no factor of safety", self.face)).unwrap_or_else(|| "no factor of safety".to_string())),
            },
            Err(m @ material_core::MaterialError::Hot { .. }) => format!("no factor of safety: {}", m.to_string().trim_start_matches("Hot: ")), // MATERIAL-HOT (SR1913)
            Err(m) => format!("no factor of safety: {} states no strength ({m})", self.lib),
        });
        // MATERIAL-BOLTS (SR1912)
        if self.safety.as_ref().is_ok_and(|s| !self.at_singular && s.factor.is_some() && s.strength.basis == material_core::Basis::Typical) {
            out.push(format!("the strength it is read against is a typical one of {}, not the least such a metal may have: a part can yield sooner", self.lib));
        }
        if let Some(x) = places {
            out.push(x.after_words().to_string());
        }
        out.extend(left);
        out
    }
}

/// The result's sentences block, in order: fea_core's `PeakTrust` sentences verbatim, the rounding-floor line when the
/// answer stands there (FEA-SCALE SR1470, F2: fea_core `Cost::floor_sentence`, never on a study that met the tolerance),
/// the safety line, the outside-linear and coarse-mesh lines, the size. A singular peak's figure appears in none
/// (MEASURE C1).
pub fn result_lines<X: Face>(view: &View<X>, s: &Shown) -> Vec<String> {
    if view.study.forces {
        return force_lines(view, s);
    }
    if !s.solved.bodies.is_empty() {
        return bonded::lines(view, s); // FEA-MULTIMATERIAL (SR1588)
    }
    let r = &s.solved.result;
    let away = s.solved.away.as_ref();
    let settled = away.map(|a| &a.settled);
    let safety = settled.map(|x| &x.safety).unwrap_or(&r.safety);
    let lib = cache(view).and_then(|c| c.studies.iter().find(|x| x.id == s.id).map(|x| x.lib.clone())).unwrap_or_default();
    let face = |id: Id| face_said(view, s.solved.mesh.mesh(), id);
    let said = Said {
        who: "the part",
        lib: &lib,
        peak: settled.map(|x| x.worst.von_mises).unwrap_or(r.worst.von_mises),
        safety,
        trust: away.map(|a| &a.peak).unwrap_or(&s.solved.peak),
        settled,
        at_singular: safety.as_ref().is_ok_and(|sf| s.singular && (sf.on_support || s.zone.get(sf.node).copied().unwrap_or(false))),
        face: &face,
    };
    // SR1589: with places named, why the highest stress of all is no figure (when it is none), then the peak that is read
    // and how far to trust it; with no verdict, the field's own statement.
    let mut out = match away {
        Some(a) if a.settled.silent().is_none() => {
            let raw = s.solved.peak.singular.and_then(|_| s.solved.peak.sentences().pop());
            raw.into_iter().chain(said.peak_line()).chain(a.peak.sentences()).collect()
        }
        // FEA-WARM-SHARE (SR1907): no stress, no peak to speak of.
        Some(a) if a.settled.free.is_some() => Vec::new(),
        _ => s.solved.peak.sentences(),
    };
    out.extend(r.cost.floor_sentence());
    out.extend(said.safety_lines());
    if let Some((x, c)) = cache(view).and_then(|x| x.studies.iter().find(|x| x.id == s.id)).and_then(|x| Some((x, x.cycle?))) {
        out.extend(fatigue::lines(&said, s.solved.judged_as(0, &x.material), c, x, s.solved.swing.first(), None)); // FEA-FATIGUE (SR1733)
    }
    // FEA-THERMAL (SR1518): under a temperature the strength compared with is the source's, at room temperature.
    if let Some(out_t) = temperature_line(view, s, &lib) {
        out.push(out_t);
        out.extend(doc_core::strength_lines(&s.solved.judged)); // MATERIAL-HOT (SR1913)
    }
    out.extend(s.solved.heat.iter().flat_map(|h| h.stress_lines())); // FEA-CONDUCTION (SR1736)
    // THREAD-CALLOUT (SR1671): a thread on the body is a note, and the mesh was the plain cylinder's.
    out.extend(cache(view).and_then(|c| c.studies.iter().find(|x| x.id == s.id)).and_then(|x| doc_core::thread::study_words(&x.threads)));
    if let Some(o) = &r.outside_linear {
        let strain = matches!(o.tripped, fea_core::Tripped::Strain | fea_core::Tripped::Both);
        let disp = matches!(o.tripped, fea_core::Tripped::Displacement | fea_core::Tripped::Both);
        if strain {
            out.push(match s.zone.get(r.worst.node).copied().unwrap_or(false) {
                true => "beyond linear: the stress passes the yield strength at the singular point; a linear study says nothing past yield".to_string(),
                false => format!("beyond linear: the stress passes the yield strength {} MPa; a linear study says nothing past yield", mpa(o.yield_strength)),
            });
        }
        if disp {
            out.push(format!("beyond linear: the largest displacement {} mm passes {} mm (a share of the body's size); a linear study assumes small ones", num(o.displacement.value), num(o.displacement.limit)));
        }
    }
    out.extend(coarse_lines(view, s.solved.mesh.mesh(), &r.coarse));
    out.push(format!("{} degrees of freedom, solved in {} s", r.cost.dofs, num(s.secs)));
    out
}

/// The coarse-mesh flags of a mesh, one sentence per (measure, have, want), its faces named.
pub(super) fn coarse_lines<X: Face>(view: &View<X>, mesh: &volmesh_core::VolMesh, coarse: &[fea_core::MeshTooCoarse]) -> Vec<String> {
    let mut out = Vec::new();
    let mut groups: Vec<(fea_core::Measure, f64, f64, Vec<String>)> = Vec::new();
    for c in coarse {
        let word = face_said(view, mesh, c.face);
        match groups.iter_mut().find(|g| g.0 == c.measure && g.1 == c.have && g.2 == c.want) {
            Some(g) => g.3.push(word),
            None => groups.push((c.measure, c.have, c.want, vec![word])),
        }
    }
    for (m, have, want, faces) in groups {
        let what = match m {
            fea_core::Measure::Across => "across",
            fea_core::Measure::PerQuarterTurn => "per quarter turn",
        };
        out.push(format!("mesh coarser than asked: {} element edges {what} on {} ({} wanted)", count(have), faces.join(", "), count(want)));
    }
    out
}

/// The legend's lines under the bar: the map, the zone (when singular), the shape.
pub fn legend_notes<X: Face>(view: &View<X>, s: &Shown) -> Vec<String> {
    let mut out = vec!["cividis: dark blue low, yellow high".to_string()];
    if free(s) {
        out.push("there is no stress to speak of: the colours show rounding".into());
    } else if s.singular {
        out.push(match named(s) {
            true => "the top colour also marks the places left out (below)".into(),
            false => "the top colour also marks the zone around the singular point".into(),
        });
    }
    out.push(match view.study.deformed {
        true => format!("shape: deformed, displacements drawn {} times their size", plain(s.scale)),
        false => "shape: as designed (v: deformed)".into(),
    });
    out
}

/// The legend's six labels top to bottom (MPa): the top `above <top> MPa` when the peak is singular.
pub fn legend_labels(s: &Shown) -> Vec<String> {
    (0..6)
        .map(|k| {
            let v = s.top - (s.top - s.lo) * k as f64 / 5.0;
            if k == 0 && s.singular { format!("above {} MPa", num(v)) } else { format!("{} MPa", num(v)) }
        })
        .collect()
}

// ---- layout and paint ----

/// The study panel's left edge (surface px): the right third, at least 240 px, at most half the width.
pub fn panel_x0(width: u32) -> f32 {
    let w = width as f32;
    w - (w * 0.34).max(240.0).min(w * 0.5)
}

/// The legend's column width (surface px): its notes wrap inside it, the model is framed right of it.
pub const LEGEND_PX: f32 = 176.0;

/// One run of text: where, the text (as drawn: upper-cased), its colour, and a dark halo.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub x: f32,
    pub y: f32,
    pub text: String,
    pub col: [u8; 4],
    pub halo: bool,
}

/// Words wrapped into lines of at most `cols` characters (a word longer than a line is cut).
pub fn wrap(s: &str, cols: usize) -> Vec<String> {
    let cols = cols.max(1);
    let mut out = Vec::new();
    let mut cur = String::new();
    for w in s.split(' ') {
        let mut w = w.to_string();
        while w.chars().count() > cols {
            if !cur.is_empty() {
                out.push(core::mem::take(&mut cur));
            }
            let head: String = w.chars().take(cols).collect();
            w = w.chars().skip(cols).collect();
            out.push(head);
        }
        if cur.is_empty() {
            cur = w;
        } else if cur.chars().count() + 1 + w.chars().count() <= cols {
            cur.push(' ');
            cur.push_str(&w);
        } else {
            out.push(core::mem::take(&mut cur));
            cur = w;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// What the screen draws over the model, measured: every text run, the legend bar's box, the peak ring's centre.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub runs: Vec<Run>,
    /// x, y, width, height of the legend's bar.
    pub bar: Option<(f32, f32, f32, f32)>,
    pub ring: Option<(f32, f32)>,
    pub pin: Option<(f32, f32)>,
    /// The cursor row's band (y, height) in the panel.
    pub band: Option<(f32, f32)>,
    /// The running job's bar (y, fraction).
    pub progress: Option<(f32, f64)>,
}

/// The panel's status lines: the running job, the step's prompt or the list, the pinned / hovered reading, the stale
/// rule, the last word.
pub fn status_lines<X: Face>(view: &View<X>) -> Vec<(String, bool)> {
    let st = &view.study;
    let mut out = Vec::new();
    if let Some(r) = &st.running {
        out.push((format!("solving: {} (Esc stops)", r.words), false));
    }
    match &st.mode {
        Mode::Draft(d) => out.push((prompt(d), false)),
        Mode::Choose { what, at } => {
            let items: Vec<String> = match what {
                Choice::Material => material_core::Library::builtin().iter().map(|m| material_line(&m.id)).collect(),
                Choice::Support => SUPPORT_KINDS.iter().map(|s| s.to_string()).collect(),
                Choice::Load => LOAD_KINDS.iter().map(|s| s.to_string()).chain([joint::NAME.to_string()]).chain((0..HEAT_KINDS.len()).map(|i| heat::name(&heat::kind_default(i)).to_string())).collect(),
            };
            let name = match what {
                Choice::Material => "the material",
                Choice::Support => "the support's kind",
                Choice::Load => "the load's kind",
            };
            out.push((format!("choose {name} (Up / Down, Enter; Esc cancels):"), false));
            for (i, it) in items.iter().enumerate() {
                out.push((format!("{}{it}", if i == *at { "> " } else { "  " }), false));
            }
        }
        Mode::Rows => {}
    }
    // A reading is shown only while the result it read is current (a stale result shows no figure anywhere); a reading
    // of a face (no result) always.
    let result_shown = st.shown.is_some();
    let live = is_current(view) || !result_shown;
    if let Some(p) = st.pinned.as_ref().filter(|_| live) {
        out.push((format!("pinned {}", p.words), false));
    } else if let Some(h) = st.hover.as_ref().filter(|h| live || !h.words.contains(" MPa")) {
        out.push((h.words.clone(), false));
    }
    if st.shown.as_ref().is_some_and(|s| current(view).is_some_and(|(_, id, ..)| id == s.id)) && !is_current(view) {
        out.push(("the result is out of date: the model or the study changed after it ran; r runs it again".into(), false));
    }
    if let Some((w, c)) = &st.status {
        out.push((w.clone(), *c));
    }
    out
}

/// THE LAYOUT of the open screen at the view's size: the panel's rows and status (wrapped inside the panel), the legend
/// and the result's sentences (wrapped inside the free area, the sentences from the foot upward), the peak label.
pub fn layout<X: Face>(view: &View<X>) -> Layout {
    let mut l = Layout::default();
    if !view.study.open || yields(view) {
        return l;
    }
    let (w, h) = (view.size.0 as f32, view.size.1 as f32);
    let x0 = panel_x0(view.size.0);
    let ink = rgba(palette_core::TEXT_PRIMARY.1);
    let dim = rgba(palette_core::TEXT_SECONDARY.1);
    let bad = rgba(palette_core::STATUS_CRITICAL);
    let pcols = ((w - x0 - 12.0) / ADV) as usize;
    // The panel: rows from the top, the status after them.
    let mut y = 6.0;
    let rs = rows(view);
    let cursor = view.study.row.min(rs.len().saturating_sub(1));
    for (i, r) in rs.iter().enumerate() {
        let lines = wrap(&r.words.to_uppercase(), pcols);
        if i == cursor && view.study.mode == Mode::Rows {
            l.band = Some((y - 2.0, lines.len() as f32 * LINE_PX));
        }
        for line in lines {
            l.runs.push(Run { x: x0 + 6.0, y, text: line, col: if r.critical { bad } else if i == cursor { ink } else { dim }, halo: false });
            y += LINE_PX;
        }
    }
    y += LINE_PX * 0.5;
    if let Some(r) = &view.study.running {
        l.progress = Some((y, r.fraction));
        y += LINE_PX;
    }
    let words = status_lines(view);
    let options = words.iter().filter(|x| x.0.starts_with("> ") || x.0.starts_with("  ")).count();
    let mut said: Vec<(Vec<String>, bool)> = words.into_iter().map(|(s, crit)| (wrap(&s.to_uppercase(), pcols), crit)).collect();
    if let Mode::Choose { at, .. } = view.study.mode {
        fit_choice(&mut said, options, at, libm::floorf((h - 10.0 - y) / LINE_PX).max(0.0) as usize + 1, pcols);
    }
    for (lines, crit) in said {
        for line in lines {
            l.runs.push(Run { x: x0 + 6.0, y, text: line, col: if crit { bad } else { ink }, halo: false });
            y += LINE_PX;
        }
    }
    // FEA-KINDS (SR1495): a natural-frequency or buckling result's legend and sentences.
    if kind_current(view) {
        if let Some(k) = view.study.kind.as_ref() {
            kind_free(view, k, &mut l);
        }
        return l;
    }
    // The free area: the legend and the sentences on a current result.
    if !is_current(view) {
        return l;
    }
    let Some(s) = view.study.shown.as_ref() else { return l };
    let fcols = ((x0 - 24.0) / ADV) as usize;
    let mut ly = 8.0;
    for line in wrap(&"von Mises stress (MPa)".to_uppercase(), fcols.min(((LEGEND_PX - 12.0) / ADV) as usize)) {
        l.runs.push(Run { x: 12.0, y: ly, text: line, col: ink, halo: true });
        ly += LINE_PX;
    }
    let bh = (h * 0.22).clamp(80.0, 240.0);
    let by = ly + 4.0;
    l.bar = Some((14.0, by, 14.0, bh));
    let labels = legend_labels(s);
    let lcols = ((x0 - 40.0) / ADV) as usize;
    for (k, lab) in labels.iter().enumerate() {
        let t: String = lab.to_uppercase().chars().take(lcols).collect();
        l.runs.push(Run { x: 34.0, y: by + bh * k as f32 / 5.0 - 5.0, text: t, col: ink, halo: true });
    }
    ly = by + bh + 10.0;
    let ncols = ((LEGEND_PX - 12.0) / ADV) as usize;
    for n in legend_notes(view, s) {
        for line in wrap(&n.to_uppercase(), ncols) {
            l.runs.push(Run { x: 12.0, y: ly, text: line, col: dim, halo: true });
            ly += LINE_PX;
        }
    }
    let (shown, top) = sentence_page(view, s, ly);
    let mut sy = top;
    for line in shown {
        l.runs.push(Run { x: 12.0, y: sy, text: line, col: ink, halo: true });
        sy += LINE_PX;
    }
    // The peak: a ring and its label (no number when singular), inside the free area.
    let wp = peak_point(view, s);
    if let Some((px, py)) = view.project_f64(wp) {
        let (px, py) = (px as f32, py as f32);
        if px >= 0.0 && px < x0 && py >= 0.0 && py < h {
            l.ring = Some((px, py));
            let label = match read_peak(s) {
                None if free(s) => "no stress to speak of (below)".to_string(),
                None => "peak: not a reliable number (below)".to_string(),
                Some((v, false)) => format!("peak {} MPa", num(v)),
                Some((v, true)) => format!("peak {} MPa away from the places left out (below)", num(v)),
            }
            .to_uppercase();
            // Beside the ring when it fits right of it; else left of it, never into the legend's column; else under
            // it, wrapped to the room between the legend's column and the panel.
            let tw = ADV * label.chars().count() as f32;
            let white = rgba(palette_core::PURE_WHITE);
            if px + 14.0 + tw <= x0 - 4.0 {
                l.runs.push(Run { x: px + 14.0, y: (py - 5.0).clamp(0.0, h - 10.0), text: label, col: white, halo: true });
            } else if px - 14.0 - tw >= LEGEND_PX {
                l.runs.push(Run { x: px - 14.0 - tw, y: (py - 5.0).clamp(0.0, h - 10.0), text: label, col: white, halo: true });
            } else {
                let room = ((x0 - 4.0 - LEGEND_PX) / ADV).max(1.0) as usize;
                let lines = wrap(&label, room);
                let widest = lines.iter().map(|x| x.chars().count()).max().unwrap_or(0) as f32 * ADV;
                let lx = (px - widest * 0.5).clamp(LEGEND_PX, (x0 - 4.0 - widest).max(LEGEND_PX));
                let mut ly = (py + 12.0).min(h - 10.0 - LINE_PX * (lines.len() as f32 - 1.0));
                for line in lines {
                    l.runs.push(Run { x: lx, y: ly, text: line, col: white, halo: true });
                    ly += LINE_PX;
                }
            }
        }
    }
    if let Some(p) = &view.study.pinned {
        if let Some((px, py)) = view.project_f64(shown_point(view, s, p.at)) {
            l.pin = Some((px as f32, py as f32));
        }
    }
    l
}

/// MATERIAL-BOLTS (SR1912): a list longer than the `room` (lines) under the rows: the options nearest the one it stands `at` stay, and how many
/// are out of sight each way is said.
fn fit_choice(said: &mut Vec<(Vec<String>, bool)>, n: usize, at: usize, room: usize, cols: usize) {
    let Some(first) = said.iter().position(|x| x.0.first().is_some_and(|w| w.starts_with("CHOOSE "))).map(|i| i + 1) else { return };
    let tall = |said: &[(Vec<String>, bool)]| said.iter().map(|x| x.0.len()).sum::<usize>();
    let note = |above: usize, below: usize| wrap(&format!("({above} more above, {below} more below)").to_uppercase(), cols);
    let (mut above, mut below) = (0, 0);
    while tall(said) + if above + below > 0 { note(above, below).len() } else { 0 } > room && n - above - below > 1 {
        let left = n - above - below;
        if at - above > left - 1 - (at - above) {
            said.remove(first);
            above += 1;
        } else {
            said.remove(first + left - 1);
            below += 1;
        }
    }
    if above + below > 0 {
        said.insert(first + n - above - below, (note(above, below), false));
    }
}

/// The legend's foot (surface px): its title, bar and notes.
pub(super) fn legend_foot<X: Face>(view: &View<X>, s: &Shown) -> f32 {
    let h = view.size.1 as f32;
    let tcols = (((panel_x0(view.size.0) - 24.0) / ADV) as usize).min(((LEGEND_PX - 12.0) / ADV) as usize);
    let ncols = ((LEGEND_PX - 12.0) / ADV) as usize;
    let title = wrap(&"von Mises stress (MPa)".to_uppercase(), tcols).len() as f32;
    let notes: usize = legend_notes(view, s).iter().map(|n| wrap(&n.to_uppercase(), ncols).len()).sum();
    8.0 + title * LINE_PX + 4.0 + (h * 0.22).clamp(80.0, 240.0) + 10.0 + notes as f32 * LINE_PX
}

/// THE SENTENCES SHOWN (MEASURE C5): every line, wrapped to the free area, from the foot upward down to the legend's
/// foot `ly`; when they do not all fit, the page from [`Screen::page`] and a last line naming what is left (PageDown /
/// PageUp). Never a line outside the frame, never a line dropped unsaid. Returns the lines and the first one's y.
pub fn sentence_page<X: Face>(view: &View<X>, s: &Shown, ly: f32) -> (Vec<String>, f32) {
    let h = view.size.1 as f32;
    let fcols = ((panel_x0(view.size.0) - 24.0) / ADV) as usize;
    let mut lines: Vec<String> = Vec::new();
    for sen in result_lines(view, s) {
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

/// The settled answer the ring marks: the part's, or of several bodies the one the whole's result is of.
fn ringed(s: &Shown) -> Option<(&fea_core::Settled, &PeakTrust)> {
    let w = &s.solved.result.worst;
    match s.solved.bodies.iter().find(|b| b.answer.result.worst.point == w.point && b.answer.result.worst.von_mises == w.von_mises) {
        Some(b) => b.answer.settled.as_ref().map(|x| (x, &b.peak)),
        None => s.solved.away.as_ref().map(|a| (&a.settled, &a.peak)),
    }
}

/// The ring's figure (MPa) and whether it is read away from places left out; None: not a reliable number.
fn read_peak(s: &Shown) -> Option<(f64, bool)> {
    use fea_core::settled::Silent;
    let raw = || s.solved.peak.singular.is_none().then_some((s.solved.result.worst.von_mises, false));
    let Some((x, trust)) = ringed(s) else { return raw() };
    match x.silent() {
        Some(Silent::Nothing | Silent::Loaded | Silent::Free(_)) => None,
        // The mesh is too coarse there and the lines say so: the figure as it was, or none where it was none.
        Some(Silent::Gap) if x.places.is_empty() => raw(),
        _ => trust.singular.is_none().then_some((x.worst.von_mises, !x.places.is_empty())),
    }
}

/// FEA-WARM-SHARE (SR1907): the highest stress of all is a body's that grows freely: rounding, and so is every other's.
fn free(s: &Shown) -> bool {
    ringed(s).is_some_and(|x| x.0.free.is_some())
}

/// Whether any place is named and left out (SR1589).
fn named(s: &Shown) -> bool {
    let one = s.solved.away.as_ref().map(|a| &a.settled);
    one.into_iter().chain(s.solved.bodies.iter().filter_map(|b| b.answer.settled.as_ref())).any(|x| !x.places.is_empty())
}

pub(super) fn peak_point<X: Face>(view: &View<X>, s: &Shown) -> [f64; 3] {
    let read = s.solved.away.as_ref().filter(|a| a.settled.silent().is_none()).map(|a| a.settled.worst.point);
    let w = read.unwrap_or(s.solved.result.worst.point);
    shown_point(view, s, [w.x, w.y, w.z])
}

/// A model point where it is drawn (moved by its nearest node's displacement times the scale when deformed).
pub(super) fn shown_point<X: Face>(view: &View<X>, s: &Shown, p: [f64; 3]) -> [f64; 3] {
    if !view.study.deformed {
        return p;
    }
    let m = s.solved.mesh.mesh();
    let near = (0..m.nodes.len()).min_by(|&a, &b| {
        let d = |i: usize| (m.nodes[i].x - p[0]).powi(2) + (m.nodes[i].y - p[1]).powi(2) + (m.nodes[i].z - p[2]).powi(2);
        d(a).total_cmp(&d(b))
    });
    match near.and_then(|i| s.solved.result.displacement.get(i)) {
        Some(u) => [p[0] + u.x * s.scale, p[1] + u.y * s.scale, p[2] + u.z * s.scale],
        None => p,
    }
}

pub(super) trait Powi {
    fn powi(self, n: i32) -> f64;
}
impl Powi for f64 {
    fn powi(self, n: i32) -> f64 {
        libm::pow(self, n as f64)
    }
}

/// THE PAINT (view.rs `overlay`, after the journal's panel, which is not drawn while the screen is open): the panel's
/// backdrop, band, bar and text; the legend's bar; the peak ring; the pinned ring; every run.
pub fn overlay<X: Face>(view: &View<X>, fr: &mut Frame) {
    if !view.study.open || yields(view) {
        return;
    }
    let l = layout(view);
    let x0 = panel_x0(fr.width) as u32;
    fill_rect(fr, x0, 0, fr.width - x0, fr.height, rgba(palette_core::SURFACE_SIDEBAR.1));
    fill_rect(fr, x0, 0, 1, fr.height, rgba(palette_core::LINE_STRONG.1));
    if let Some((y, hh)) = l.band {
        fill_rect(fr, x0 + 2, y.max(0.0) as u32, fr.width - x0 - 4, hh as u32, rgba(palette_core::SURFACE_RAISED.1));
    }
    if let Some((y, f)) = l.progress {
        let wbar = fr.width - x0 - 12;
        fill_rect(fr, x0 + 6, y as u32 + 3, wbar, 6, rgba(palette_core::LINE_STRONG.1));
        fill_rect(fr, x0 + 6, y as u32 + 3, (wbar as f64 * f.clamp(0.0, 1.0)) as u32, 6, rgba(palette_core::ACCENTS[0]));
    }
    if let Some((bx, by, bw, bh)) = l.bar {
        for yy in 0..bh as u32 {
            let c = ramp(1.0 - yy as f64 / (bh - 1.0).max(1.0) as f64);
            fill_rect(fr, bx as u32, by as u32 + yy, bw as u32, 1, [c[0], c[1], c[2], 255]);
        }
    }
    if let Some((px, py)) = l.ring {
        ring(fr, px, py, 8.0, rgba(raster::BACKGROUND));
        ring(fr, px, py, 6.0, rgba(raster::BACKGROUND));
        ring(fr, px, py, 7.0, rgba(palette_core::PURE_WHITE));
    }
    if let Some((px, py)) = l.pin {
        ring(fr, px, py, 5.0, rgba(raster::BACKGROUND));
        ring(fr, px, py, 4.0, rgba(palette_core::ACCENTS[0]));
    }
    for r in &l.runs {
        if r.halo {
            let dark = rgba(raster::BACKGROUND);
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (1.0, -1.0)] {
                raster::text(fr, &r.text, r.x + dx, r.y + dy, dark);
            }
        }
        raster::text(fr, &r.text, r.x, r.y, r.col);
    }
}

pub(super) fn fill_rect(fr: &mut Frame, x: u32, y: u32, w: u32, h: u32, c: [u8; 4]) {
    for yy in y..(y + h).min(fr.height) {
        for xx in x..(x + w).min(fr.width) {
            let i = (yy * fr.width + xx) as usize * 4;
            fr.rgba[i..i + 4].copy_from_slice(&c);
        }
    }
}

pub(super) fn ring(fr: &mut Frame, cx: f32, cy: f32, r: f32, c: [u8; 4]) {
    let n = 48;
    for k in 0..n {
        let (a, b) = (k as f32 / n as f32 * core::f32::consts::TAU, (k + 1) as f32 / n as f32 * core::f32::consts::TAU);
        raster::line(fr, (cx + r * libm::cosf(a), cy + r * libm::sinf(a)), (cx + r * libm::cosf(b), cy + r * libm::sinf(b)), c);
    }
}

/// Frame the shown model in the area left of the panel (MEASURE C5: nothing under the panel), keeping the view's
/// direction: its bounding sphere fitted to the free area, its centre at the free area's centre.
pub fn frame_now<X: Face>(view: &mut View<X>) {
    let Some(m) = field(view).map(|(m, _)| m).or_else(|| view.design.body.as_ref().map(|b| b.model.clone())) else { return };
    let (x0, y0, x1, y1) = model_rect(view);
    let (w, h) = (view.size.0 as f32, view.size.1 as f32);
    let fp = view.focal_px();
    // The sphere fitted to the rectangle's shorter half-extent, as seen at the focal length.
    let half = ((x1 - x0) * 0.5).min((y1 - y0) * 0.5).max(1.0);
    let dist = m.radius() * fp / half * 1.05;
    let (r, u, f) = view.camera.basis();
    let c = m.centre();
    let c = Vec3::new(c[0], c[1], c[2]);
    // The centre drawn at the rectangle's centre: the eye moves opposite to the screen shift wanted.
    let (sx, sy) = ((x0 + x1) * 0.5 - w * 0.5, (y0 + y1) * 0.5 - h * 0.5);
    view.camera.eye = c - f * dist - r * (sx * dist / fp) + u * (sy * dist / fp);
}

/// The rectangle the model is framed in (x0, y0, x1, y1): right of the legend's column when a result is shown, left of
/// the panel, above the result's sentences.
pub fn model_rect<X: Face>(view: &View<X>) -> (f32, f32, f32, f32) {
    let h = view.size.1 as f32;
    let x1 = panel_x0(view.size.0) - 8.0;
    if let (true, Some(k)) = (kind_current(view), view.study.kind.as_ref()) {
        let (_, top) = kind_page(view, k, kind_legend_foot(view, k));
        let y1 = (top - 8.0).max(h * 0.3);
        return (LEGEND_PX + 8.0, 8.0, x1.max(LEGEND_PX + 40.0), y1);
    }
    if !is_current(view) {
        return (8.0, 8.0, x1, h - 8.0);
    }
    let Some(s) = view.study.shown.as_ref() else { return (8.0, 8.0, x1, h - 8.0) };
    let (_, top) = sentence_page(view, s, legend_foot(view, s));
    let y1 = (top - 8.0).max(h * 0.3);
    (LEGEND_PX + 8.0, 8.0, x1.max(LEGEND_PX + 40.0), y1)
}

/// FEA-REACTIONS (SR1517): the reactions' sentences (fea_core `reaction_lines`, verbatim), each support by its statement
/// id in the study's order, then the way back.
pub fn force_lines<X: Face>(view: &View<X>, s: &Shown) -> Vec<String> {
    let names: Vec<String> = cache(view)
        .and_then(|c| c.studies.iter().find(|x| x.id == s.id))
        .map(|x| x.supports.iter().map(|(it, _)| it.id.clone()).collect())
        .unwrap_or_default();
    let names: Vec<&str> = names.iter().map(|x| x.as_str()).collect();
    let mut out = match &s.solved.reactions {
        Ok(x) => fea_core::reaction::reaction_lines(x, &names),
        Err(e) => vec![format!("the reactions could not be read: {e}")],
    };
    out.push("n: back to the stress".to_string());
    out
}

/// FEA-THERMAL (SR1518): the line a study with a temperature carries after its safety line: the change, the expansion
/// it used (source, recalled), and, where nothing is known to be lost, that the factor compares with the room-temperature strength (else
/// doc_core `strength_lines` says what is left: SR1913). None without a temperature (every other result's words unchanged).
fn temperature_line<X: Face>(view: &View<X>, s: &Shown, lib: &str) -> Option<String> {
    let st = cache(view)?.studies.iter().find(|x| x.id == s.id)?;
    let dt: f64 = st.loads.iter().filter_map(|(_, l)| if let fea_core::Load::Temperature { delta } = l { Some(*delta) } else { None }).reduce(|a, b| a + b)?;
    let figure = match st.material.field(material_core::Field::Expansion) {
        Ok(a) => format!("expanding {} per K ({lib}{})", a.value(), if a.is_recalled() { ", recalled" } else { "" }),
        Err(_) => format!("by its expansions across and along its build axis ({lib})"),
    };
    Some(match doc_core::any_hot(&s.solved.judged) {
        true => format!("a uniform temperature change of {} K, {figure}", plain(dt)), // MATERIAL-HOT (SR1913)
        false => format!("a uniform temperature change of {} K, {figure}: the factor of safety {}", plain(dt), doc_core::COLD_STRENGTH),
    })
}
