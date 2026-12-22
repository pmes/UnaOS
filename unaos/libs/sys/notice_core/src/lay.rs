//! Where things sit, in logical px (the painter scales them). A rect is `(x, y, w, h)`.

use crate::wire::{Display, LOOK_SOFTY};

pub type Rect = (usize, usize, usize, usize);

/// A card, the gap between cards, and its distance from the panel's right edge.
pub const CARD: (usize, usize) = (340, 64);
pub const GAP: usize = 8;
pub const EDGE: usize = 12;
pub const ICON: Rect = (12, 12, 40, 40);
pub const TITLE_AT: (usize, usize) = (62, 10);
pub const LINE_AT: (usize, usize) = (62, 34);
/// The card's button, and the hovered card's close disc (its square).
pub const BUTTON: Rect = (CARD.0 - 12 - 76, (CARD.1 - 24) / 2, 76, 24);
pub const CLOSE: Rect = (2, 2, 18, 18);

/// The Center, its head, its rows.
pub const CENTER: (usize, usize) = (360, 460);
pub const HEAD_H: usize = 36;
pub const GROUP_H: usize = 22;
pub const ITEM_H: usize = 40;
pub const CLEAR: Rect = (CENTER.0 - 12 - 64, (HEAD_H - 24) / 2, 64, 24);
/// An item's dismiss `x` and its age column.
pub const DX_W: usize = 16;
pub const DX_X: usize = CENTER.0 - 12 - DX_W;
pub const AGE_X: usize = DX_X - 44;

pub const BEZEL: usize = 200;
/// The bezel's lift from the panel's bottom.
pub const BEZEL_LIFT: usize = 96;

/// The bitmap cell the kernel's text sizes are counted from, and the UI text's CSS px per 26ths of it (`video/font.rs`).
pub const CELL_H: usize = 16;

/// The UI text's size, device px x 100: the size the person chose is told by its line, and set at the panel's ppi.
pub fn text_px_x100(d: &Display) -> usize {
    let s2 = (d.scale_x100 as usize / 50).max(1);
    d.ui_line as usize * 26 / (CELL_H * s2) * 100 * d.ppi.max(1) as usize / 96
}

/// The Center's top left, device px: under the bar at the right; with a taskbar, above it at the right, and beside the clock's
/// calendar while that is open and leaves the room.
pub fn center_at(d: &Display) -> (usize, usize) {
    let (w, h) = (d.px(CENTER.0), d.px(CENTER.1));
    let pw = d.panel_w as usize;
    if !d.has(LOOK_SOFTY) {
        return (pw.saturating_sub(w + d.px(8)), d.work_top as usize + d.px(4));
    }
    let gap = d.px(12);
    let x = match d.cal_x {
        c if c != u32::MAX && c as usize >= w + 2 * gap => c as usize - gap - w,
        _ => pw.saturating_sub(w + gap),
    };
    (x, (d.work_bottom as usize).saturating_sub(gap + h))
}

pub fn inside(x: usize, y: usize, r: Rect) -> bool {
    x >= r.0 && y >= r.1 && x < r.0 + r.2 && y < r.1 + r.3
}

/// What a press on a card means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardHit {
    Button,
    Body,
}
pub fn card_hit(x: usize, y: usize, has_button: bool) -> CardHit {
    if has_button && inside(x, y, BUTTON) { CardHit::Button } else { CardHit::Body }
}

/// The age an item shows: `now`, `<n>m`, then the post's own clock time (24 h `HH:MM`, 12 h `h:MM`, no meridiem), or `<n>h`
/// while no clock is set.
pub fn age(now: u64, at: u64, local_min: Option<u32>, h24: bool) -> alloc::string::String {
    use alloc::format;
    let sec = now.saturating_sub(at) / 1000;
    match (sec, local_min) {
        (0..60, _) => "now".into(),
        (60..3600, _) => format!("{}m", sec / 60),
        (_, None) => format!("{}h", sec / 3600),
        (_, Some(m)) => {
            let t = (m as i64 - (sec / 60) as i64).rem_euclid(1440);
            let (h, mi) = (t / 60, t % 60);
            if h24 { format!("{:02}:{:02}", h, mi) } else { format!("{}:{:02}", if h % 12 == 0 { 12 } else { h % 12 }, mi) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_center_stands_clear_of_the_furniture() {
        let una = Display { panel_w: 2880, panel_h: 1800, scale_x100: 200, ppi: 220, ui_line: 32, work_top: 56, work_bottom: 1800, cal_x: u32::MAX, look: 0, local_min: 0 };
        assert_eq!(center_at(&una), (2880 - 720 - 16, 64));
        let softy = Display { look: LOOK_SOFTY, work_bottom: 1704, ..una };
        assert_eq!(center_at(&softy), (2880 - 720 - 24, 1704 - 24 - 920));
        assert_eq!(center_at(&Display { cal_x: 2000, ..softy }).0, 2000 - 24 - 720);
        assert_eq!(center_at(&Display { cal_x: 760, ..softy }).0, 2880 - 720 - 24, "no room beside it");
        assert_eq!(center_at(&Display { panel_w: 640, panel_h: 480, work_bottom: 440, ..softy }), (0, 0));
        assert_eq!(text_px_x100(&una), 13 * 100 * 220 / 96);
        assert_eq!(text_px_x100(&Display { scale_x100: 0, ppi: 0, ..una }), 52 * 100 / 96);
    }

    #[test]
    fn ages_and_presses() {
        assert_eq!(age(59_000, 0, None, true), "now");
        assert_eq!(age(3_599_000, 0, Some(5), true), "59m");
        assert_eq!(age(7_200_000, 0, None, true), "2h");
        assert_eq!(age(7_200_000, 0, Some(60), true), "23:00");
        assert_eq!(age(3_600_000, 0, Some(13 * 60 + 5), false), "12:05");
        assert_eq!(card_hit(BUTTON.0, BUTTON.1, true), CardHit::Button);
        assert_eq!(card_hit(BUTTON.0, BUTTON.1, false), CardHit::Body);
        assert_eq!(card_hit(BUTTON.0 - 1, BUTTON.1, true), CardHit::Body);
    }
}
