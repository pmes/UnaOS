//! CHARTER: Vug (CODEX §2, 3D) — shared-core: what photo_core's refusals, and a picture file's, say to a person (FILE-NOTE-NAMES, LEDGER SR1812): what is
//! wrong and what to change. No match has a `_` arm.

use crate::Refusal;
use alloc::format;
use alloc::string::String;

fn mm(x: f64) -> f64 {
    libm::round(x * 100.0) / 100.0
}

/// A picture file that does not open (pixel_core's own type).
pub fn image(e: &pixel_core::Error) -> String {
    use pixel_core::Error as E;
    match e {
        E::Truncated => "the picture file is cut short; copy it again".into(),
        E::UnknownFormat => "the file is no picture that is read here; save it as a PNG or a JPEG".into(),
        E::Unsupported(_) => "the picture is saved in a way that is not read here; save it as a plain PNG or JPEG".into(),
        E::Malformed(_) | E::Inflate(_) | E::Checksum(_) => "the picture file is damaged; copy it again, or save it anew".into(),
        E::TooLarge => "the picture is too large; save it smaller".into(),
        E::OutOfMemory => "there is not enough memory for the picture; save it smaller, or close something".into(),
    }
}

/// A picture that is not written (pixel_core's PNG writer).
pub fn png(e: &pixel_core::png::encode::PngError) -> String {
    use pixel_core::png::encode::PngError as P;
    match e {
        P::EmptyImage => "the picture is empty, so there is nothing to write; make the window larger".into(),
        P::TooLarge => "the picture is too large to write; make it smaller".into(),
        P::OutOfMemory => "there is not enough memory to write the picture; make it smaller, or close something".into(),
        P::BadRowLength | P::RowCountMismatch => "the picture is not as large as it says; open it again".into(),
        P::BadText => "the note to be written with the picture has letters a PNG cannot hold; name it in plain letters".into(),
    }
}

impl Refusal {
    pub fn words(&self) -> String {
        match self {
            Refusal::BadImage { .. } => "the picture is empty, or not as large as it says; take it again".into(),
            Refusal::BadPitch => "the paper's squares are more than 0 mm wide; give their width, as 5".into(),
            Refusal::NoGrid { .. } => "the paper's lines were not found; lay the part on squared paper, with its lines showing on every side, in even light".into(),
            Refusal::TooFewIntersections { have, need } => format!("{have} crossings of the paper's lines were found and {need} are needed; show more of the paper round the part"),
            Refusal::GridUnsquare { deg } => format!("the camera leans {deg:.0} degrees; hold it straight above the paper"),
            Refusal::Degenerate(_) => "the paper's lines do not make squares in the picture; take it again from straight above".into(),
            Refusal::NoPart => "no part was found on the paper; lay a dark part on light paper, two squares wide or more".into(),
            Refusal::PartClipped => "the part runs off the picture or off the paper; show all of it, with paper on every side".into(),
            Refusal::Uncertain => "the part's outline does not close; take the picture again in even light, with no hard shadow".into(),
            Refusal::Sketch(_) => "the outline does not settle as a sketch; take the picture again from straight above".into(),
            Refusal::NoSideMatch { length_mm, nearest_mm, .. } => {
                format!("the part is {} mm long in this picture and {} mm in the first; use a picture of the same part, stood on its edge", mm(*length_mm), mm(*nearest_mm))
            }
            Refusal::NoCamera { .. } => {
                format!("how high the camera was cannot be told from this picture; give its height in mm, or take the picture leaning {:.0} degrees or more", crate::CALIB_MIN_DEG)
            }
            Refusal::Parallax { height_mm, standing_mm } => {
                format!("the camera is given as {} mm high, and the part stands {} mm; give the height from the paper to the lens", mm(*height_mm), mm(*standing_mm))
            }
        }
    }
}
