// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-IMAGE-OUT (LEDGER SR1701): a decoded picture as the engine holds it: straight RGBA8, row by row.

/// `width x height` pixels of straight RGBA8, exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raster {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Raster {
    /// All of it transparent.
    pub fn new(width: u32, height: u32) -> Raster {
        Raster { width, height, rgba: vec![0; width as usize * height as usize * 4] }
    }
    /// `None` when `rgba` is not as long as `width x height` is.
    pub fn from_raw(width: u32, height: u32, rgba: Vec<u8>) -> Option<Raster> {
        let len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        (rgba.len() == len).then_some(Raster { width, height, rgba })
    }
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    pub fn as_raw(&self) -> &Vec<u8> {
        &self.rgba
    }
    pub fn into_raw(self) -> Vec<u8> {
        self.rgba
    }
    /// The pixel at (`x`, `y`), which lies in it.
    pub fn get_pixel(&self, x: u32, y: u32) -> [u8; 4] {
        debug_assert!(x < self.width);
        let at = (y as usize * self.width as usize + x as usize) * 4;
        [self.rgba[at], self.rgba[at + 1], self.rgba[at + 2], self.rgba[at + 3]]
    }
    /// Every pixel with its place, row by row.
    pub fn enumerate_pixels(&self) -> impl Iterator<Item = (u32, u32, [u8; 4])> + '_ {
        let w = self.width.max(1) as usize;
        self.rgba.as_chunks::<4>().0.iter().enumerate().map(move |(i, p)| ((i % w) as u32, (i / w) as u32, *p))
    }
}

/// A PNG file whose pixel (x, y) is `f(x, y)`, for the tests.
#[cfg(test)]
pub(crate) fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let px: Vec<u8> = (0..w * h).flat_map(|i| f(i % w, i / w)).collect();
    pixel_core::png::encode::encode_rgba(w, h, &px).unwrap()
}

#[cfg(test)]
mod tests {
    use super::Raster;

    #[test]
    fn raster_is_its_pixels() {
        assert!(Raster::from_raw(2, 2, vec![0; 15]).is_none() && Raster::from_raw(2, 2, vec![0; 17]).is_none());
        assert!(Raster::from_raw(u32::MAX, u32::MAX, vec![]).is_none());
        let r = Raster::from_raw(3, 2, (0..24).collect()).unwrap();
        assert_eq!((r.dimensions(), r.get_pixel(2, 0), r.get_pixel(0, 1)), ((3, 2), [8, 9, 10, 11], [12, 13, 14, 15]));
        let all: Vec<_> = r.enumerate_pixels().collect();
        assert_eq!((all.len(), all[4]), (6, (1, 1, [16, 17, 18, 19])));
        assert!(all.iter().all(|&(x, y, p)| p == r.get_pixel(x, y)));
        assert_eq!(Raster::new(5, 1).into_raw(), [0; 20]);
        assert_eq!(Raster::new(0, 7).enumerate_pixels().count(), 0);
    }
}
