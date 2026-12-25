//! The values of the reader, moved whole from lex.rs (SR2025, a pure move under the file cap).
//! A lexed value to a number, a list or a word of a table, and the `key=value` items of one statement taken by name.

use super::*;

/// A word that is a valid id.
pub(super) fn ref_word<'v>(v: &'v V, key: &str, line: u32) -> Result<&'v str, Refusal> {
    match &v.val {
        Val::Word(w) if valid_id(w) => Ok(w),
        _ => Err(Refusal { line, col: v.col, what: What::BadValue { key: key.to_string() } }),
    }
}

pub(super) fn bad(v: &V, key: &str, line: u32) -> Refusal {
    Refusal { line, col: v.col, what: What::BadValue { key: key.to_string() } }
}

pub(super) fn num(v: &V, key: &str, line: u32) -> Result<f64, Refusal> {
    // VUGDOCPARAM (SR1334): an evaluated expression is its value; an unevaluated one (the header) is no value here.
    if let Val::Expr { value, .. } = &v.val {
        return value.ok_or_else(|| bad(v, key, line));
    }
    let Val::Word(w) = &v.val else { return Err(bad(v, key, line)) };
    let x: f64 = w.parse().map_err(|_| Refusal { line, col: v.col, what: What::BadNumber })?;
    if !x.is_finite() {
        return Err(Refusal { line, col: v.col, what: What::NonFinite });
    }
    Ok(x)
}

/// THE integer slot (every one: machine `loaded`, tool `number` / `nof`, the Ops' `tool` / `perimeters` / `top_layers` /
/// `bottom_layers` / `after` / `passes`, a pattern's `count`; the header's `version`). VUGPATTERN (SR1351,
/// VUG-DOC-PARAM-INT): an evaluated `(<expr>)` is its value w = round(v) (half away from zero) when |v - w| <= `lin`, the
/// document's one Tol (5.9999999999 is 6); else `NotAnInteger { key, value }` at the value's column (5.5); a negative w
/// is `BadNumber` (the literal `-1`'s refusal). An unevaluated expression (the header's: never driven) is `BadNumber`.
pub(super) fn int(v: &V, key: &str, line: u32, lin: f64) -> Result<u64, Refusal> {
    if let Val::Expr { value, .. } = &v.val {
        let at = |what| Refusal { line, col: v.col, what };
        let Some(x) = *value else { return Err(at(What::BadNumber)) };
        let w = libm::round(x);
        if !(libm::fabs(x - w) <= lin) {
            return Err(at(What::NotAnInteger { key: key.to_string(), value: x }));
        }
        if w < 0.0 || w >= 18446744073709551616.0 {
            return Err(at(What::BadNumber));
        }
        return Ok(w as u64);
    }
    let Val::Word(w) = &v.val else { return Err(bad(v, key, line)) };
    w.parse::<u64>().map_err(|_| Refusal { line, col: v.col, what: What::BadNumber })
}

pub(super) fn int_max(v: &V, key: &str, line: u32, max: u64, lin: f64) -> Result<u64, Refusal> {
    let n = int(v, key, line, lin)?;
    if n > max {
        return Err(Refusal { line, col: v.col, what: What::BadNumber });
    }
    Ok(n)
}

pub(super) fn list<'v>(v: &'v V, key: &str, line: u32) -> Result<&'v [V], Refusal> {
    match &v.val {
        Val::List(xs) => Ok(xs),
        _ => Err(bad(v, key, line)),
    }
}

pub(super) fn nums<const N: usize>(v: &V, key: &str, line: u32) -> Result<[f64; N], Refusal> {
    let xs = list(v, key, line)?;
    if xs.len() != N {
        return Err(bad(v, key, line));
    }
    let mut out = [0.0; N];
    for (o, x) in out.iter_mut().zip(xs) {
        *o = num(x, key, line)?;
    }
    Ok(out)
}

pub(super) fn vec3(v: &V, key: &str, line: u32) -> Result<Vec3, Refusal> {
    let [x, y, z] = nums::<3>(v, key, line)?;
    Ok(Vec3 { x, y, z })
}

pub(super) fn aabb(v: &V, key: &str, line: u32) -> Result<Aabb3, Refusal> {
    let xs = list(v, key, line)?;
    if xs.len() != 2 {
        return Err(bad(v, key, line));
    }
    Ok(Aabb3 { min: vec3(&xs[0], key, line)?, max: vec3(&xs[1], key, line)? })
}

pub(super) fn pts(v: &V, key: &str, line: u32) -> Result<Vec<Vec2>, Refusal> {
    let mut out = Vec::new();
    for p in list(v, key, line)? {
        let [x, y] = nums::<2>(p, key, line)?;
        out.push(Vec2 { x, y });
    }
    Ok(out)
}

pub(super) fn polys(v: &V, key: &str, line: u32) -> Result<Vec<Vec<Vec2>>, Refusal> {
    let mut out = Vec::new();
    for p in list(v, key, line)? {
        out.push(pts(p, key, line)?);
    }
    Ok(out)
}

pub(super) fn text(v: &V, key: &str, line: u32) -> Result<String, Refusal> {
    match &v.val {
        Val::Str(s) => Ok(s.clone()),
        _ => Err(bad(v, key, line)),
    }
}

pub(super) fn pick<T: Copy>(v: &V, key: &str, line: u32, table: &[(&'static str, T)]) -> Result<T, Refusal> {
    match &v.val {
        Val::Word(w) => of_word(table, w).ok_or_else(|| bad(v, key, line)),
        _ => Err(bad(v, key, line)),
    }
}

/// The key=value items of one statement, taken by name; whatever is left is an unknown key.
pub(super) struct Fields {
    pub(super) line: u32,
    pub(super) vcol: u32,
    pub(super) items: Vec<Item>,
    /// VUGPATTERN (SR1351): the document's `lin`, THE integer slot's whole-number band.
    pub(super) lin: f64,
}

impl Fields {
    pub(super) fn opt(&mut self, k: &str) -> Option<V> {
        let i = self.items.iter().position(|it| it.key == k)?;
        Some(self.items.remove(i).v)
    }
    pub(super) fn req(&mut self, k: &'static str) -> Result<V, Refusal> {
        self.opt(k).ok_or(Refusal { line: self.line, col: self.vcol, what: What::MissingKey(k) })
    }
    pub(super) fn f64(&mut self, k: &'static str) -> Result<f64, Refusal> {
        let v = self.req(k)?;
        num(&v, k, self.line)
    }
    pub(super) fn u32(&mut self, k: &'static str) -> Result<u32, Refusal> {
        let v = self.req(k)?;
        Ok(int_max(&v, k, self.line, u32::MAX as u64, self.lin)? as u32)
    }
    pub(super) fn nums<const N: usize>(&mut self, k: &'static str) -> Result<[f64; N], Refusal> {
        let v = self.req(k)?;
        nums::<N>(&v, k, self.line)
    }
    pub(super) fn vec3(&mut self, k: &'static str) -> Result<Vec3, Refusal> {
        let v = self.req(k)?;
        vec3(&v, k, self.line)
    }
    pub(super) fn vec2(&mut self, k: &'static str) -> Result<Vec2, Refusal> {
        let [x, y] = self.nums::<2>(k)?;
        Ok(Vec2 { x, y })
    }
    pub(super) fn pts(&mut self, k: &'static str) -> Result<Vec<Vec2>, Refusal> {
        let v = self.req(k)?;
        pts(&v, k, self.line)
    }
    pub(super) fn polys(&mut self, k: &'static str) -> Result<Vec<Vec<Vec2>>, Refusal> {
        let v = self.req(k)?;
        polys(&v, k, self.line)
    }
    pub(super) fn text(&mut self, k: &'static str) -> Result<String, Refusal> {
        let v = self.req(k)?;
        text(&v, k, self.line)
    }
    pub(super) fn pick<T: Copy>(&mut self, k: &'static str, table: &[(&'static str, T)]) -> Result<T, Refusal> {
        let v = self.req(k)?;
        pick(&v, k, self.line, table)
    }
    pub(super) fn target(&mut self, st: &State, k: &'static str, want: Kind) -> Result<String, Refusal> {
        let v = self.req(k)?;
        st.target(&v, k, self.line, want)
    }
    pub(super) fn entity(&mut self, st: &State, k: &'static str, sk: &str) -> Result<String, Refusal> {
        let v = self.req(k)?;
        st.entity(&v, k, self.line, sk)
    }
    pub(super) fn pref(&mut self, st: &State, k: &'static str, sk: &str) -> Result<PRef, Refusal> {
        let v = self.req(k)?;
        st.pref(&v, k, self.line, sk)
    }
    pub(super) fn done(self) -> Result<(), Refusal> {
        match self.items.into_iter().next() {
            None => Ok(()),
            Some(it) => Err(Refusal { line: self.line, col: it.kcol, what: What::UnknownKey(it.key) }),
        }
    }
}

pub(super) fn need_id(t_id: Option<(String, u32)>, line: u32, vcol: u32) -> Result<(String, u32), Refusal> {
    t_id.ok_or(Refusal { line, col: vcol, what: What::BadId })
}

pub(super) fn no_id(t_id: &Option<(String, u32)>, line: u32) -> Result<(), Refusal> {
    match t_id {
        Some((_, col)) => Err(Refusal { line, col: *col, what: What::BadId }),
        None => Ok(()),
    }
}

/// VUGSTUDY (SR1370): an `axes=` value: a list of distinct words among `x` `y` `z` (at least one).
pub(super) fn axes(v: &V, line: u32) -> Result<[bool; 3], Refusal> {
    let xs = list(v, "axes", line)?;
    let mut out = [false; 3];
    if xs.is_empty() {
        return Err(bad(v, "axes", line));
    }
    for x in xs {
        let k = match &x.val {
            Val::Word(w) if w == "x" => 0,
            Val::Word(w) if w == "y" => 1,
            Val::Word(w) if w == "z" => 2,
            _ => return Err(bad(x, "axes", line)),
        };
        if out[k] {
            return Err(bad(x, "axes", line));
        }
        out[k] = true;
    }
    Ok(out)
}
