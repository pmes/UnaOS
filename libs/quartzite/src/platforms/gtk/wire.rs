//! CHARTER: VUG-FACE-BUTTONS-GTK (LEDGER SR488) — the GTK image surface's non-primary pointer wire as pure fns: a gdk
//! button, scroll delta or zoom scale in, the `SMessage` the macOS surface (SR477) sends for the same gesture out. No gtk
//! types and only `bandy::` paths, so bandy's tests include this ONE file by `#[path]` (quartzite's gtk feature needs the
//! gtk4 dev headers the build seat lacks).

use bandy::SMessage;

/// The point (x, y) in surface pixels lies on a frame of `frame` (width, height); false with no frame. The macOS
/// `surface_point` rule.
fn on_frame(x: f64, y: f64, frame: (u32, u32)) -> bool {
    frame.0 > 0 && frame.1 > 0 && x >= 0.0 && x < frame.0 as f64 && y >= 0.0 && y < frame.1 as f64
}

/// A gdk button number as `BrowserAuxButton`'s `button` (AppKit's `buttonNumber`): gdk 3 (secondary) is
/// `bandy::BUTTON_RIGHT`, 2 is `bandy::BUTTON_MIDDLE`, 8 / 9 (back / forward) are 3 / 4 and on up; `None` for the
/// primary button (`BrowserButton`'s), for 0 and for 4-7 (the legacy scroll buttons GTK4 never delivers as presses).
pub fn aux_button(gdk: u32) -> Option<u8> {
    match gdk {
        2 => Some(bandy::BUTTON_MIDDLE),
        3 => Some(bandy::BUTTON_RIGHT),
        n if n >= 8 => Some((n - 5).min(u8::MAX as u32) as u8),
        _ => None,
    }
}

/// A press (`down`) or release of gdk button `gdk_button` at (x, y) as `BrowserAuxButton`: the press only on the
/// frame, the release anywhere while a frame exists (the macOS `aux_button` rule); `None` for a button `aux_button`
/// does not name. `mods` is bandy's `MOD_*` bits.
pub fn aux_wire(gdk_button: u32, down: bool, x: f64, y: f64, frame: (u32, u32), mods: u8, surface: u32) -> Option<SMessage> {
    let button = aux_button(gdk_button)?;
    let placed = if down { on_frame(x, y, frame) } else { frame.0 > 0 && frame.1 > 0 };
    placed.then_some(SMessage::BrowserAuxButton { button, down, x, y, mods, surface })
}

/// A GTK scroll delta as `BrowserScroll`: GTK's sign is already the wire's (+dy further down the document, +dx further
/// right) and both units scale by 3 as the macOS `scrollWheel:` does (a wheel notch is 1.0 in `ScrollUnit::Wheel`, a
/// touchpad delta is logical pixels ~ AppKit points). A wheel (`wheel`) turned with Shift and no horizontal delta
/// scrolls horizontally, as AppKit does for a mouse wheel. `None` when both deltas are 0.
pub fn scroll_wire(dx: f64, dy: f64, wheel: bool, mods: u8, surface: u32) -> Option<SMessage> {
    let (dx, dy) = turned(dx, dy, wheel, mods);
    (dx != 0.0 || dy != 0.0).then_some(SMessage::BrowserScroll(dx * 3.0, dy * 3.0, surface))
}

/// [`scroll_wire`]'s rule for a wheel turned with Shift.
fn turned(dx: f64, dy: f64, wheel: bool, mods: u8) -> (f64, f64) {
    if wheel && mods & bandy::MOD_SHIFT != 0 && dx == 0.0 { (dy, 0.0) } else { (dx, dy) }
}

/// WHEEL-NOTCH (LEDGER SR1837): the same turn of a wheel in notches, to be sent just before its [`scroll_wire`], which stays what it is.
/// `None` for a touchpad, and where there is no scroll.
pub fn notch_wire(dx: f64, dy: f64, wheel: bool, mods: u8, surface: u32) -> Option<SMessage> {
    let (dx, dy) = turned(dx, dy, wheel, mods);
    (wheel && (dx != 0.0 || dy != 0.0)).then_some(SMessage::SurfaceNotch { dx, dy, surface })
}

/// A GestureZoom `scale-changed` (`scale` absolute since the gesture began) as `BrowserPinch`'s incremental factor
/// `scale / *last` (the macOS `1 + magnification`), `*last` being 1.0 at the gesture's begin. `*last` advances on every
/// valid scale, also off the frame, so each increment is against GTK's current scale (the product of every
/// increment, sent or dropped off the frame, is GTK's scale); `None` (and `*last` kept) for
/// a scale that is not finite or not above 0, `None` for an increment of exactly 1 or a centre `at` off the frame.
pub fn pinch_wire(last: &mut f64, scale: f64, at: Option<(f64, f64)>, frame: (u32, u32), surface: u32) -> Option<SMessage> {
    if !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    let step = scale / *last;
    *last = scale;
    let (x, y) = at.filter(|&(x, y)| on_frame(x, y, frame))?;
    (step != 1.0).then_some(SMessage::BrowserPinch { scale: step, x, y, surface })
}

/// SURFACE-LEAVE (LEDGER SR1836): what a Surface says of how the person has it (`SurfaceState`): everything, when anything is not as it
/// was said last.
pub struct StateWire {
    url: String,
    said: Option<[bool; 3]>,
}

impl StateWire {
    pub fn new(url: &str) -> StateWire {
        StateWire { url: url.into(), said: None }
    }
    /// It can be seen, its window has the keyboard, the pointer is over it: the message, if that is news. The pointer is over nothing
    /// that cannot be seen, whatever the toolkit still believes.
    pub fn now(&mut self, shown: bool, focused: bool, pointer: bool) -> Option<SMessage> {
        let pointer = pointer && shown;
        let is = [shown, focused, pointer];
        (self.said.replace(is) != Some(is)).then(|| SMessage::SurfaceState { url: self.url.clone(), shown, focused, pointer })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfaceleave_the_whole_state_and_only_what_is_new() {
        let mut w = StateWire::new("one");
        let mut say = |s, f, p| w.now(s, f, p).map(|m| serde_json::to_string(&m).unwrap());
        let is = |s: bool, f: bool, p: bool| Some(format!(r#"{{"SurfaceState":{{"url":"one","shown":{s},"focused":{f},"pointer":{p}}}}}"#));
        assert_eq!(say(false, false, false), is(false, false, false), "the first, whatever it is");
        assert_eq!(say(false, false, false), None);
        assert_eq!(say(true, true, true), is(true, true, true));
        assert_eq!(say(true, true, false), is(true, true, false));
        assert_eq!(say(true, false, false), is(true, false, false));
        assert_eq!(say(true, false, true), is(true, false, true));
        assert_eq!(say(false, false, true), is(false, false, false), "the pointer is over nothing hidden");
        assert_eq!(say(false, false, false), None);
    }

    /// Of a wheel, whole or in parts, on the axis its scroll is on; of a touchpad never.
    #[test]
    fn wheelnotch_goes_with_its_scroll() {
        let json = |m: Option<SMessage>| m.map(|m| serde_json::to_string(&m).unwrap()).unwrap_or_default();
        for (dx, dy, wheel, mods, surface, notch, scroll) in [
            (0.0, 1.0, true, 0, 0, r#"{"SurfaceNotch":{"dx":0.0,"dy":1.0}}"#, r#"{"BrowserScroll":[0.0,3.0]}"#),
            (0.0, -0.125, true, 0, 2, r#"{"SurfaceNotch":{"dx":0.0,"dy":-0.125,"surface":2}}"#, r#"{"BrowserScroll":[0.0,-0.375,2]}"#),
            (0.0, 2.0, true, bandy::MOD_SHIFT, 0, r#"{"SurfaceNotch":{"dx":2.0,"dy":0.0}}"#, r#"{"BrowserScroll":[6.0,0.0]}"#),
            (0.0, 1.0, false, 0, 0, "", r#"{"BrowserScroll":[0.0,3.0]}"#),
            (0.0, 0.0, true, 0, 0, "", ""),
        ] {
            assert_eq!(json(notch_wire(dx, dy, wheel, mods, surface)), notch);
            assert_eq!(json(scroll_wire(dx, dy, wheel, mods, surface)), scroll);
        }
    }
}
