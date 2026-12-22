// SPDX-License-Identifier: LGPL-3.0-or-later
//! What a camera puts inside its files, written by the test (no real camera file is in the tree): an EXIF block with an
//! orientation and a small JPEG (IFD1, tags 513 / 514) spliced into a photo, and a preview into raw_core's own ARW.

use pixel_core::raw::raw_core::synth::{Coding, Opts, arw_with};

/// `photo` with an EXIF APP1 straight after its SOI: IFD0's orientation, and `small` as IFD1's picture.
pub fn exif(photo: &[u8], orientation: u8, small: Option<&[u8]>) -> Vec<u8> {
    let mut t = b"II\x2a\x00\x08\0\0\0".to_vec();
    let entry = |t: &mut Vec<u8>, tag: u16, ty: u16, v: u32| {
        t.extend(tag.to_le_bytes());
        t.extend(ty.to_le_bytes());
        t.extend(1u32.to_le_bytes());
        t.extend(v.to_le_bytes());
    };
    t.extend(1u16.to_le_bytes());
    entry(&mut t, 274, 3, orientation as u32);
    t.extend(if small.is_some() { 26u32 } else { 0 }.to_le_bytes());
    if let Some(s) = small {
        t.extend(3u16.to_le_bytes());
        entry(&mut t, 259, 3, 6);
        entry(&mut t, 513, 4, 26 + 2 + 36 + 4);
        entry(&mut t, 514, 4, s.len() as u32);
        t.extend(0u32.to_le_bytes());
        assert_eq!(t.len(), 68);
        t.extend(s);
    }
    let mut out = photo[..2].to_vec();
    out.extend([0xFF, 0xE1]);
    out.extend(((t.len() + 8) as u16).to_be_bytes());
    out.extend(b"Exif\0\0");
    out.extend(t);
    out.extend(&photo[2..]);
    out
}

/// raw_core's ARW of `w x h` (a grey ramp behind it) whose preview is `jpeg` (None: it has none), appended to the file.
pub fn arw(w: u32, h: u32, jpeg: Option<&[u8]>) -> Vec<u8> {
    let samples: Vec<u16> = (0..h).flat_map(|y| (0..w).map(move |x| 600 + ((x + y) * 4000 / (w + h)) as u16)).collect();
    let mut b = arw_with(w, h, &samples, Coding::Plain14, Opts { preview: jpeg.is_some(), ..Opts::default() });
    let Some(j) = jpeg else { return b };
    let (at, len) = (b.len() as u32, j.len() as u32);
    let u16_at = |b: &[u8], o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    let mut ifd = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
    while ifd != 0 {
        let n = u16_at(&b, ifd) as usize;
        for k in 0..n {
            let e = ifd + 2 + 12 * k;
            match u16_at(&b, e) {
                513 => b[e + 8..e + 12].copy_from_slice(&at.to_le_bytes()),
                514 => b[e + 8..e + 12].copy_from_slice(&len.to_le_bytes()),
                _ => {}
            }
        }
        let next = ifd + 2 + 12 * n;
        ifd = u32::from_le_bytes(b[next..next + 4].try_into().unwrap()) as usize;
    }
    b.extend(j);
    b
}
