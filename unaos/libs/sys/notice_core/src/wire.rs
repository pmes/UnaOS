//! The byte forms (little endian). An event body is `[kind u8][seq u32][payload]` (`una_abi::SHELL_EV_*`).

use alloc::vec::Vec;

/// Bytes of an event body before its payload.
pub const EV_HDR: usize = 5;

/// `POST_READ`'s `how`: the Center showed it, a card showed it, take it out of the journal, take every post out.
pub const HOW_READ: u64 = 0;
pub const HOW_SHOWN: u64 = 1;
pub const HOW_DISMISS: u64 = 2;
pub const HOW_CLEAR: u64 = 3;

// Three words this kernel and the program it pins say to each other beside una-abi's: nobody else can speak them (the
// capability), and the two are built and staged together. The kernel asserts that none is one of una-abi's.
/// `SYS_SHELL` op: the rules in force, for Settings to draw (`a1` ptr, `a2` len; [`crate::rules::Rules::to_bytes`]).
pub const OP_RULES: u64 = 64;
/// Event: the person chose a rule in Settings ([`crate::rules::choice`]).
pub const EV_CHOICE: u8 = 64;
/// `LAYER_SET`'s band with this bit holds the move for the last one of a set.
pub const MORE: u64 = 0x100;
/// `LAYER_SET`'s band with this bit: a press beside the layer is told to its owner (a button event with the pointer at -1, -1).
pub const POPUP: u64 = 0x200;

/// `BELL`'s payload byte: the bell was pressed; the clock's flyout opened or closed.
pub const BELL_TOGGLE: u8 = 1;
pub const BELL_OPEN: u8 = 4;
pub const BELL_CLOCK_CLOSED: u8 = 5;

/// One event body.
pub fn event(kind: u8, seq: u32, payload: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(EV_HDR + payload.len());
    b.push(kind);
    b.extend_from_slice(&seq.to_le_bytes());
    b.extend_from_slice(payload);
    b
}

/// `(kind, seq, payload)`.
pub fn event_parse(b: &[u8]) -> Option<(u8, u32, &[u8])> {
    Some((*b.first()?, u32_at(b, 1)?, b.get(EV_HDR..)?))
}

pub fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// One journal post as the program reads it (`POST_LIST`). The action's kind and argument never cross: a press names the
/// post by `seq` and the kernel runs what it stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Post<'a> {
    pub seq: u32,
    pub at: u64,
    pub flags: u8,
    pub app: &'a [u8],
    pub title: &'a [u8],
    pub line: &'a [u8],
    pub label: &'a [u8],
}
/// Seen in the Center.
pub const P_READ: u8 = 1;
/// The event has its own surface (a dialog): Center only.
pub const P_QUIET: u8 = 2;
/// A card showed it already.
pub const P_SHOWN: u8 = 4;
/// It has an action.
pub const P_ACT: u8 = 8;

/// `POST_LIST`'s capacity argument with this bit asks for post `seq`'s poster's PICTURE instead: bits 32..48 = its side in
/// device px, the low word the buffer's bytes (side x side x 4, straight-alpha 0xAARRGGBB).
pub const POST_ICON: u64 = 1 << 63;

const POST_HDR: usize = 4 + 8 + 1 + 4;

/// Append `p` to `out` when it fits in `cap` bytes total; `false` when it does not (nothing appended).
pub fn post_put(out: &mut Vec<u8>, cap: usize, p: &Post) -> bool {
    let parts = [p.app, p.title, p.line, p.label];
    let n = POST_HDR + parts.iter().map(|s| s.len().min(255)).sum::<usize>();
    if out.len() + n > cap {
        return false;
    }
    out.extend_from_slice(&p.seq.to_le_bytes());
    out.extend_from_slice(&p.at.to_le_bytes());
    out.push(p.flags);
    parts.iter().for_each(|s| out.push(s.len().min(255) as u8));
    parts.iter().for_each(|s| out.extend_from_slice(&s[..s.len().min(255)]));
    true
}

/// The post at the head of `b` and what follows it.
pub fn post_take(b: &[u8]) -> Option<(Post<'_>, &[u8])> {
    let (seq, at, flags) = (u32_at(b, 0)?, u64::from_le_bytes(b.get(4..12)?.try_into().ok()?), *b.get(12)?);
    let mut o = POST_HDR;
    let mut part = |i: usize| {
        let n = *b.get(13 + i)? as usize;
        let s = b.get(o..o + n)?;
        o += n;
        Some(s)
    };
    let p = Post { seq, at, flags, app: part(0)?, title: part(1)?, line: part(2)?, label: part(3)? };
    Some((p, &b[o..]))
}

/// `DISPLAY_GET`'s record, facts only: the panel, the scale, the look and where the shell's own furniture stands. What is laid
/// out from them is [`crate::lay`]'s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Display {
    pub panel_w: u32,
    pub panel_h: u32,
    /// Device px per logical px, x 100.
    pub scale_x100: u32,
    /// The panel's pixels per inch, as text is set for it, and the UI text's line height, device px.
    pub ppi: u32,
    pub ui_line: u32,
    /// The first row under the bar, and the row the taskbar begins at (the panel's height without one).
    pub work_top: u32,
    pub work_bottom: u32,
    /// The left edge of the clock's open calendar; `u32::MAX` while it is closed.
    pub cal_x: u32,
    /// `LOOK_*` bits, accent index in bits 8..16, highlight index in 16..24.
    pub look: u32,
    /// Minutes since local midnight; `u32::MAX` while no clock is set.
    pub local_min: u32,
}
pub const LOOK_DARK: u32 = 1;
pub const LOOK_CONTRAST: u32 = 2;
pub const LOOK_SOFTY: u32 = 4;
pub const LOOK_H24: u32 = 8;
pub const DISPLAY_LEN: usize = 40;

impl Display {
    pub fn to_bytes(&self) -> [u8; DISPLAY_LEN] {
        let mut b = [0u8; DISPLAY_LEN];
        for (d, v) in b.chunks_exact_mut(4).zip(self.words()) {
            d.copy_from_slice(&v.to_le_bytes());
        }
        b
    }
    fn words(&self) -> [u32; 10] {
        [self.panel_w, self.panel_h, self.scale_x100, self.ppi, self.ui_line, self.work_top, self.work_bottom, self.cal_x, self.look, self.local_min]
    }
    pub fn parse(b: &[u8]) -> Option<Display> {
        let w = |i: usize| u32_at(b, i * 4);
        Some(Display {
            panel_w: w(0)?, panel_h: w(1)?, scale_x100: w(2)?, ppi: w(3)?, ui_line: w(4)?,
            work_top: w(5)?, work_bottom: w(6)?, cal_x: w(7)?, look: w(8)?, local_min: w(9)?,
        })
    }
    pub fn accent(&self) -> u8 {
        (self.look >> 8) as u8
    }
    pub fn highlight(&self) -> u8 {
        (self.look >> 16) as u8
    }
    pub fn has(&self, bit: u32) -> bool {
        self.look & bit != 0
    }
    /// Logical px to device px, rounded up (a size).
    pub fn px(&self, v: usize) -> usize {
        (v * self.scale_x100.max(100) as usize).div_ceil(100)
    }
}

/// `LEVEL`'s payload: which bezel, how many of its segments are lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Brightness(u8),
    Volume(u8),
    Muted,
    Play,
    Pause,
}
/// Segments in the bezel's level row.
pub const LEVELS: u8 = 16;

impl Level {
    pub fn to_bytes(self) -> [u8; 2] {
        match self {
            Level::Brightness(v) => [0, v.min(LEVELS)],
            Level::Volume(v) => [1, v.min(LEVELS)],
            Level::Muted => [2, 0],
            Level::Play => [3, 0],
            Level::Pause => [4, 0],
        }
    }
    pub fn parse(b: &[u8]) -> Option<Level> {
        let v = b.get(1).copied()?.min(LEVELS);
        Some(match b[0] {
            0 => Level::Brightness(v),
            1 => Level::Volume(v),
            2 => Level::Muted,
            3 => Level::Play,
            4 => Level::Pause,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posts_round_trip_and_stop_at_the_cap() {
        let a = Post { seq: 7, at: 1 << 40, flags: P_QUIET | P_ACT, app: b"quarry", title: b"Moved", line: b"3 items", label: b"Undo" };
        let b = Post { seq: 8, line: b"", label: b"", ..a };
        let mut out = Vec::new();
        assert!(post_put(&mut out, 4096, &a) && post_put(&mut out, 4096, &b));
        let n = out.len();
        assert!(!post_put(&mut out, n + 10, &a));
        assert_eq!(out.len(), n);
        let (x, rest) = post_take(&out).unwrap();
        assert_eq!(x, a);
        let (y, rest) = post_take(rest).unwrap();
        assert_eq!((y, rest.len()), (b, 0));
        for k in 0..n - 1 {
            // a cut record is refused, never read past its end
            let mut r = &out[..k];
            while let Some((_, t)) = post_take(r) {
                r = t;
            }
        }
    }

    #[test]
    fn events_display_and_levels_round_trip() {
        let e = event(4, 0x0102_0304, b"xy");
        assert_eq!(event_parse(&e), Some((4, 0x0102_0304, &b"xy"[..])));
        assert_eq!(event_parse(&e[..4]), None);
        let d = Display { panel_w: 2880, panel_h: 1800, scale_x100: 200, ppi: 220, ui_line: 32, work_top: 56, work_bottom: 1700, cal_x: 9, look: LOOK_DARK | 3 << 8 | 5 << 16, local_min: u32::MAX };
        assert_eq!(Display::parse(&d.to_bytes()), Some(d));
        assert_eq!((d.accent(), d.highlight(), d.px(3)), (3, 5, 6));
        assert_eq!(Display::parse(&d.to_bytes()[..39]), None);
        for l in [Level::Brightness(16), Level::Volume(0), Level::Muted, Level::Play, Level::Pause] {
            assert_eq!(Level::parse(&l.to_bytes()), Some(l));
        }
        assert_eq!(Level::parse(&[9, 0]), None);
    }
}
