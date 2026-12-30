//! CHARTER: Kernel — kernel-by-ruling (R82's exception, 2026-12-15: the levels' word to the desktop program)
//!
//! S7 (BEZEL B405, MACPARITY row 26): the keys moved a level. The kernel owns the levels (the backlight register, the codec's
//! amp, the player) and reads the LIVE one here; which bezel it is and how long it stays is the program's
//! (`crates/user-elessar`). [`arm`] is atomics only (the key paths); [`service`] sends it on the desktop pass
//! (`brightkeys::service`), after the backlight's write.
//! Wire: `[bezel] level kind=<brightness|volume|mute|play|pause> level=<n>/16 src=<readback|amp|model|media> sent=<0|1>`.
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicU8, Ordering::{AcqRel, Acquire, Relaxed, Release}};
use notice_core::wire::{Level, LEVELS};

pub const K_NONE: u8 = 0;
pub const K_BRIGHT: u8 = 1;
pub const K_VOL: u8 = 2;
pub const K_MUTE: u8 = 3;
/// STRIACUT (SR10301): F8 reached the media program: the state it lands on.
const K_PLAY: u8 = 4;
const K_PAUSE: u8 = 5;
/// A key's level still counts as shown this long after it was sent (the program's bezel stays that long).
const LATELY_MS: u64 = 1500;

static ARMED: AtomicU8 = AtomicU8::new(K_NONE);
/// The last one sent: its kind, `Level`'s two bytes, and when.
static SENT: AtomicU8 = AtomicU8::new(K_NONE);
static SENT_LEVEL: AtomicU16 = AtomicU16::new(0);
static SENT_AT: AtomicU64 = AtomicU64::new(0);

pub fn arm(kind: u8) {
    ARMED.store(kind, Release);
}
/// The volume key's kind from the model it just wrote (mute wins).
pub fn arm_volume(muted: bool) {
    arm(if muted { K_MUTE } else { K_VOL });
}
/// The media program's transport key (`mediakeys::service`).
pub fn arm_transport(playing: bool) {
    arm(if playing { K_PLAY } else { K_PAUSE });
}
/// The kind owed to the program or just sent; `K_NONE` when neither.
pub fn pending() -> u8 {
    match ARMED.load(Acquire) {
        K_NONE if crate::arch::ms() < SENT_AT.load(Relaxed) + LATELY_MS => SENT.load(Acquire),
        k => k,
    }
}

/// The brightness segment for a register value: the slider's own scale (`pos_for_raw`), over 16.
pub fn bright_segments(raw: u32, max: u32) -> u8 {
    (crate::video::backlight::pos_for_raw(raw, max, LEVELS as usize) as u8).min(LEVELS)
}

/// The live level for `kind`: `(level, muted, src)`.
fn live(kind: u8) -> (u8, bool, &'static str) {
    if kind == K_BRIGHT {
        let max = crate::video::backlight::panel_range();
        return (bright_segments(crate::video::backlight::cur_raw(), max), false, "readback");
    }
    let (lv, m) = crate::video::status::volume();
    #[cfg(all(target_arch = "x86_64", feature = "hda"))]
    if let Some((alv, am, gain, steps)) = crate::drivers::hda::vol_readback() {
        // The amp holds the model's gain: the model's level is the one shown (a coarse amp maps several levels to one
        // gain). Otherwise the amp's own level: it is the truth.
        let agrees = gain as u32 == lv.min(16) as u32 * steps as u32 / 16;
        return (if agrees || steps == 0 { lv } else { alv }, am, "amp");
    }
    (lv, m, "model")
}

pub fn service() {
    let k = ARMED.swap(K_NONE, AcqRel);
    let (name, v, lv, src) = match k {
        K_NONE => return,
        K_PLAY => ("play", Level::Play, 0, "media"),
        K_PAUSE => ("pause", Level::Pause, 0, "media"),
        _ => {
            let (lv, muted, src) = live(k);
            match k {
                K_BRIGHT => ("brightness", Level::Brightness(lv), lv, src),
                _ if muted => ("mute", Level::Muted, lv, src),
                _ => ("volume", Level::Volume(lv), lv, src),
            }
        }
    };
    SENT.store(match v { Level::Muted => K_MUTE, Level::Volume(_) => K_VOL, _ => k }, Release);
    SENT_LEVEL.store(u16::from_le_bytes(v.to_bytes()), Relaxed);
    SENT_AT.store(crate::arch::ms().max(1), Relaxed);
    let sent = super::deskprog::event(una_abi::SHELL_EV_LEVEL, &v.to_bytes());
    serial_println!("[bezel] level kind={} level={}/{} src={} sent={}", name, lv, LEVELS, src, sent as u8);
}

/// Register `tests bezel` once (called from `brightkeys::service`, the desktop pass; R80: never run at boot).
pub fn ensure_registered() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, AcqRel) {
        crate::tests::register("bezel", fixture);
    }
}

/// `tests bezel`: a brightness key, a volume key and the mute key through the REAL key paths, each sent at the LIVE level
/// (register readback / amp readback); the key grid and the slider share one scale. Restores the register, the volume
/// and the mute. (That one bezel is up and goes in its time is `tests elessar`'s.)
fn fixture() {
    use crate::video::{backlight, brightkeys, keymap::Action, settings, status};
    let last = || Level::parse(&SENT_LEVEL.load(Relaxed).to_le_bytes());
    let (max, prev_raw, (l0, m0)) = (backlight::max_now(), backlight::cur_raw(), status::volume());
    let up = backlight::step_raw(prev_raw, max, true).is_some();
    brightkeys::key(if up { Action::BrightnessUp } else { Action::BrightnessDown });
    brightkeys::service();
    service();
    let rb = backlight::readback_now().unwrap_or(backlight::cur_raw());
    let b_ok = last() == Some(Level::Brightness(bright_segments(rb, max)));
    let slider = settings::slider_sync(rb);
    let _ = backlight::set_raw_via(prev_raw, "bezel-restore");
    let _ = settings::slider_sync(backlight::cur_raw());
    status::set_volume(l0.min(15), false);
    let _ = status::volkey_usage(0x45);
    service();
    let v_ok = last() == Some(Level::Volume(live(K_VOL).0)) && live(K_VOL).0 == status::volume().0;
    let _ = status::volkey_usage(0x43);
    service();
    let m_ok = last() == Some(Level::Muted) && live(K_MUTE).1 && status::volume().1;
    status::set_volume(l0, m0);
    let keys = (backlight::FLOOR..=backlight::STEPS).all(|l| {
        bright_segments(backlight::raw_for(l, max), max) == l
            && bright_segments(backlight::raw_for_pos(l as usize, LEVELS as usize, max), max) == l
    });
    let shared = keys && slider;
    let w = |b: bool| if b { "ok" } else { "bad" };
    serial_println!(
        ":: BEZEL: brightness={} volume={} mute={} scale={} -> {} :: keys={} slider_sync={}",
        w(b_ok), w(v_ok), w(m_ok), if shared { "shared" } else { "split" },
        if b_ok && v_ok && m_ok && shared { "PASS" } else { "FAIL" }, keys as u8, slider as u8
    );
}
