// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PNG — the decoder ([`decode`]) and the kernel's SHOTZIP encoder ([`encode`]), one module, one
//! inflater ([`crate::inflate`]).

mod decode;
pub mod encode;

pub(crate) use decode::{decode_reduced, first_is_default, is_animated};
pub use decode::{decode, interlaced, iccp_profile, unfilter_rows};
pub(crate) use decode::{ApngStepper, Parsed, parse, text_chunk, xmp_packet}; pub use decode::XMP_KEY; // VUGPHOTOCROPMETAXMP (SR631): the XMP packet reader and its `Image.text` key
