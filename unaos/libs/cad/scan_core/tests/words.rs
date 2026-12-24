//! FILE-NOTE-NAMES (LEDGER SR1812): every refusal of the scan core, and of the recording and mesh cores it reads, with the sentence a person sees.
//! `words.txt` is the whole list, one line each, `<the code's name>\t<the sentence>`.

use probe_core::recording::RecordingError as R;
use probe_core::{FrameError as F, PixelFormat, wire::WireError};
use scan_core::deviation::{DesignError, DeviationError as V};
use scan_core::fuse::{FuseError as U, PrbError as P};
use scan_core::gdt::{DatumError as D, GdtSpecError as G, KINDS, Kind};
use scan_core::graph::{GraphError, Refused as L};
use scan_core::{FitError, ScanError as S, Topo, TrackError as T, words};

/// Nothing of the code in it, one line, and it says what to change after what is wrong.
fn plain(s: &str) {
    let b: Vec<char> = s.chars().collect();
    assert!(!b.windows(2).any(|w| w[0].is_lowercase() && w[1].is_uppercase()), "a code name: {s}");
    assert!(!s.contains("::") && !s.contains(['{', '}', '_', '\n']) && !s.contains("NaN") && !s.contains("inf "), "{s}");
    assert!(s.contains("; ") && !s.ends_with('.'), "what is wrong; what to change: {s}");
}

#[test]
fn every_refusal_is_said_in_words() {
    let mut all: Vec<(String, String)> = Vec::new();
    macro_rules! say { ($f:expr; $($e:expr),* $(,)?) => { $( let e = $e; all.push((format!("{e:?}"), $f(&e))); )* } }
    say!(words::frame; F::Empty, F::StrideTooShort { stride: 3, row: 4 }, F::OddWidth, F::Short { have: 3, need: 4 });
    say!(words::recording; R::Empty, R::Header { index: 0, offset: 0, error: WireError::Magic }, R::Truncated { index: 2, offset: 9, need: 8, have: 1 },
        R::Frame { index: 1, offset: 9, error: F::OddWidth }, R::Encode { index: 1, error: WireError::Magic });
    say!(words::topo; Topo::IndexOutOfRange { tri: 1, index: 9 }, Topo::NonManifold { edge: [1, 2], uses: 3 }, Topo::Inconsistent { edge: [1, 2] },
        Topo::NonManifoldVertex { v: 4 }, Topo::NotClosed { boundary_edges: 7 });
    say!(S::words; S::NotDepth { format: PixelFormat::Z16 }, S::SizeMismatch { frame: (640, 480), intrinsics: (848, 480) }, S::NoFocal, S::IntrinsicsChanged, S::NoDepth, S::NoOverlap,
        S::VoxelTooFine { need_blocks: 9, budget: 4 }, S::BadVoxel { voxel_mm: 0.0 }, S::BadTrunc { trunc_mm: 5.0, voxel_mm: 4.0 }, S::NoFrames, S::NoSurface);
    say!(T::words; T::NoModel, T::Lost { inliers: 40, residual_mm: 6.2517 }, T::Lost { inliers: 0, residual_mm: f64::INFINITY }, T::GravityDisagrees { deg: 12.34 }, T::Scan(S::NoDepth));
    say!(L::words; L::Lost { inliers: 40, residual_mm: 6.2517 }, L::Lost { inliers: 0, residual_mm: f64::INFINITY }, L::Gate { frac: 0.314, rms_mm: 8.0 }, L::Slid { deg: 12.0, mm: 140.0 },
        L::NoFrame { frame: 3 }, L::Scan(S::NoOverlap));
    say!(V::words; V::EmptyScan, V::EmptyDesign, V::FaceCount { triangles: 3, face_of: 2 }, V::FaceIndex { tri: 1, face: 9, faces: 6 }, V::NoAlignment { rms_mm: 19.1444, pairs: 812 },
        V::NoAlignment { rms_mm: f64::INFINITY, pairs: 0 }, V::Unconstrained { level: 2 });
    say!(DesignError::words; DesignError::Tessellate { solid: "box".into(), error: brep_core::Refusal::Undecidable }, DesignError::FaceId { solid: "box".into(), id: 7 }, DesignError::Design(V::EmptyDesign));
    say!(FitError::words; FitError::TooFewPoints { have: 2, need: 3 }, FitError::NormalsMismatch { points: 3, normals: 2 }, FitError::NoConsensus);
    say!(GraphError::words; GraphError::TooManyNodes { nodes: 900, max: 512 }, GraphError::Singular);
    say!(U::words; U::Volume(S::NoFocal), U::Integrate { frame: 0, error: S::NoDepth }, U::Track { frame: 4, error: T::NoModel }, U::NoFrame { frame: 4 });
    say!(P::words; P::Recording(R::Empty), P::NoDepthFrames, P::NoDepthUnits { index: 0 }, P::NoIntrinsics { index: 0 }, P::Fuse(U::Volume(S::NoFocal)), P::Extract(S::NoSurface));
    say!(D::words; D::NoFace { label: 'B', face: 9 }, D::DatumSurface { label: 'A', face: 1, surface: "cylinder" }, D::DatumSurface { label: 'C', face: 1, surface: "other" },
        D::DatumFit { label: 'B', face: 1, n: 3 }, D::Degenerate { label: 'C' });
    say!(G::words; G::GdtFace, G::GdtKind { kind: "".into() }, G::GdtKind { kind: "roundness".into() }, G::BadTol { tol: "0".into() }, G::BadUz { uz: "x".into() });
    for (k, s) in [("no face", words::no_face("lid")), ("no datum face", words::no_datum_face('B', "lid")), ("other kind", words::not_that_kind("lid", "profile"))] {
        all.push((k.into(), s));
    }
    for k in ["flatness", "cylindricity", "position"] {
        all.push((k.into(), words::not_that_kind("lid", k)));
    }
    let text: String = all.iter().map(|(k, s)| format!("{k}\t{s}\n")).collect();
    all.iter().for_each(|(_, s)| plain(s));
    if let Ok(to) = std::env::var("WORDS_TO") { std::fs::write(to, &text).unwrap(); }
    assert_eq!(text, include_str!("words.txt"));
}

/// The kinds a sentence lists are the kinds there are.
#[test]
fn the_kinds_listed_are_the_kinds_read() {
    let names: Vec<&str> = KINDS.split(", ").flat_map(|s| s.split(" and ")).collect();
    assert_eq!(names, [Kind::Flatness, Kind::Cylindricity, Kind::Position, Kind::Profile].map(Kind::name));
    assert!(names.iter().all(|n| Kind::parse(n).is_some_and(|k| k.name() == *n)));
}
