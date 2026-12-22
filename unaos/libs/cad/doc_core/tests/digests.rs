// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SR1572: every design document kept under docs/dev/evidence replays to the solid it did when its digests were taken:
//! per body, FNV-1a of its mass properties (every f64 to the bit) and of its tessellation at 0.05 mm (positions to the
//! bit, triangles). The record is docs/dev/evidence/wave36-seat/vugcut/run/sr1572-digests.txt; a body that moves is a
//! named change of that file with its reason in the commit, or a defect.

use brep_core::{properties, tessellate};
use doc_core::{read, replay};
use std::path::{Path, PathBuf};

fn fnv(h: u64, b: &[u8]) -> u64 {
    b.iter().fold(h, |h, x| (h ^ *x as u64).wrapping_mul(0x100000001b3))
}
const FNV0: u64 = 0xcbf29ce484222325;

fn vugs(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).expect("the evidence folder").flatten() {
        let p = e.path();
        if p.is_dir() {
            vugs(&p, out);
        } else if p.extension().is_some_and(|x| x == "vug") {
            out.push(p);
        }
    }
}

fn digests(root: &Path) -> String {
    let mut files = Vec::new();
    vugs(root, &mut files);
    files.sort();
    let mut out = String::new();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        let name = f.strip_prefix(root).unwrap().display().to_string();
        let d = read(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = replay(&d, d.tol);
        out += &format!("{name} failures {}\n", r.failures.len());
        for b in &r.bodies {
            // Debug of an f64 is its shortest round-trip text: equal text, equal bits.
            let m = fnv(FNV0, format!("{:?}", properties(&b.brep, d.tol).unwrap()).as_bytes());
            let t = tessellate(&b.brep, 0.05, d.tol).unwrap().mesh;
            let mut h = FNV0;
            for p in &t.positions {
                for x in [p.x, p.y, p.z] {
                    h = fnv(h, &x.to_bits().to_le_bytes());
                }
            }
            for tri in &t.triangles {
                for i in tri {
                    h = fnv(h, &i.to_le_bytes());
                }
            }
            out += &format!("  {} mass {m:016x} tess {h:016x}\n", b.id);
        }
    }
    out
}

#[test]
fn the_evidence_documents_replay_to_their_recorded_solids() {
    let root = std::env::var("VUG_EVIDENCE").map(PathBuf::from).unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence"));
    let now = digests(&root);
    println!("{now}");
    let rec = std::fs::read_to_string(root.join("wave36-seat/vugcut/run/sr1572-digests.txt")).unwrap_or_default();
    for l in now.lines() {
        assert!(rec.lines().any(|x| x == l), "not in the record: {l}");
    }
}
