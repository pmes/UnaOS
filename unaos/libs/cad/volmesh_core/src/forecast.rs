//! VOLMESH-FORECAST (LEDGER SR1542), moved whole from general.rs (FORECAST-LOW-BOUND, LEDGER SR1617, under the file cap): the
//! a-priori element estimate the general road refuses `TooLarge` by, and the forecast said before a mesh's first round.

use super::*;

/// The first cells the estimate reads: the root cube's side over this, before any test of the field.
const FIRST: usize = 32;
/// The most the field may change across a cell read at its centre, as a share of the size there.
const CELL_CHANGE: f64 = 0.25;
/// The cells the estimate reads one by one; past it a cell is counted as it stands, by the field at its centre (a count then
/// far past any limit a caller gives, and the estimate's own work stays bounded).
const MAX_CELLS: usize = 400_000;
/// Tetrahedra per leaf of the interior octree. DERIVED, not fitted: a leaf offers its centre and its corners, a corner is
/// shared by eight leaves, so there are two points a leaf, a body-centred cubic lattice, and a Delaunay tetrahedralization of
/// that lattice has twelve tetrahedra a cell (24 round each point, four points each: 24 x 2 / 4).
const TETS_PER_LEAF: f64 = 12.0;

/// The a-priori element estimate: TETS_PER_LEAF x the leaves the interior octree (`interior`) will cut inside the body.
///
/// FORECAST-LOW-BOUND (LEDGER SR1617). A leaf is the root cube halved until its side is at most the field at its centre, so
/// where the field hardly changes the leaves' size is known without cutting them: a cell is divided until it is under
/// 1/FIRST of the root and the field changes by at most CELL_CHANGE across it, then counted as the 8^k leaves it will become.
/// A cell counts when its centre is not Outside, the count scaled by the exact `volume` over the cells' (a wall thinner than
/// a cell). Before it the field's Lipschitz LOWER bound over each of 24^3 cells stood for the field and 1 / h^3 for the
/// leaves: round a feature smaller than a cell whole cells were counted at the feature's size (the keyed shaft with a 1 mm
/// fillet at h 2, quarter 4: 386,254 said, 90,287 made), and the leaf's halving, up to a factor 8, was not seen at all.
pub(super) fn estimate(b: &Brep, glue: Option<&Glue>, f: &Field3, lo: Vec3, hi: Vec3, volume: f64, tol: Tol) -> u64 {
    let side = (hi.x - lo.x).max(hi.y - lo.y).max(hi.z - lo.z);
    let top = solid_top(b, glue, lo, tol);
    let (mut sum, mut filled, mut seen) = (0.0, 0.0, 0usize);
    let mut stack: Vec<(Vec3, f64)> = vec![(lo, side)];
    while let Some((o, len)) = stack.pop() {
        if o.x > top.x || o.y > top.y || o.z > top.z {
            continue;
        }
        let c = o + Vec3::new(len, len, len) * 0.5;
        let h = f.at(c).max(f.min);
        let coarse = len > side / FIRST as f64 * 1.0001 || f.beta * len * 0.8660254037844386 > CELL_CHANGE * h;
        seen += 1;
        if len > h && coarse && seen < MAX_CELLS {
            let q = len * 0.5;
            for m in 0..8u32 {
                stack.push((o + Vec3::new(q * (m & 1) as f64, q * ((m >> 1) & 1) as f64, q * ((m >> 2) & 1) as f64), q));
            }
            continue;
        }
        if matches!(where_in(b, glue, c, tol), Ok(Where::Outside)) {
            continue;
        }
        // The leaves the interior octree will cut this cell into.
        let (mut leaves, mut l) = (1.0, len);
        while l > h {
            l *= 0.5;
            leaves *= 8.0;
        }
        filled += len * len * len;
        sum += leaves;
    }
    // Every centre missed the body: the whole of it at the smallest size.
    if !(filled > 0.0) {
        (sum, filled) = (volume / (f.min * f.min * f.min), volume); // one leaf of side f.min each
    }
    let est = libm::ceil(TETS_PER_LEAF * sum * volume / filled);
    if !(est < 1.8e19) { u64::MAX } else { est as u64 }
}

/// The estimate (for the caller's print and the budget test).
pub(crate) fn estimate_of(body: &Brep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<u64, Refusal> {
    let (f, _, lo, hi) = setup(body, params, field, tol)?;
    Ok(estimate(body, None, &f, lo, hi, brep_core::properties(body, tol)?.volume, tol))
}

/// A face's durable word (brep_core `face_ref`); a face a boolean split shares its source's word with the other piece,
/// so it is that word and how many faces it names (a person finds it by the word and the place).
fn face_word(body: &Brep, slot: u32) -> alloc::string::String {
    let src = || crate::Ref::Face(body.faces[slot as usize].src.clone()).to_word();
    match body.face_ref(slot) {
        Ok(r) => r.to_word(),
        Err(crate::NameRefusal::Ambiguous { count, .. }) => alloc::format!("{} (one of the {count} faces that word names)", src()),
        Err(_) => src(),
    }
}

/// VOLMESH-FORECAST (LEDGER SR1542): `crate::general_forecast`. One surface mesh and the protection check (the round's
/// own [`protection`]) put the walls the first round would find in the field, then the a-priori [`estimate`]; the walls are
/// listed thinnest first, one per pair of faces.
pub(crate) fn forecast(body: &Brep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<crate::Forecast, Refusal> {
    forecast_on(body, None, params, setup(body, params, field, tol)?, tol)
}

/// [`forecast`] after its set-up, of one body or the arena of glued ones (VOLMESH-BONDED, SR1585).
pub(crate) fn forecast_on(body: &Brep, glue: Option<&Glue>, params: &MeshParams, (mut f, doms, lo, hi): Start, tol: Tol) -> Result<crate::Forecast, Refusal> {
    let s = surface::mesh_surface(body, &doms, &f, params.max_elements, crate::MAX_RECONCILE, 1, tol)?;
    let balls: Vec<Ball> = s.tris.iter().map(|&(_, t)| tri_ball(s.pos[t[0] as usize], s.pos[t[1] as usize], s.pos[t[2] as usize])).collect();
    let grid = BallGrid::new(balls.clone(), lo, hi);
    let prot = protection(body, glue, &f, &s, &balls, &grid, lo, hi, tol)?;
    let ws = prot.wall_sources();
    let mut notes: Vec<(f64, [u32; 2], Vec3, f64)> = Vec::new();
    for (w, (&face, hit)) in ws.iter().zip(prot.walls.iter()) {
        let pair = [face.min(hit.other), face.max(hit.other)];
        match notes.iter_mut().find(|n| n.1 == pair) {
            Some(n) if hit.gap < n.0 => *n = (hit.gap, pair, hit.at, n.3.min(w.h)),
            Some(n) => n.3 = n.3.min(w.h),
            None => notes.push((hit.gap, pair, hit.at, w.h)),
        }
    }
    notes.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for &(p, h) in &prot.again {
        if h > tol.lin {
            f.add_point(p, h);
        }
    }
    for w in &ws {
        if w.h > tol.lin {
            f.add_wall(body.faces[w.face as usize].surface, w.lo, w.hi, w.h);
        }
    }
    let elements = estimate(body, glue, &f, lo, hi, volume_of(body, glue, tol)?, tol);
    let walls: Vec<crate::WallNote> = notes
        .iter()
        .map(|&(gap, pair, at, h)| crate::WallNote {
            faces: [face_word(body, pair[0]), face_word(body, pair[1])],
            ids: [body.faces[pair[0] as usize].id, body.faces[pair[1] as usize].id],
            gap,
            at,
            h,
        })
        .collect();
    if elements > params.max_elements {
        return Err(match walls.first() {
            Some(w) => Refusal::ThinWall { faces: w.faces.clone(), ids: w.ids, gap: w.gap, at: w.at, h: w.h, elements, budget: params.max_elements },
            None => Refusal::TooLarge { elements, budget: params.max_elements },
        });
    }
    Ok(crate::Forecast { elements, walls })
}
