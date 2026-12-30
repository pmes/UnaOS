//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core boolean step 6c, regularise (VUGMERGEEDGE, LEDGER SR1348;
//! moved unchanged out of src/bool.rs by VUGCUT, LEDGER SR1559: the file was past the 1,500-line cap).

use super::*;
use super::split::cell_loop;

// ---- 6c: regularise (VUGMERGEEDGE, LEDGER SR1348) ----

/// The sign of a sub's effective orientation (`reversed != flip`).
fn sgn(reversed: bool) -> f64 {
    if reversed { -1.0 } else { 1.0 }
}

/// A sub's loops as step 7 emits them: a flipped sub's loops reversed with every co-edge's sense toggled.
fn oriented(s: &Sub, flip: bool) -> Vec<Vec<(u32, bool)>> {
    if !flip {
        return s.loops.clone();
    }
    s.loops
        .iter()
        .map(|l| {
            let mut l = l.clone();
            l.reverse();
            for c in &mut l {
                c.1 = !c.1;
            }
            l
        })
        .collect()
}

/// The (start, end) working vertex of a loop entry.
fn entry_ends(we: &[WEdge], c: (u32, bool)) -> (u32, u32) {
    let e = &we[c.0 as usize];
    if c.1 { (e.v[1], e.v[0]) } else { (e.v[0], e.v[1]) }
}

/// The working edges a sub's loops use, sorted, no repeats.
fn edges_of(s: &Sub) -> Vec<u32> {
    let mut e: Vec<u32> = s.loops.iter().flatten().map(|c| c.0).collect();
    e.sort_unstable();
    e.dedup();
    e
}

/// Whether a sub holds part (operand k, source face f).
fn holds(s: &Sub, k: usize, f: u32) -> bool {
    (s.k, s.src) == (k, f) || s.parts.contains(&(k, f))
}

/// Step 6c: regularise the kept sub-faces to a fixed point. Each pass runs (B) then (A) over candidates found at its
/// start, each sub and each edge at most once; the loop ends on the first pass that changes nothing. Every productive
/// pass removes at least one used working edge, so it ends within (used edges + 1) passes; past that it refuses
/// rather than stop silently (unreachable by that count).
pub(super) fn regularise(
    kept: &mut Vec<(Sub, bool)>,
    we: &mut Vec<WEdge>,
    own: &mut Vec<Vec<(usize, u32, u32)>>,
    wv: &[WVert],
    rings: &[u32],
    tol: Tol,
) -> Result<Regularised, Refusal> {
    let used: Vec<u32> = {
        let mut e: Vec<u32> = kept.iter().flat_map(|(s, _)| s.loops.iter().flatten().map(|c| c.0)).collect();
        e.sort_unstable();
        e.dedup();
        e
    };
    let mut st = Regularised::default();
    loop {
        st.passes += 1;
        if st.passes as usize > used.len() + 1 {
            return Err(Refusal::BadRef { what: "boolean regularise did not settle" });
        }
        let b = merge_faces(kept, we, own, rings, tol);
        let a = merge_edges(kept, we, own, wv, tol);
        st.faces += b;
        st.edges += a;
        if a + b == 0 {
            break;
        }
    }
    Ok(st)
}

/// (B) one pass: every pair of kept subs that share an edge and pass `merge_pair` becomes one sub (pairs disjoint).
fn merge_faces(kept: &mut Vec<(Sub, bool)>, we: &[WEdge], own: &[Vec<(usize, u32, u32)>], rings: &[u32], tol: Tol) -> u32 {
    let n = kept.len();
    let es: Vec<Vec<u32>> = kept.iter().map(|(s, _)| edges_of(s)).collect();
    let mut count = vec![0u32; we.len()];
    for (s, _) in kept.iter() {
        for c in s.loops.iter().flatten() {
            count[c.0 as usize] += 1;
        }
    }
    let mut busy = vec![false; n];
    let mut done: Vec<(usize, usize, Sub)> = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            if busy[i] || busy[j] {
                continue;
            }
            let shared: Vec<u32> = es[i].iter().filter(|w| es[j].binary_search(w).is_ok()).copied().collect();
            if shared.is_empty() {
                continue;
            }
            if let Some(m) = merge_pair(&kept[i], &kept[j], &shared, &count, we, own, rings, tol) {
                busy[i] = true;
                busy[j] = true;
                done.push((i, j, m));
            }
        }
    }
    let merged = done.len() as u32;
    if merged == 0 {
        return 0;
    }
    let mut gone = vec![false; n];
    for (i, j, m) in done {
        kept[i] = (m, false);
        gone[j] = true;
    }
    let mut x = 0;
    kept.retain(|_| {
        x += 1;
        !gone[x - 1]
    });
    merged
}

/// (B) for one pair: the merged sub, or None where the pair is not merged (the module doc's table names each case).
#[allow(clippy::too_many_arguments)]
fn merge_pair(
    a: &(Sub, bool),
    b: &(Sub, bool),
    shared: &[u32],
    count: &[u32],
    we: &[WEdge],
    own: &[Vec<(usize, u32, u32)>],
    rings: &[u32],
    tol: Tol,
) -> Option<Sub> {
    // CUT-BAND-FLANGE (SR1655): the circles the road itself laid on a cut wall are no edges of either operand.
    let ringed = shared.iter().all(|w| rings.contains(w));
    // An operand's own edge between two of its own faces, one in each sub, stays (its topology: a sketch line the person
    // split; extrude and revolve keep it too).
    for &w in shared.iter().filter(|_| !ringed) {
        for &(k, f0, f1) in &own[w as usize] {
            if (holds(&a.0, k, f0) && holds(&b.0, k, f1)) || (holds(&a.0, k, f1) && holds(&b.0, k, f0)) {
                return None;
            }
        }
    }
    // Each shared edge is used by exactly these two faces, once each (an edge more faces meet is not this pair's).
    for &w in shared {
        let once = |s: &Sub| s.loops.iter().flatten().filter(|c| c.0 == w).count() == 1;
        if count[w as usize] != 2 || !once(&a.0) || !once(&b.0) {
            return None;
        }
    }
    let ((p, fp), (q, fq)) = if (a.0.k, a.0.src) <= (b.0.k, b.0.src) { ((&a.0, a.1), (&b.0, b.1)) } else { ((&b.0, b.1), (&a.0, a.1)) };
    let (rp, rq) = (p.reversed != fp, q.reversed != fq);
    let mut parts: Vec<(usize, u32)> = p.parts.iter().chain(q.parts.iter()).copied().chain(core::iter::once((q.k, q.src))).collect();
    parts.sort_unstable();
    parts.dedup();
    if !matches!(intersect(&p.surface, &q.surface, tol), Ok(Intersection::Coincident)) {
        return None;
    }
    // CUT-CURVED (SR1559): a cut cylinder sub is left as it is (LEFT AS TWO, owed VUG-BREP-MERGE-TRIM).
    if p.trim || q.trim {
        return if ringed && rp == rq { unringed((p, fp), (q, fq), shared, parts, we) } else { None };
    }
    match (p.surface, q.surface, p.uv, q.uv) {
        (Surface::Plane { f }, Surface::Plane { f: g }, _, _) => {
            if (f.z * sgn(rp)).dot(g.z * sgn(rq)) <= 0.0 {
                return None;
            }
            // Every entry of both but the shared ones, followed vertex to vertex.
            let ents: Vec<(u32, bool)> =
                oriented(p, fp).into_iter().chain(oriented(q, fq)).flatten().filter(|c| !shared.contains(&c.0)).collect();
            let starts: Vec<u32> = ents.iter().map(|c| entry_ends(we, *c).0).collect();
            for i in 0..starts.len() {
                if starts[..i].contains(&starts[i]) {
                    return None; // a pinch: two co-edges leave one vertex
                }
            }
            let mut seen = vec![false; ents.len()];
            let mut cycles: Vec<Vec<(u32, bool)>> = Vec::new();
            for i0 in 0..ents.len() {
                if seen[i0] {
                    continue;
                }
                let mut cyc = Vec::new();
                let mut i = i0;
                while !seen[i] {
                    seen[i] = true;
                    cyc.push(ents[i]);
                    let end = entry_ends(we, ents[i]).1;
                    i = starts.iter().position(|&s| s == end)?;
                }
                if i != i0 {
                    return None;
                }
                cycles.push(cyc);
            }
            let s = sgn(rp);
            let fr = Frame { o: f.o, x: f.x, y: f.y * s, z: f.z * s };
            let mut outer: Option<Vec<(u32, bool)>> = None;
            let mut holes = Vec::new();
            for c in cycles {
                let mut segs = Vec::new();
                for &(w, rev) in &c {
                    let e = &we[w as usize];
                    let (ta, tb) = if rev { (e.t1, e.t0) } else { (e.t0, e.t1) };
                    segs.push(seg2(&fr, &e.curve, ta, tb).ok()?);
                }
                let ar = area2(&segs);
                if ar > 0.0 && outer.is_none() {
                    outer = Some(c);
                } else if ar < 0.0 {
                    holes.push(c);
                } else {
                    return None;
                }
            }
            let mut loops = vec![outer?];
            loops.extend(holes);
            Some(Sub { k: p.k, src: p.src, surface: p.surface, reversed: rp, uv: None, loops, sample: p.sample, normal: p.normal, parts, trim: false })
        }
        (Surface::Cylinder { f, r }, Surface::Cylinder { f: g, .. }, Some(up), Some(uq)) => {
            if f.z.dot(g.z) <= 0.0 || rp != rq || p.loops.len() != 1 || q.loops.len() != 1 {
                return None;
            }
            let tu = tol.lin / r;
            let (x, y, _) = f.local(q.surface.point(uq.u0, uq.v0));
            let d = wrap(libm::atan2(y, x) - up.u0);
            if !(d <= tu || d >= TAU - tu) || libm::fabs((up.u1 - up.u0) - (uq.u1 - uq.u0)) > tu {
                return None; // the u-ranges differ (seams on different generators, or other partial ranges)
            }
            let z = |v: f64| (g.o + g.z * v - f.o).dot(f.z);
            let (q0, q1) = (z(uq.v0), z(uq.v1));
            let (v0, v1) = if libm::fabs(q0 - up.v1) <= tol.lin {
                (up.v0, q1)
            } else if libm::fabs(q1 - up.v0) <= tol.lin {
                (q0, up.v1)
            } else {
                return None; // not adjacent in v (u-adjacent pieces across a line are not merged)
            };
            let bx = UvBox { u0: up.u0, u1: up.u1, v0, v1 };
            let mut cand: Vec<u32> = p.loops.iter().chain(q.loops.iter()).flatten().map(|c| c.0).filter(|w| !shared.contains(w)).collect();
            cand.sort_unstable();
            cand.dedup();
            let lp = cell_loop(p.surface, bx, bx, rp, &cand, we, tol).ok()?;
            if cand.iter().any(|w| !lp.iter().any(|c| c.0 == *w)) {
                return None;
            }
            Some(Sub { k: p.k, src: p.src, surface: p.surface, reversed: rp, uv: Some(bx), loops: vec![lp], sample: p.sample, normal: p.normal, parts, trim: false })
        }
        // ONE-RING (LEDGER SR1997): one ring's two parts, one of each operand and neither cut, that meet along a whole circle about the tube.
        (Surface::Torus { f, major, minor }, Surface::Torus { f: g, .. }, Some(up), Some(uq)) => {
            let ([lp], [lq], [_]) = (&oriented(p, fp)[..], &oriented(q, fq)[..], shared) else { return None };
            if p.k == q.k || rp != rq || f.z.dot(g.z) <= 0.0 || libm::fabs(up.v0 - uq.v0).max(libm::fabs(up.v1 - uq.v1)) > tol.lin / minor {
                return None;
            }
            let wide = uq.u1 - uq.u0;
            let (x, y, _) = f.local(q.surface.point((uq.u0 + uq.u1) * 0.5, (uq.v0 + uq.v1) * 0.5));
            let from = libm::atan2(y, x) - wide * 0.5;
            let meets = |a: f64, b: f64| libm::fabs(libm::remainder(a - b, TAU)) <= tol.lin / (major + minor);
            let bx = if meets(from, up.u1) { UvBox { u1: up.u1 + wide, ..up } } else if meets(from + wide, up.u0) { UvBox { u0: up.u0 - wide, ..up } } else { return None };
            if bx.u1 - bx.u0 >= TAU - tol.ang {
                return None;
            }
            // Each loop from after the shared circle round to it.
            let open = |l: &Vec<(u32, bool)>| -> Option<Vec<(u32, bool)>> {
                let i = l.iter().position(|c| c.0 == shared[0])?;
                Some(l[i + 1..].iter().chain(&l[..i]).copied().collect())
            };
            let lp = open(lp)?.into_iter().chain(open(lq)?).collect();
            Some(Sub { k: p.k, src: p.src, surface: p.surface, reversed: rp, uv: Some(bx), loops: vec![lp], sample: p.sample, normal: p.normal, parts, trim: false })
        }
        _ => None,
    }
}

/// CUT-BAND-FLANGE (SR1655): the two sides of a ring as one cut wall: at the ring each one's outer loop runs on into the other's. The
/// surface, the box's turn and the sample are the cut side's; name and source go to the primary part, as in any merge.
fn unringed(p: (&Sub, bool), q: (&Sub, bool), shared: &[u32], parts: Vec<(usize, u32)>, we: &[WEdge]) -> Option<Sub> {
    let (t, b) = if p.0.trim { (p, q) } else { (q, p) };
    let (Surface::Cylinder { f, .. }, Some(ut), Some(ub)) = (t.0.surface, t.0.uv, b.0.uv) else { return None };
    // A loop from the end of its run along the ring round to the run's start, and that end and start.
    let open = |l: &[(u32, bool)]| -> Option<(Vec<(u32, bool)>, u32, u32)> {
        let n = l.len();
        let on = |i: usize| shared.contains(&l[i % n].0);
        let i = (0..n).find(|&i| on(i) && !on(i + 1))? + 1;
        let row: Vec<(u32, bool)> = (0..n - shared.len()).map(|j| l[(i + j) % n]).collect();
        (!row.iter().any(|c| shared.contains(&c.0))).then(|| (entry_ends(we, row[0]).0, entry_ends(we, row[row.len() - 1]).1)).map(|(s, e)| (row, s, e))
    };
    let (mut lt, mut lb) = (oriented(t.0, t.1), oriented(b.0, b.1));
    let (mut row, s0, e0) = open(&lt[0])?;
    let (more, s1, e1) = open(&lb[0])?;
    if e0 != s1 || e1 != s0 {
        return None;
    }
    row.extend(more);
    lt[0] = row;
    lt.extend(lb.drain(1..));
    let ends = [ub.v0, ub.v1].map(|v| (b.0.surface.point(ub.u0, v) - f.o).dot(f.z));
    let uv = UvBox { v0: ut.v0.min(ends[0]).min(ends[1]), v1: ut.v1.max(ends[0]).max(ends[1]), ..ut };
    Some(Sub { k: p.0.k, src: p.0.src, surface: t.0.surface, reversed: t.0.reversed != t.1, uv: Some(uv), loops: lt, sample: t.0.sample, normal: t.0.normal, parts, trim: true })
}

/// Two working edges on one line or one circle (each one's ends and middle on the other's curve, by Tol.lin).
fn same_curve(e1: &WEdge, e2: &WEdge, tol: Tol) -> bool {
    match (&e1.curve, &e2.curve) {
        (Curve::Line { .. }, Curve::Line { .. }) | (Curve::Circle { .. }, Curve::Circle { .. }) => {}
        _ => return false,
    }
    let pts = |e: &WEdge| [e.curve.point(e.t0), e.curve.point((e.t0 + e.t1) * 0.5), e.curve.point(e.t1)];
    pts(e2).iter().all(|p| curve_dist(&e1.curve, *p) <= tol.lin) && pts(e1).iter().all(|p| curve_dist(&e2.curve, *p) <= tol.lin)
}

/// The edge `w1` and `w2` (meeting at `v`) make, on w1's curve and with its name: p -> q when w1 runs p -> v, else
/// q -> p. A line's far parameter is q's on w1's line; a circle's runs on by w2's span, so two arcs that meet again
/// close into one edge p -> p of span TAU. None when an end misses its vertex by more than Tol.lin.
fn joined(we: &[WEdge], wv: &[WVert], w1: u32, w2: u32, v: u32, tol: Tol) -> Option<WEdge> {
    let (e1, e2) = (&we[w1 as usize], &we[w2 as usize]);
    let p = if e1.v[1] == v { e1.v[0] } else { e1.v[1] };
    let q = if e2.v[0] == v { e2.v[1] } else { e2.v[0] };
    let span = e2.t1 - e2.t0;
    let line = matches!(e1.curve, Curve::Line { .. });
    let (t0, t1, vv) = if e1.v[1] == v {
        (e1.t0, if line { curve_param(&e1.curve, wv[q as usize].p) } else { e1.t1 + span }, [p, q])
    } else {
        (if line { curve_param(&e1.curve, wv[q as usize].p) } else { e1.t0 - span }, e1.t1, [q, p])
    };
    if !(t1 > t0) {
        return None;
    }
    if e1.curve.point(t0).dist(wv[vv[0] as usize].p) > tol.lin || e1.curve.point(t1).dist(wv[vv[1] as usize].p) > tol.lin {
        return None;
    }
    Some(WEdge { curve: e1.curve.clone(), t0, t1, v: vv, name: e1.name })
}

/// One loop with every (w1, w2) pair adjacent in it replaced by (nw, w1's sense); None when an occurrence of either
/// is not in such a pair. Also returns the number of pairs replaced.
fn splice(l: &[(u32, bool)], w1: u32, w2: u32, nw: u32) -> Option<(Vec<(u32, bool)>, usize)> {
    let n = l.len();
    let mut first: Vec<usize> = Vec::new();
    let mut second: Vec<usize> = Vec::new();
    for i in 0..n {
        if l[i].0 != w1 {
            continue;
        }
        let j = if l[(i + 1) % n].0 == w2 && !second.contains(&((i + 1) % n)) {
            (i + 1) % n
        } else if l[(i + n - 1) % n].0 == w2 && !second.contains(&((i + n - 1) % n)) {
            (i + n - 1) % n
        } else {
            return None;
        };
        first.push(i);
        second.push(j);
    }
    if l.iter().filter(|c| c.0 == w2).count() != second.len() {
        return None;
    }
    let out = (0..n).filter(|k| !second.contains(k)).map(|k| if first.contains(&k) { (nw, l[k].1) } else { l[k] }).collect();
    Some((out, first.len()))
}

/// (A) one pass: every working vertex two edges of one curve meet at, both bounding the same two faces, is removed
/// and its edges become one (each edge in at most one merge per pass).
fn merge_edges(kept: &mut [(Sub, bool)], we: &mut Vec<WEdge>, own: &mut Vec<Vec<(usize, u32, u32)>>, wv: &[WVert], tol: Tol) -> u32 {
    let mut subs_of: Vec<Vec<usize>> = vec![Vec::new(); we.len()];
    for (i, (s, _)) in kept.iter().enumerate() {
        for c in s.loops.iter().flatten() {
            subs_of[c.0 as usize].push(i);
        }
    }
    let mut inc: Vec<Vec<u32>> = vec![Vec::new(); wv.len()];
    for w in 0..we.len() {
        if subs_of[w].is_empty() {
            continue;
        }
        for v in we[w].v {
            if !inc[v as usize].contains(&(w as u32)) {
                inc[v as usize].push(w as u32);
            }
        }
    }
    let mut touched = vec![false; we.len()];
    let mut jobs: Vec<(u32, u32, u32)> = Vec::new();
    for (v, ws) in inc.iter().enumerate() {
        if ws.len() != 2 {
            continue;
        }
        let (w1, w2) = (ws[0].min(ws[1]), ws[0].max(ws[1]));
        if touched[w1 as usize] || touched[w2 as usize] {
            continue;
        }
        let (e1, e2) = (&we[w1 as usize], &we[w2 as usize]);
        if e1.v[0] == e1.v[1] || e2.v[0] == e2.v[1] || subs_of[w1 as usize].len() != 2 || subs_of[w2 as usize].len() != 2 {
            continue;
        }
        let (mut a, mut b) = (subs_of[w1 as usize].clone(), subs_of[w2 as usize].clone());
        a.sort_unstable();
        b.sort_unstable();
        if a != b || !same_curve(e1, e2, tol) {
            continue;
        }
        // BALL-FACE-POLE (LEDGER SR1933): the point a ball face was turned about is a corner of it (trim.rs), though both edges there be one great circle.
        if a.iter().any(|&i| matches!(kept[i].0.surface, Surface::Sphere { f, .. } if (wv[v].p - f.o).cross(f.z).mag() <= crate::trim::NEARLY)) {
            continue;
        }
        touched[w1 as usize] = true;
        touched[w2 as usize] = true;
        jobs.push((w1, w2, v as u32));
    }
    let mut merged = 0;
    for (w1, w2, v) in jobs {
        let Some(ne) = joined(we, wv, w1, w2, v, tol) else { continue };
        let nw = we.len() as u32;
        let mut subs = subs_of[w1 as usize].clone();
        subs.dedup();
        let mut fresh: Vec<(usize, usize, Vec<(u32, bool)>)> = Vec::new();
        let mut pairs = 0;
        let mut ok = true;
        for &si in &subs {
            for (li, l) in kept[si].0.loops.iter().enumerate() {
                if !l.iter().any(|c| c.0 == w1 || c.0 == w2) {
                    continue;
                }
                match splice(l, w1, w2, nw) {
                    Some((nl, n)) => {
                        pairs += n;
                        fresh.push((si, li, nl));
                    }
                    None => ok = false,
                }
            }
        }
        if !ok || pairs != 2 {
            continue;
        }
        we.push(ne);
        let mut o = own[w1 as usize].clone();
        o.extend(own[w2 as usize].iter().copied());
        own.push(o);
        for (si, li, nl) in fresh {
            kept[si].0.loops[li] = nl;
        }
        merged += 1;
    }
    merged
}
