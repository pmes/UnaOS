// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Documents the tests and the UnaOS face's selftest read from ONE copy (VUGF2 C1; moved from tests/heap.rs).

/// A 40 x 30 x 10 plate with a 5 mm-radius pocket 4 mm deep at (20, 15) cut into its top: volume 12000 - 100 pi mm^3.
pub const POCKET: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point s1a sketch=s1 x=0 y=0
point s1b sketch=s1 x=40 y=0
point s1c sketch=s1 x=40 y=30
point s1d sketch=s1 x=0 y=30
line s1l1 sketch=s1 a=s1a b=s1b
line s1l2 sketch=s1 a=s1b b=s1c
line s1l3 sketch=s1 a=s1c b=s1d
line s1l4 sketch=s1 a=s1d b=s1a
extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10
sketch s o=[0 0 10] z=[0 0 1] x=[1 0 0]
point e0 sketch=s x=20 y=15
circle e1 sketch=s centre=e0 r=5
extrude x0 sketch=s outer=e1 dir=[0 0 -1] length=4 as=cut into=plate
";
