// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10966: H.264 pictures of 32x32 written by hand, each macroblock its own samples or a copy. Taken by path by this crate's tests/lost_pictures.rs and
//! by Stria's tests/common/h264_film.rs.
#![allow(dead_code)]

#[derive(Default)]
pub struct Bits(pub Vec<u8>, usize);

impl Bits {
    pub fn u(&mut self, n: u32, v: u32) -> &mut Self {
        for i in (0..n).rev() {
            if self.1 % 8 == 0 {
                self.0.push(0);
            }
            *self.0.last_mut().unwrap() |= ((v >> i & 1) as u8) << (7 - self.1 % 8);
            self.1 += 1;
        }
        self
    }
    pub fn ue(&mut self, v: u32) -> &mut Self {
        let n = 32 - (v + 1).leading_zeros();
        self.u(n - 1, 0).u(n, v + 1)
    }
    pub fn align(&mut self) -> &mut Self {
        while self.1 % 8 != 0 {
            self.u(1, 0);
        }
        self
    }
}

/// The unit `head` with the bits `b` behind its start code.
pub fn unit(head: u8, b: &mut Bits) -> Vec<u8> {
    b.u(1, 1).align();
    let mut v = vec![0, 0, 0, 1, head];
    let mut zeros = 0;
    for &x in &b.0 {
        if zeros >= 2 && x <= 3 {
            v.push(3);
            zeros = 0;
        }
        v.push(x);
        zeros = if x == 0 { zeros + 1 } else { 0 };
    }
    v
}

pub fn raw(head: u8, bytes: &[u8]) -> Vec<u8> {
    [&[0, 0, 0, 1, head], bytes].concat()
}

/// Main profile, 32x32, frame_num of 4 bits, order counts of 8; `gaps`: gaps_in_frame_num_value_allowed_flag.
pub fn sets_with(gaps: bool) -> Vec<u8> {
    sets_of(gaps, None)
}

/// `buffer`: max_num_reorder_frames and max_dec_frame_buffering.
pub fn sets_of(gaps: bool, buffer: Option<(u32, u32)>) -> Vec<u8> {
    let mut s = Bits::default();
    s.u(24, 0x4D_00_1E).ue(0).ue(0).ue(0).ue(4).ue(4).u(1, gaps as u32).ue(1).ue(1).u(2, 0b11).u(1, 0).u(1, buffer.is_some() as u32);
    if let Some((reorder, most)) = buffer {
        s.u(8, 0).u(2, 0b11).ue(0).ue(0).ue(0).ue(0).ue(reorder).ue(most);
    }
    let mut p = Bits::default();
    p.ue(0).ue(0).u(2, 0).ue(0).ue(0).ue(0).u(3, 0).ue(0).ue(0).ue(0).u(3, 0);
    [unit(0x67, &mut s), unit(0x68, &mut p)].concat()
}

pub fn sets() -> Vec<u8> {
    sets_with(false)
}

/// What a slice holds: macroblocks of one luma each their own samples, or copies of the first reference (of the first of each list, for a B slice).
#[derive(Clone, Copy)]
pub enum Mbs {
    Own(u8, u32),
    Copy(u32),
    /// Copies, but the macroblock at this place its own.
    One(u8, u32),
}

#[derive(Clone, Copy)]
pub struct Pic {
    /// The unit's first byte: 0x65 an IDR picture, 0x61 another that is a reference, 0x01 one that is none.
    pub head: u8,
    /// 5 P, 6 B, 7 I.
    pub slice: u32,
    pub frame_num: u32,
    pub order: u32,
    pub first: u32,
    /// idr_pic_id of an IDR picture.
    pub id: u32,
}

pub fn slice(p: Pic, mbs: Mbs) -> Vec<u8> {
    slice_with(p, mbs, None, &[])
}

/// `first_ref`: a P slice's first reference is the short-term picture with a frame_num lower by this. `marks`: the marking commands of a picture that is
/// no IDR one, with their numbers.
pub fn slice_with(p: Pic, mbs: Mbs, first_ref: Option<u32>, marks: &[u32]) -> Vec<u8> {
    let mut b = Bits::default();
    b.ue(p.first).ue(p.slice).ue(0).u(4, p.frame_num);
    if p.head == 0x65 {
        b.ue(p.id);
    }
    b.u(8, p.order);
    match p.slice {
        5 => match first_ref {
            Some(back) => b.u(1, 0).u(1, 1).ue(0).ue(back - 1).ue(3),
            None => b.u(1, 0).u(1, 0),
        },
        6 => b.u(1, 1).u(1, 0).u(2, 0),
        _ => &mut b,
    };
    match p.head {
        0x65 => b.u(2, 0),
        0x61 if marks.is_empty() => b.u(1, 0),
        0x61 => {
            b.u(1, 1);
            for &m in marks {
                b.ue(m);
            }
            b.ue(0)
        }
        _ => &mut b,
    };
    b.ue(0);
    match mbs {
        Mbs::Own(v, n) => {
            for _ in 0..n {
                if p.slice != 7 {
                    b.ue(0);
                }
                b.ue(if p.slice == 5 { 30 } else { 25 }).align();
                (0..256).for_each(|_| {
                    b.u(8, v as u32);
                });
                (0..128).for_each(|_| {
                    b.u(8, 128);
                });
            }
        }
        Mbs::Copy(n) => {
            b.ue(n);
        }
        Mbs::One(v, at) => {
            b.ue(at).ue(30).align();
            (0..384).for_each(|k| {
                b.u(8, if k < 256 { v as u32 } else { 128 });
            });
            if at < 3 {
                b.ue(3 - at);
            }
        }
    }
    unit(p.head, &mut b)
}
