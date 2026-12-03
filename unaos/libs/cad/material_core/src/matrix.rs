// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The constitutive matrices: compliance S (strain = S stress) and stiffness C = S⁻¹ (stress = C strain), 6 x 6 in
//! Voigt order [xx, yy, zz, yz, zx, xy] with ENGINEERING shear strain (γ = 2ε), in MPa and 1/MPa; both in closed form,
//! each off-diagonal written once into both slots so the matrices are symmetric by construction; and the Bond
//! rotation into a part frame.
//!
//! References: isotropic — Timoshenko & Goodier, Theory of Elasticity (3rd ed., 1970) §3-§6: λ = E ν / ((1 + ν)(1 - 2ν)),
//! μ = G = E / (2 (1 + ν)), C11 = λ + 2μ, C12 = λ, C44 = μ. Transversely isotropic (axis z) — Jones, Mechanics of
//! Composite Materials (2nd ed., 1999) §2.2-§2.4: S11 = S22 = 1/E_xy, S12 = -ν_xy/E_xy, S13 = S23 = -ν_xz/E_xy,
//! S33 = 1/E_z, S44 = S55 = 1/G_xz, S66 = 2 (1 + ν_xy)/E_xy. Its stiffness inverts the normal block
//! [[a, b, c], [b, a, c], [c, c, d]] by its eigen-split: (1, -1, 0) carries a - b, the span of (1, 1, 0)/√2 and
//! (0, 0, 1) the 2 x 2 block [[a + b, √2 c], [√2 c, d]] of determinant D2 = (a + b) d - 2c².

use alloc::vec::Vec;

use geom_core::Mat3;

use crate::MaterialError;
use crate::field::Field;
use crate::material::{Material, Model};

/// A 6 x 6 matrix, row-major (`m[row][col]`), Voigt order [xx, yy, zz, yz, zx, xy].
pub type Voigt6 = [[f64; 6]; 6];

/// A value derived from an entry's fields, with whether any field it used is still recalled (not checked against its
/// document): a face and fea_core carry `recalled` through to every result line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Derived<T> {
    pub value: T,
    pub recalled: bool,
}

fn sym(m: &mut Voigt6, i: usize, j: usize, v: f64) {
    m[i][j] = v;
    m[j][i] = v;
}

pub(crate) fn flat(m: &Voigt6) -> Vec<f64> {
    m.iter().flat_map(|r| r.iter().copied()).collect()
}

/// `NotReciprocal` on the first slot whose transpose differs bitwise.
pub(crate) fn reciprocal(id: &str, m: &Voigt6) -> Result<(), MaterialError> {
    for i in 0..6 {
        for j in i + 1..6 {
            if m[i][j].to_bits() != m[j][i].to_bits() {
                return Err(MaterialError::NotReciprocal { id: alloc::string::String::from(id), i, j });
            }
        }
    }
    Ok(())
}

impl Material {
    fn recalled_of(&self, fields: &[Field]) -> bool {
        fields.iter().any(|&f| self.field(f).map(|s| s.is_recalled()).unwrap_or(false))
    }

    fn elastic_fields(&self) -> &'static [Field] {
        match &self.model {
            Model::Isotropic(_) => &[Field::Young, Field::Poisson],
            Model::Transverse(_) => {
                &[Field::YoungXy, Field::YoungZ, Field::PoissonXy, Field::PoissonXz, Field::ShearXz]
            }
        }
    }

    pub(crate) fn compliance_raw(&self) -> Result<Voigt6, MaterialError> {
        let mut s = [[0.0; 6]; 6];
        match &self.model {
            Model::Isotropic(_) => {
                let e = self.v(Field::Young)?;
                let nu = self.v(Field::Poisson)?;
                for i in 0..3 {
                    s[i][i] = 1.0 / e;
                    s[i + 3][i + 3] = 2.0 * (1.0 + nu) / e;
                }
                sym(&mut s, 0, 1, -nu / e);
                sym(&mut s, 0, 2, -nu / e);
                sym(&mut s, 1, 2, -nu / e);
            }
            Model::Transverse(_) => {
                let exy = self.v(Field::YoungXy)?;
                let ez = self.v(Field::YoungZ)?;
                let nxy = self.v(Field::PoissonXy)?;
                let nxz = self.v(Field::PoissonXz)?;
                let gxz = self.v(Field::ShearXz)?;
                s[0][0] = 1.0 / exy;
                s[1][1] = 1.0 / exy;
                s[2][2] = 1.0 / ez;
                sym(&mut s, 0, 1, -nxy / exy);
                sym(&mut s, 0, 2, -nxz / exy);
                sym(&mut s, 1, 2, -nxz / exy);
                s[3][3] = 1.0 / gxz;
                s[4][4] = 1.0 / gxz;
                s[5][5] = 2.0 * (1.0 + nxy) / exy;
            }
        }
        Ok(s)
    }

    pub(crate) fn stiffness_raw(&self) -> Result<Voigt6, MaterialError> {
        let mut c = [[0.0; 6]; 6];
        match &self.model {
            Model::Isotropic(_) => {
                let e = self.v(Field::Young)?;
                let nu = self.v(Field::Poisson)?;
                let lam = e * nu / ((1.0 + nu) * (1.0 - 2.0 * nu));
                let mu = e / (2.0 * (1.0 + nu));
                for i in 0..3 {
                    c[i][i] = lam + 2.0 * mu;
                    c[i + 3][i + 3] = mu;
                }
                sym(&mut c, 0, 1, lam);
                sym(&mut c, 0, 2, lam);
                sym(&mut c, 1, 2, lam);
            }
            Model::Transverse(_) => {
                let exy = self.v(Field::YoungXy)?;
                let ez = self.v(Field::YoungZ)?;
                let nxy = self.v(Field::PoissonXy)?;
                let nxz = self.v(Field::PoissonXz)?;
                let gxz = self.v(Field::ShearXz)?;
                let a = 1.0 / exy;
                let b = -nxy / exy;
                let cc = -nxz / exy;
                let d = 1.0 / ez;
                let amb = a - b;
                let d2 = (a + b) * d - 2.0 * cc * cc;
                let c11 = (1.0 / amb + d / d2) / 2.0;
                c[0][0] = c11;
                c[1][1] = c11;
                c[2][2] = (a + b) / d2;
                sym(&mut c, 0, 1, (-1.0 / amb + d / d2) / 2.0);
                sym(&mut c, 0, 2, -cc / d2);
                sym(&mut c, 1, 2, -cc / d2);
                c[3][3] = gxz;
                c[4][4] = gxz;
                c[5][5] = 1.0 / (2.0 * amb);
            }
        }
        Ok(c)
    }

    /// The compliance S (1/MPa). Runs [`Material::check`] first; refuses `MaterialField` for an absent constant.
    pub fn compliance(&self) -> Result<Derived<Voigt6>, MaterialError> {
        self.check()?;
        let value = self.compliance_raw()?;
        Ok(Derived { value, recalled: self.recalled_of(self.elastic_fields()) })
    }

    /// The stiffness C = S⁻¹ (MPa), in closed form. Runs [`Material::check`] first; refuses `MaterialField` for an
    /// absent constant.
    pub fn stiffness(&self) -> Result<Derived<Voigt6>, MaterialError> {
        self.check()?;
        let value = self.stiffness_raw()?;
        Ok(Derived { value, recalled: self.recalled_of(self.elastic_fields()) })
    }

    /// The shear modulus (MPa): isotropic E / (2 (1 + ν)), derived; transversely isotropic G_xz, stored.
    pub fn shear_modulus(&self) -> Result<Derived<f64>, MaterialError> {
        self.check()?;
        match &self.model {
            Model::Isotropic(_) => {
                let e = self.v(Field::Young)?;
                let nu = self.v(Field::Poisson)?;
                Ok(Derived { value: e / (2.0 * (1.0 + nu)), recalled: self.recalled_of(&[Field::Young, Field::Poisson]) })
            }
            Model::Transverse(_) => {
                Ok(Derived { value: self.v(Field::ShearXz)?, recalled: self.recalled_of(&[Field::ShearXz]) })
            }
        }
    }

    /// The density (t/mm³).
    pub fn density(&self) -> Result<Derived<f64>, MaterialError> {
        self.check()?;
        Ok(Derived { value: self.v(Field::Density)?, recalled: self.recalled_of(&[Field::Density]) })
    }

    /// The thermal expansion as a Voigt strain per kelvin: [α, α, α, 0, 0, 0] isotropic, [α_xy, α_xy, α_z, 0, 0, 0]
    /// transversely isotropic.
    pub fn expansion_voigt(&self) -> Result<Derived<[f64; 6]>, MaterialError> {
        self.check()?;
        match &self.model {
            Model::Isotropic(_) => {
                let a = self.v(Field::Expansion)?;
                Ok(Derived { value: [a, a, a, 0.0, 0.0, 0.0], recalled: self.recalled_of(&[Field::Expansion]) })
            }
            Model::Transverse(_) => {
                let axy = self.v(Field::ExpansionXy)?;
                let az = self.v(Field::ExpansionZ)?;
                Ok(Derived {
                    value: [axy, axy, az, 0.0, 0.0, 0.0],
                    recalled: self.recalled_of(&[Field::ExpansionXy, Field::ExpansionZ]),
                })
            }
        }
    }
}

/// The stiffness `c` (material frame) in the part frame, where `r` is the rotation taking material-frame vectors to
/// part-frame vectors (`v_part = r v_mat`, geom_core's column-major `Mat3`): C' = M C Mᵀ with M the Bond stress
/// transformation matrix for Voigt order [xx, yy, zz, yz, zx, xy] (Bond 1943; Auld, Acoustic Fields and Waves in
/// Solids, vol. 1, §3.D; Ting, Anisotropic Elasticity §2.8). `r` is used as given; the caller passes a rotation.
pub fn rotate_stiffness(c: &Voigt6, r: &Mat3) -> Voigt6 {
    // a[i][j]: row i, column j of r.
    let col = |j: usize| r.cols[j];
    let mut a = [[0.0; 3]; 3];
    for j in 0..3 {
        let v = col(j);
        a[0][j] = v.x;
        a[1][j] = v.y;
        a[2][j] = v.z;
    }
    // Voigt index -> (i, j) pairs.
    const P: [(usize, usize); 6] = [(0, 0), (1, 1), (2, 2), (1, 2), (2, 0), (0, 1)];
    let mut m = [[0.0; 6]; 6];
    for (p, &(i, j)) in P.iter().enumerate() {
        for (q, &(k, l)) in P.iter().enumerate() {
            m[p][q] = if q < 3 { a[i][k] * a[j][l] } else { a[i][k] * a[j][l] + a[i][l] * a[j][k] };
        }
    }
    let mut mc = [[0.0; 6]; 6];
    for i in 0..6 {
        for j in 0..6 {
            let mut s = 0.0;
            for k in 0..6 {
                s += m[i][k] * c[k][j];
            }
            mc[i][j] = s;
        }
    }
    let mut out = [[0.0; 6]; 6];
    for i in 0..6 {
        for j in 0..6 {
            let mut s = 0.0;
            for k in 0..6 {
                s += mc[i][k] * m[j][k];
            }
            out[i][j] = s;
        }
    }
    out
}
