//! FILE-NOTE-NAMES (LEDGER SR1812): what the scan tool's refusals say to a person: what is wrong and what to change, a flag named where a flag is the way.
//! scan_core's and doc_core's are said by those cores; no match has a `_` arm, so a new refusal does not compile until it is said.

use crate::Refusal;
use scan_core::words as core;

impl Refusal {
    pub fn words(&self) -> String {
        match self {
            Refusal::Io { path, error } => format!("{path}: {error}"),
            Refusal::InputKind { path } => format!("{path} is no kind of scan that is read here; give a .prb, a .csv or a .raw"),
            Refusal::Recording(e) => core::recording(e),
            Refusal::NoDepthFrames => "the file holds no picture of distances; record the probe's depth stream".into(),
            Refusal::FrameIndex { frame, frames } => format!("there is no picture {frame} in the file; give --frame from 0 to {}", frames.saturating_sub(1)),
            Refusal::NoDepthUnits { index } => format!("part {} of the recording does not say how long its unit of distance is; give it as --units-um 1000", index + 1),
            Refusal::UnitsZero => "the unit of distance is given as 0; give --units-um above 0, as 1000".into(),
            Refusal::PartialIntrinsics => "some of the lens figures are given and some are not; give all of --fx --fy --ppx --ppy, or none".into(),
            Refusal::NoIntrinsics { index } => format!("picture {} has no lens figures; give them as --fx --fy --ppx --ppy", index + 1),
            Refusal::CsvEmpty => "the file has no rows; save it again".into(),
            Refusal::CsvNumber { row, col } => format!("row {}, column {} is not a number; save the file again", row + 1, col + 1),
            Refusal::CsvRagged { row, cols, expected } => format!("row {} has {cols} columns and the first has {expected}; save the file again", row + 1),
            Refusal::CsvDepthRange { row, col } => format!("the distance in row {}, column {} is below 0 or too far to hold; check --units-um, or whether the file needs --csv-raw", row + 1, col + 1),
            Refusal::RawNoGeometry => "a .raw file does not say how large it is; give --meta with the file saved beside it, or --width and --height".into(),
            Refusal::RawSize { len, height } => format!("the file is {len} bytes long, which does not make {height} rows of distances; give the --meta or the --height that goes with it"),
            Refusal::Meta { key } => format!("the --meta file does not give \"{key}\", or not as a number; use the one saved beside the .raw"),
            Refusal::MetaFormat { format, bytes_per_pixel } => format!("the .raw is saved as {format} with {bytes_per_pixel} bytes a dot; save it as Z16, which has 2"),
            Refusal::Frame(e) => core::frame(e),
            Refusal::ManyFramesNoPose { frames } => format!("the file has {frames} pictures and nothing says where each was taken from; give --track, --poses or --turntable, or pick one with --frame"),
            Refusal::PoseFlags => "--turntable, --poses and --track each say where the pictures were taken from, and --frame picks one; give only one of the four".into(),
            Refusal::TurntableNoRadius => "--turntable needs how far the probe is from the table's middle; give --radius in mm".into(),
            Refusal::PoseLine { line, numbers: 0 } => format!("line {line} of the --poses file has something that is not a number; write 12 numbers on it"),
            Refusal::PoseLine { line, numbers: 12 } => format!("line {line} of the --poses file has a number that is not finite; write 12 plain numbers on it"),
            Refusal::PoseLine { line, numbers } => format!("line {line} of the --poses file has {numbers} numbers; write 12 on it"),
            Refusal::PoseCount { poses, frames } => format!("the --poses file has {poses} places and the scan {frames} pictures; give one place for each picture"),
            Refusal::PoseNotRigid { line } => format!("line {line} of the --poses file stretches or mirrors the part; write a turn and a move only"),
            Refusal::Volume(e) | Refusal::Extract(e) => e.words(),
            Refusal::Integrate { frame, error } => format!("picture {}: {}", frame + 1, error.words()),
            Refusal::Track { frame, error } => format!("picture {}: {}", frame + 1, error.words()),
            Refusal::DesignRead(e) => format!("the design does not read: {e}"),
            Refusal::Design { line, id, fault } => format!("the design does not build: line {line}, {id}: {}", fault.words()),
            Refusal::DesignEmpty => core::no_body(),
            Refusal::Tessellate { solid, error } => core::tessellate(solid, error),
            Refusal::DesignFaceId { solid, .. } => core::face_lost(solid),
            Refusal::Deviation(e) => e.words(),
            Refusal::GdtFace { face } => core::no_face(face),
            Refusal::GdtKind { face, kind } => core::not_that_kind(face, kind),
            Refusal::GdtWithoutAgainst => "--gdt, --datum and --vugreport are read against a design; give it with --against".into(),
            Refusal::GdtDatumFace { label, face } => core::no_datum_face(*label, face),
            Refusal::GdtDatum { face, error } => format!("{face}: {}", error.words()),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Refusal as R;
    use probe_core::FrameError;
    use probe_core::recording::RecordingError;
    use scan_core::gdt::DatumError;
    use scan_core::{DeviationError, ScanError, TrackError};

    /// Every refusal of the tool with its sentence (words.txt): nothing of the code in it, and what to change after what is wrong. A file's own error
    /// (the system's words after the path) and a design's (doc_core's) are those of others.
    #[test]
    fn every_refusal_is_said_in_words() {
        let read = doc_core::read("nonsense\n").unwrap_err();
        let all = [
            R::Io { path: "a.prb".into(), error: "No such file; check the name".into() },
            R::InputKind { path: "a.txt".into() },
            R::Recording(RecordingError::Empty),
            R::NoDepthFrames,
            R::FrameIndex { frame: 9, frames: 3 },
            R::NoDepthUnits { index: 0 },
            R::UnitsZero,
            R::PartialIntrinsics,
            R::NoIntrinsics { index: 0 },
            R::CsvEmpty,
            R::CsvNumber { row: 0, col: 4 },
            R::CsvRagged { row: 1, cols: 3, expected: 4 },
            R::CsvDepthRange { row: 0, col: 4 },
            R::RawNoGeometry,
            R::RawSize { len: 100, height: 7 },
            R::Meta { key: "Bytes per pixel" },
            R::MetaFormat { format: "RGB8".into(), bytes_per_pixel: "3".into() },
            R::Frame(FrameError::Empty),
            R::ManyFramesNoPose { frames: 3 },
            R::PoseFlags,
            R::TurntableNoRadius,
            R::PoseLine { line: 2, numbers: 0 },
            R::PoseLine { line: 2, numbers: 11 },
            R::PoseLine { line: 2, numbers: 12 },
            R::PoseCount { poses: 2, frames: 3 },
            R::PoseNotRigid { line: 2 },
            R::Volume(ScanError::BadVoxel { voxel_mm: 0.0 }),
            R::Integrate { frame: 0, error: ScanError::NoDepth },
            R::Track { frame: 1, error: TrackError::NoModel },
            R::Extract(ScanError::NoSurface),
            R::DesignRead(read),
            R::Design { line: 3, id: "f".into(), fault: doc_core::Fault::Brep(brep_core::Refusal::Undecidable) },
            R::DesignEmpty,
            R::Tessellate { solid: "box".into(), error: brep_core::Refusal::Undecidable },
            R::DesignFaceId { solid: "box".into(), id: 7 },
            R::Deviation(DeviationError::EmptyScan),
            R::GdtFace { face: "lid".into() },
            R::GdtKind { face: "lid".into(), kind: "position" },
            R::GdtWithoutAgainst,
            R::GdtDatumFace { label: 'B', face: "lid".into() },
            R::GdtDatum { face: "lid".into(), error: DatumError::DatumFit { label: 'B', face: 1, n: 3 } },
        ];
        let mut text = String::new();
        for r in &all {
            let (name, s) = (format!("{r:?}"), r.words());
            let b: Vec<char> = s.chars().collect();
            assert!(!b.windows(2).any(|w| w[0].is_lowercase() && w[1].is_uppercase()), "a code name: {s}");
            assert!(!s.contains("::") && !s.contains(['{', '}', '_', '\n']) && s.contains("; ") && !s.ends_with('.'), "{s}");
            text += &format!("{}\t{s}\n", name.split([' ', '(']).next().unwrap());
        }
        if let Ok(to) = std::env::var("WORDS_TO") { std::fs::write(to, &text).unwrap(); }
        assert_eq!(text, include_str!("../tests/words.txt"));
    }
}
