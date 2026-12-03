// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! THE SCHEMA — every preference key UnaOS declares, as ONE table both rings link (PRINCIPIA2, SR32;
//! AUDIT B287: Settings on the kernel and Principia on the host must not drift).
//!
//! Each [`Key`] row names its namespace and dotted key, its [`Kind`] (type plus range / enum / length),
//! its [`Default`] (a value, a derived [`Rule`](crate::rules::Rule), or "the consumer computes it"), who
//! writes it ([`Writer`]) and who reads it. Three things are derived from this table and from nothing
//! else:
//!
//! - **clamping** — [`check`] is the ONE validator both rings run on a write: an out-of-range integer or
//!   float is CLAMPED into its range and answered with `clamped = true` (Flight 19's dark-panel rule,
//!   [`crate::display::clamp_brightness`], is the `system.display.brightness` row of it); a wrong type, a
//!   value outside an enum, an over-long or unprintable string is REFUSED ([`Refusal`]). A key the table
//!   does not declare passes unchanged — namespaces stay open to every app's own preferences;
//! - **defaults** — [`default_of`] / [`effective`] answer the declared default (or evaluate the rule);
//!   the STORE still never holds a default (Principia's rule: a file contains only choices a user made);
//! - **the document** — [`render_markdown`] writes `docs/dev/PREFS-SCHEMA.md`; the gate
//!   (`tests/schema_gate.rs`) fails when the committed document is not the generated one, and runs
//!   `tools/prefs-schema-check.py`, which fails when any key referenced in the tree is absent here.

use alloc::string::String;
use core::fmt::Write;

use crate::rules::{Rule, RuleEnv};
use crate::PrefValue;

/// A key's type and its admissible values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// An integer in `min..=max`; outside it, CLAMPED.
    Int { min: i64, max: i64 },
    /// A finite float in `min..=max`; outside it, CLAMPED; NaN is refused.
    Float { min: f64, max: f64 },
    Bool,
    /// A string of at most `max_len` bytes; `printable` = ASCII 0x20..=0x7e only.
    Str { max_len: usize, printable: bool },
    /// A string that must be one of these spellings.
    Enum(&'static [&'static str]),
}

impl Kind {
    /// The [`PrefValue::type_name`] a value of this kind carries.
    pub const fn type_name(&self) -> &'static str {
        match self {
            Kind::Int { .. } => "int",
            Kind::Float { .. } => "float",
            Kind::Bool => "bool",
            Kind::Str { .. } | Kind::Enum(_) => "string",
        }
    }
}

/// A key's default when it is unset in the store.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Default {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(&'static str),
    /// Derived from other preferences and the environment.
    Rule(Rule),
    /// No preference-level default: the consumer computes it (the text says how).
    Consumer(&'static str),
}

/// Who writes a key. Every key may also be written by [`Writer::Operator`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writer {
    /// The kernel Settings window (`video/settings.rs`, one key per change).
    Settings,
    /// The kernel dock's pin service pass (`video/dock.rs`).
    Dock,
    /// The kernel hot keys (F1/F2 brightness, F10–F12 volume), persisted by the settings pass.
    Keys,
    /// The kernel `wallpaper <path>|off` verb.
    WallpaperVerb,
    /// The operator: the kernel `pref set` verb, host `PrefSet`, a hand edit of the file.
    Operator,
    /// The kernel Quarry window (`video/quarry/dragdrop.rs`: a folder dropped on the sidebar's Favorites).
    Quarry,
    /// PREFSCAP (B454): ANY session program over the bus (ring-3 `PREF_SET`) — the schema's `ring 3`
    /// column ([`crate::cap::settable`]). A row without it is NOT settable from ring 3 (the default).
    Program,
}

impl Writer {
    pub const fn name(self) -> &'static str {
        match self {
            Writer::Settings => "settings",
            Writer::Dock => "dock",
            Writer::Keys => "keys",
            Writer::WallpaperVerb => "wallpaper-verb",
            Writer::Operator => "operator",
            Writer::Quarry => "quarry",
            Writer::Program => "program",
        }
    }
}

/// One declared preference.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub ns: &'static str,
    pub key: &'static str,
    pub kind: Kind,
    pub default: Default,
    /// The writers besides the operator (who may write every key).
    pub writers: &'static [Writer],
    /// Who reads it.
    pub reader: &'static str,
    pub doc: &'static str,
}

const OP: &[Writer] = &[];
/// `[A-Za-z0-9_]` env-var / model / region / path names are all printable ASCII.
const NAME: Kind = Kind::Str { max_len: 128, printable: true };

/// The local embedding model R81's rule looks for (`tools/una-models fetch all-MiniLM-L6-v2`; Vein's
/// `gneiss_pal::api::LOCAL_DEFAULT_EMBED_MODEL`).
pub const LOCAL_EMBED_MODEL: &str = "all-MiniLM-L6-v2";
/// The files that make a local model INSTALLED in `${XDG_CACHE_HOME:-$HOME/.cache}/unaos/models/<name>/`
/// (the `FILES` manifest of `tools/una-models`; `gneiss_pal::api::local::MODEL_FILES`).
pub const LOCAL_MODEL_FILES: [&str; 3] = ["model.onnx", "vocab.txt", "config.json"];
/// R81: Vein's default chat model per provider.
pub const CLAUDE_DEFAULT_MODEL: &str = "claude-opus-5-5";
pub const GEMINI_DEFAULT_MODEL: &str = "gemini-3.1-pro-preview";
/// CLAUDECODE (SR38): `default` = pass no `--model`, the Claude Code CLI's own (`gneiss_pal::api::CLAUDECODE_DEFAULT_MODEL`).
pub const CLAUDECODE_DEFAULT_MODEL: &str = "default";
pub const GEMINI_DEFAULT_KEY_ENV: &str = "GEMINI_API_KEY";

/// THE TABLE. Sorted by namespace, then key (the gate asserts it), so the document diffs stably.
pub static SCHEMA: &[Key] = &[
    // ── aether — the browser (AETHERCHROME, SR84; read by the GTK address bar, decided by `aether::chrome::omnibox`) ──
    Key {
        ns: "aether", key: "devtools.dock", kind: Kind::Enum(&["right", "bottom"]), default: Default::Str("right"),
        writers: OP, reader: "quartzite GTK devtools pane (`devtools_view::stored_dock`, stored by its dock button), sent to aether `chrome::DevtoolsChrome` as `BrowserDevtoolsDock`",
        doc: "The side the developer-tools pane docks on: beside the page (`right`) or under it (`bottom`) (AETHERDEVTOOLS, SR112).",
    },
    Key {
        ns: "aether", key: "recent", kind: Kind::Str { max_len: 8192, printable: false }, default: Default::Consumer("empty: nothing saved yet"),
        writers: OP, reader: "aether-shell Coordinator (`chrome::host::remember_saved` through quartzite `chrome_rows::stored_str` / `store_str`, after a Save As)",
        doc: "The last ten paths a Save As wrote, newest first, one per line, a repeat moved to the front (SAVERECENT, SR391).",
    },
    Key {
        ns: "aether", key: "save.folder", kind: Kind::Str { max_len: 1024, printable: false }, default: Default::Consumer("the panel's own: the platform's last folder or home"),
        writers: OP, reader: "aether-shell Coordinator (`chrome::host::save_folder` through quartzite `chrome_rows::stored_str`), sent as `SavePanel.folder` to the faces' save panels",
        doc: "The folder the last Save As chose: the next save panel opens there while it is still a directory (SAVERECENT, SR391).",
    },
    Key {
        ns: "aether", key: "search", kind: Kind::Str { max_len: 512, printable: true }, default: Default::Str("https://html.duckduckgo.com/html/?q=%s"),
        writers: OP, reader: "quartzite GTK url bar (`url_bar::search_template`), aether chrome omnibox",
        doc: "The address bar's search engine: a URL template whose `%s` (or `{searchTerms}`) becomes the urlencoded query when the typed text is not an address (AETHERCHROME).",
    },
    Key {
        ns: "aether", key: "tabs.layout", kind: Kind::Enum(&["top", "side"]), default: Default::Str("top"),
        writers: OP, reader: "quartzite GTK tab strip (`tab_strip::stored_layout`, at build and on change), aether `chrome::sidetabs::TabLayout`",
        doc: "Where the browser's tabs are drawn: the horizontal strip across the top (`top`) or the vertical side strip on the left (`side`, collapsible to an icon rail; for many tabs) (AETHERSIDETABS, SR140, R118).",
    },
    // ── comscan — the IO bridge's pump desk (VUGCOMSCANMACHINEDECLAREPREFS SR619; read once at serve_pump's start) ──
    Key {
        ns: "comscan", key: "machine", kind: Kind::Str { max_len: 256, printable: false },
        default: Default::Consumer("undeclared: the desk's machine at new"),
        writers: OP, reader: "comscan serve_pump (`handlers/comscan/src/pump.rs` machine_from_prefs, once at start)",
        doc: "The machine declared behind the pump desk's ports, as the declare's own text `<name> x=<mm> y=<mm> z=<mm>[ dialect=<d>]` (`comscan::pump::declare_request` parses it back; a name holding `=` or whitespace is refused at the declare); written by the desk on an accepted PumpDeclare (VUGCOMSCANMACHINEDECLAREPREFS, SR619).",
    },
    // ── stria — the editor (STRIARECENTFILES, SR884) ──
    Key {
        ns: "stria", key: "recent", kind: Kind::Str { max_len: 4096, printable: false }, default: Default::Consumer("empty: no document opened yet"),
        writers: OP, reader: "stria-view (`remember_recent` through quartzite `chrome_rows::stored_str` / `store_str`, at a window's open; the witness's `recent` token)",
        doc: "The last five EDL documents a Stria window opened, newest first, one absolute path per line, a repeat moved to the front (STRIARECENTFILES, SR884).",
    },
    // ── stria — the editor (STRIAKEYMAPSTORE, SR917) ──
    Key {
        ns: "stria", key: "keys", kind: Kind::Str { max_len: 2048, printable: false }, default: Default::Consumer("empty: the built-in KEYS table"),
        writers: OP, reader: "stria-view (`window_keys` through quartzite `chrome_rows::stored_str`, at a window's open; `--keys` wins; the witness never reads it), handed to `nle_face::Face::with_keys`",
        doc: "The editor's key overlay over its built-in table: `<key> <action>` entries split on a newline or `;` (`Space` names the space bar, an action is a VERBS word or a KEYS action, `none` unbinds); a refused map (an unknown action, a key named twice, no key showing the help) keeps the built-in table and says why on the message row (STRIAKEYMAPSTORE, SR917).",
    },
    // ── stria — the NLE editor's witness (STRIAWAVECACHEPREF SR9098; read once at start by stria-view) ──
    Key {
        ns: "stria", key: "waveform.peak_cache", kind: Kind::Bool, default: Default::Bool(false),
        writers: OP, reader: "stria-view (`vessels/stria-view/src/main.rs` peak_cache_pref, once at start)",
        doc: "Keep each reel's waveform peak table in a cache file (beside the media, else the per-user cache dir `$XDG_CACHE_HOME/unaos/stria/peaks`) so a reopen skips the audio decode; `--peak-cache` / `--no-peak-cache` override it for one run (STRIAWAVECACHEPREF, SR9098).",
    },
    // ── system — the kernel's namespace (kernel `src/prefs.rs` `mod key`; PREFS B300) ─────────────────
    // ── AETHERA11Y (SR119): the user's accessibility preferences — the web's `prefers-*` / `forced-colors` media
    //    features (css_core `media::set_user_preferences`), recorded by aether `a11y::prefs::A11yPrefs::from_prefs` ──
    Key {
        ns: "system", key: "accessibility.contrast", kind: Kind::Enum(&["no-preference", "more", "less"]), default: Default::Str("no-preference"),
        writers: OP, reader: "aether `a11y::prefs` (`A11yPrefs::from_prefs`), css_core `media` (`prefers-contrast`)",
        doc: "More or less contrast than the default: the `prefers-contrast` media feature pages read (`custom` when forced colors are on and this is unset), and a 3px focus ring at `more` (AETHERA11Y, SR119).",
    },
    // ── A11YPANE (rmbp-ledger B655): the glass's Accessibility pane (Settings > Accessibility; DESIGN-LANGUAGE §2.3
    //    High contrast, §2.6 Reduce motion, [S1] text enlarged to 200 %). The kernel applies them at the login's load
    //    and on PrefChanged (`video/settings.rs` `a11y_load`); the pane and any program may write them ──
    Key {
        ns: "system", key: "accessibility.cursor_size", kind: Kind::Float { min: 1.0, max: 4.0 }, default: Default::Float(1.0),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel cursor (`video/cursor.rs` `block_scale` through `settings::cursor_blocks`), Settings > Accessibility",
        doc: "The pointer's size as a multiple of its 1:1 size: the sprite's block scale is multiplied by it (halves on the slider), capped at the sprite's box (`ui::SCALE_MAX`, x4 at 1:1, x2 at 2:1) (A11YPANE, B655).",
    },
    Key {
        ns: "system", key: "accessibility.cvd", kind: Kind::Enum(&["none", "protan", "deutan", "tritan", "grayscale"]), default: Default::Str("none"),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel scanout writers (`video/a11yfilter.rs` through `blitter::a11yfilter::set`: the window present, the strips, the erase fill, the cursor sprite, `Screen::flush`), Settings > Accessibility",
        doc: "A colour-vision filter over the whole glass: the Machado 2009 severity-1.0 protanopia, deuteranopia or tritanopia matrix, or Rec. 709 grayscale, applied by every writer to the scanout at its copy, never to a source (A11YFILTERS, B705).",
    },
    Key {
        ns: "system", key: "accessibility.forced_colors", kind: Kind::Bool, default: Default::Bool(false),
        writers: OP, reader: "aether `a11y::prefs` (`A11yPrefs::from_prefs`), css_core `media` (`forced-colors`)",
        doc: "A user palette replaces page colours: the `forced-colors: active` media feature, and a 3px focus ring (AETHERA11Y, SR119).",
    },
    Key {
        ns: "system", key: "accessibility.increase_contrast", kind: Kind::Bool, default: Default::Bool(false),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel theme (`video/theme.rs` `tok`: `palette_core::contrast`'s token set in place of the standard pairs), Settings > Accessibility (`settings::increase_contrast`)",
        doc: "High contrast on the glass (DESIGN-LANGUAGE §2.3): the secondary ink reads as the primary and every hairline as the control line (A11YPANE, B655). The web's own switch is `accessibility.contrast`.",
    },
    Key {
        ns: "system", key: "accessibility.invert", kind: Kind::Bool, default: Default::Bool(false),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel scanout writers (`video/a11yfilter.rs` through `blitter::a11yfilter::set`), Settings > Accessibility",
        doc: "Invert every colour on the glass (255 minus each channel, after the colour filter), applied by every writer to the scanout at its copy (A11YFILTERS, B705).",
    },
    Key {
        ns: "system", key: "accessibility.reduce_motion", kind: Kind::Bool, default: Default::Bool(false),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel glass (`video/motion.rs` `reduced()` through `settings::reduce_motion`: every glide a one-frame cut), Settings > Accessibility; aether `a11y::prefs` (`A11yPrefs::from_prefs`), css_core `media` (`prefers-reduced-motion`)",
        doc: "Minimise non-essential motion: the glass's slides (the Settings pill, toggle knobs, segmented thumbs) become one-frame cuts (DESIGN-LANGUAGE §2.6, A11YPANE B655), and the `prefers-reduced-motion: reduce` media feature pages read (AETHERA11Y, SR119).",
    }, Key { ns: "system", key: "accessibility.reduce_transparency", kind: Kind::Bool, default: Default::Bool(false), writers: &[Writer::Settings], reader: "kernel login and lock backdrop (`video/crystal.rs` `Look::login` through `crystal::login_reduce`, latched by `settings::a11y_load`)", doc: "Reduce transparency (DESIGN-LANGUAGE §2.4): the login and lock backdrop is the plain scrim, black at 100 %, no VEIL sample (VEIL-REDUCE-ROW, B1128)." },
    Key {
        ns: "system", key: "accessibility.shimmer", kind: Kind::Bool, default: Default::Bool(true),
        writers: &[Writer::Settings], reader: "kernel desktop STARFIELD shimmer (`video/desktop.rs` `shimmer_live` and `shimmer_idle` through `settings::shimmer_on`, beside `settings::reduce_motion`), Settings > Accessibility",
        doc: "The desktop starfield's shimmer, its glints re-tinted about thirty times a second: off holds the stars still at both seats, the composite pass's and the idle tick's; Reduce motion holds them too, whatever this says (SHIMMERPREF, B1108).",
    },
    Key {
        ns: "system", key: "accessibility.show_performance", kind: Kind::Bool, default: Default::Bool(false),
        writers: &[Writer::Settings], reader: "kernel compositor (`video/perfhud.rs`: the overlay pass in `wm::composite_pass_half`), Settings > Accessibility (`settings::a11y_load`); Win+F12 toggles it and the Settings service pass writes it back",
        doc: "The performance overlay in the top-right of the desktop: frame time p50/p99, missed vblanks per minute, input-to-photon p99, heap used/limit, windows, processes, the render and service cores' load and the last OVER boot step, refreshed twice a second (PERFHUD, B710).",
    },
    Key {
        ns: "system", key: "accessibility.text_size", kind: Kind::Enum(&["default", "large", "larger", "largest"]), default: Default::Str("default"),
        writers: &[Writer::Settings, Writer::Program], reader: "Settings > Accessibility (`settings::a11y_load`), applied by writing `system.display.font_size` (13 / 16 / 20 / 26 CSS px), which `video::text` sizes its faces from (CSS px x the panel's ppi / 96)",
        doc: "Larger UI text in four steps: `default` (13 px, the body size), `large` (x1.25), `larger` (x1.5), `largest` (x2, the HIG's 200 %). A step is applied on change by writing `display.font_size`; the store carries both (A11YPANE, B655).",
    },
    // ── ZOOM (rmbp-ledger B713): the screen magnifier (research C §10; BP-bar-22). The kernel applies them at the login's
    //    load and on PrefChanged (`video/settings.rs` `a11y_load` -> `video/zoom.rs` `set`); Win+= / Win+- / Win+0 write
    //    the factor through the settings pass ──
    Key {
        ns: "system", key: "accessibility.zoom", kind: Kind::Int { min: 0, max: 4 }, default: Default::Int(0),
        writers: &[Writer::Settings, Writer::Keys, Writer::Program], reader: "kernel lens (`video/zoom.rs`: the panel composed in RAM, presented magnified), Settings > Accessibility (`settings::a11y_load`)",
        doc: "The screen magnifier's factor: 0 = off, 2, 3 or 4 (1 reads as off). The whole glass shows a 1/z window of the desktop scaled by z, nearest while the pointer moves, bilinear once it settles; Win+= steps in, Win+- out, Win+0 clears (ZOOM, B713).",
    },
    Key {
        ns: "system", key: "accessibility.zoom_follow", kind: Kind::Enum(&["pointer", "focus"]), default: Default::Str("pointer"),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel lens (`video/zoom.rs` `centre`), Settings > Accessibility",
        doc: "What the magnified window is centred on: the pointer, or the focused window's rect (the row the accessibility tree flags FOCUSED), clamped at the panel's edges (ZOOM, B713).",
    },
    Key {
        ns: "system", key: "appearance.accent", kind: Kind::Enum(&crate::appearance::ACCENTS), default: Default::Str("crispy"),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel theme (`video/theme.rs`), Settings > Appearance",
        doc: "The accent colour on the default button, the selection, the focused control's ring, the slider knob and the menu highlight (APPEARANCE B408; eight names, ours).",
    },
    Key {
        ns: "system", key: "appearance.highlight", kind: Kind::Enum(&crate::appearance::HIGHLIGHTS), default: Default::Str("accent"),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel theme (`video/theme.rs`), Settings > Appearance",
        doc: "The text-selection colour: `accent` follows the accent, or one of the eight accent names (APPEARANCE B408).",
    },
    Key {
        ns: "system", key: "appearance.mode", kind: Kind::Enum(&crate::appearance::MODES), default: Default::Str("light"),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel theme (`video/theme.rs`), Settings > Appearance",
        doc: "Light or Dark appearance; `auto` is dark 19:00-07:00 by the local clock (the RTC until NETCLOCK gives a real time) (APPEARANCE B408).",
    },
    Key {
        ns: "system", key: "audio.amp_holdoff_ms", kind: Kind::Int { min: 0, max: 600_000 },
        default: Default::Consumer("`hda_amp::AMP_HOLDOFF_MS`, 5000 ms"),
        writers: OP, reader: "kernel HDA amp (`drivers/hda_amp.rs`)",
        doc: "Milliseconds of silence before the speaker amp powers down (PREFSKERNEL: declared from the kernel scan).",
    },
    Key {
        ns: "system", key: "audio.mute", kind: Kind::Bool, default: Default::Bool(false),
        writers: &[Writer::Settings, Writer::Keys, Writer::Program], reader: "kernel settings (audio)",
        doc: "Output muted.",
    },
    Key {
        ns: "system", key: "audio.output", kind: Kind::Enum(&["hda", "usb"]), default: Default::Str("hda"),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel audio sink seam (`audio/mod.rs`), Settings > General (Sound)",
        doc: "Where the kernel's sound goes: the internal HDA codec or the USB audio device (UAC1 B706); USB holds only while one is streaming.",
    },
    Key {
        ns: "system", key: "audio.volume", kind: Kind::Int { min: 0, max: 16 }, default: Default::Int(12),
        writers: &[Writer::Settings, Writer::Keys, Writer::Program], reader: "kernel settings (audio)",
        doc: "Output level in sixteenths.",
    },
    Key {
        ns: "system", key: "display.brightness",
        kind: Kind::Int { min: crate::display::BRIGHTNESS_MIN, max: crate::display::BRIGHTNESS_MAX },
        default: Default::Int(crate::display::BRIGHTNESS_DEFAULT),
        writers: &[Writer::Settings, Writer::Keys, Writer::Program], reader: "kernel settings, backlight",
        doc: "Panel level in sixteenths; never 0 (BRIGHTFLOOR: the backlight's OFF belongs to the idle blank).",
    },
    Key {
        ns: "system", key: "display.font", kind: Kind::Enum(&["sans", "serif", "mono"]), default: Default::Str("sans"),
        writers: &[Writer::Program], reader: "kernel `video::text` (KERNELFONT)",
        doc: "The UI typeface family for captions, menus and running text: sans = Inter, mono = JetBrains Mono, serif = the Serif role, which no vendored face fills yet: Settings does not offer it (font_core::ui::ui_families_offered) and a stored serif draws Inter (KERNELFONT B359, AETHERFACES SR10252 / AETHERFACES2 SR10255: font_core::ui::FACES; the console grid is always mono).",
    },
    Key {
        ns: "system", key: "display.font_size", kind: Kind::Int { min: 9, max: 32 }, default: Default::Int(13),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel `video::text` (KERNELFONT)",
        doc: "UI text size in CSS px; device px = size x the panel's ppi (EDID) / 96, capped by the 16 px text cell; captions keep the bar-derived size.",
    }, Key { ns: "system", key: "display.icc", kind: Kind::Str { max_len: 255, printable: true }, default: Default::Str(""), writers: OP, reader: "kernel `video::colour::latch` (DISPLAYICCFILE)", doc: "The absolute path of an installed display profile (ICC matrix/TRC) that wins over the EDID at the display transform's latch; empty = the EDID's own (DISPLAYICCFILE B972). No Settings row until DISPLAY-ICC-FACE: the operator writes it (`pref set system.display.icc <path>`)." }, // GATEREDS (rmbp-ledger B1096): the DISPLAYICCFILE key (B972) declared, OUT of prefs::key::ALL until DISPLAY-ICC-FACE gives it a Settings row; operator-written only. LINE-NEUTRAL append, code first
    Key {
        ns: "system", key: "display.idle_min", kind: Kind::Int { min: 0, max: 1440 },
        default: Default::Int(crate::display::IDLE_MIN_DEFAULT),
        writers: &[Writer::Settings], reader: "kernel settings (DIMIDLE)",
        doc: "Minutes before the idle blank; 0 = never.",
    },
    Key {
        ns: "system", key: "display.mode", kind: Kind::Str { max_len: 16, printable: true },
        default: Default::Consumer("the panel's own density scale (UIMETRICS)"),
        writers: &[Writer::Settings], reader: "kernel settings (Display > Resolution), `video::dpi`",
        doc: "The looks-like size `WxH` of the chosen mode: the panel's native mode at a UI scale (`prefs_core::modes`); unset = the panel's default scale.",
    },
    Key {
        ns: "system", key: "display.wallpaper", kind: Kind::Str { max_len: 120, printable: true },
        default: Default::Str(""),
        writers: &[Writer::Settings, Writer::WallpaperVerb], reader: "kernel settings, wallpaper",
        doc: "Wallpaper image path; empty = off.",
    },
    Key {
        ns: "system", key: "dock.autohide", kind: Kind::Bool, default: Default::Bool(false),
        writers: &[Writer::Settings, Writer::Dock, Writer::Program], reader: "kernel dock",
        doc: "Hide the dock until the pointer reaches its edge (DOCK2). Edited in Settings > General > Auto-hide dock.",
    },
    Key {
        ns: "system", key: "dock.pins", kind: Kind::Str { max_len: 256, printable: true },
        default: Default::Consumer("every pin the build carries (lumen, aether, midden, una, stria each only on its own build)"),
        writers: &[Writer::Dock], reader: "kernel dock",
        doc: "Comma-joined pinned app names (console, shell, quarry, activity, settings, editor, lumen, aether, midden, una, stria); TOML arrays are outside the subset.",
    },
    Key {
        ns: "system", key: "dock.position", kind: Kind::Enum(&["bottom", "left", "right"]), default: Default::Str("bottom"),
        writers: &[Writer::Settings, Writer::Dock, Writer::Program], reader: "kernel dock",
        doc: "The panel edge the dock sits on (DOCK2, MACPARITY row 25). Edited in Settings > General > Dock.",
    },
    // ── TZLOCALE (rmbp-ledger B701, BP-bar-17): the ONE locale authority — how a civil second is printed ─────────
    Key {
        ns: "system", key: "keyboard.compose", kind: Kind::Bool, default: Default::Bool(false),
        writers: &[Writer::Settings], reader: "kernel KEYMAPS (`input/layouts.rs`), Settings > Keyboard",
        doc: "A tap of Right Alt (down and up alone) is the Compose key: the next two characters compose (s s = ß, = e = €, \" u = ü); Right Alt held with a key stays AltGr (KEYMAPS B704).",
    },
    Key {
        ns: "system", key: "keyboard.layout", kind: Kind::Enum(&["us", "gb", "de", "fr", "es", "it", "se", "ch"]), default: Default::Str("us"),
        writers: &[Writer::Settings], reader: "kernel KEYMAPS (`input/layouts.rs`), Settings > Keyboard",
        doc: "The keyboard layout keys type on: U.S., British, German, French, Spanish, Italian, Swedish / Finnish, Swiss German, with their dead keys and AltGr characters (KEYMAPS B704).",
    },
    Key {
        ns: "system", key: "locale.first_day", kind: Kind::Enum(&["mon", "sun", "sat"]), default: Default::Str("mon"),
        writers: &[Writer::Settings], reader: "kernel `clock::locale`",
        doc: "The week's first day (calendars). Edited in Settings > Date & Time.",
    },
    Key {
        ns: "system", key: "locale.region", kind: Kind::Enum(&["ymd-24", "ymd-12", "dmy-24", "dmy-12", "mdy-24", "mdy-12"]), default: Default::Str("ymd-24"),
        writers: &[Writer::Settings], reader: "kernel `clock::locale`",
        doc: "The date order (`ymd` YYYY-MM-DD, `dmy` DD/MM/YYYY, `mdy` MM/DD/YYYY) and the hour cycle (24 or 12) every civil print uses. Edited in Settings > Date & Time.",
    },
    Key {
        ns: "system", key: "locale.tz", kind: Kind::Str { max_len: 40, printable: true }, default: Default::Str("UTC"),
        writers: &[Writer::Settings], reader: "kernel `clock::locale` (the zone table `clock/tz.rs`)",
        doc: "The time zone, an IANA name from the kernel's compiled table (fixed DST rules); the civil anchor stays UTC and the zone is applied when a second is printed. An unknown name reads as UTC. Edited in Settings > Date & Time.",
    },
    Key { ns: "system", key: "lock.after_idle_min", kind: Kind::Int { min: 0, max: 1440 }, default: Default::Int(10), writers: &[Writer::Settings], reader: "kernel AUTOLOCK (`video/lock.rs`), Settings > Security", doc: "Minutes with no key or pointer event before the session locks (the window table veiled, the login screen's password field opens it, nothing closed); 0 = never (AUTOLOCK B712)." }, Key { ns: "system", key: "lock.on_lid", kind: Kind::Bool, default: Default::Bool(true), writers: &[Writer::Settings], reader: "kernel AUTOLOCK (`video/lock.rs`), Settings > Security", doc: "Lock the session when the lid closes, before the sleep state (AUTOLOCK B712)." }, Key { ns: "system", key: "lock.on_sleep", kind: Kind::Bool, default: Default::Bool(true), writers: &[Writer::Settings], reader: "kernel AUTOLOCK (`video/lock.rs`), Settings > Security", doc: "Lock the session before any other sleep entry (the lid has its own key) (AUTOLOCK B712)." }, // AUTOLOCK (B712): three rows on one line, so no row below moves
    Key {
        ns: "system", key: "login.items", kind: Kind::Str { max_len: crate::login::VALUE_MAX, printable: true },
        default: Default::Str(""),
        writers: &[Writer::Settings, Writer::Dock], reader: "kernel login items (`video/loginitems.rs`)",
        doc: "Comma-joined program names launched after the desktop is built at login, in order; empty = nothing opens itself (R88, R91). Edited in Settings > Login Items and the dock tile menu's Open at Login.",
    },
    Key {
        ns: "system", key: "look", kind: Kind::Enum(&crate::appearance::LOOKS), default: Default::Str("una"),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel `video::look` (SOFTY)",
        doc: "The desktop's look: `una` (menu bar, dock, UnaOS chrome) or `softy` (a bottom taskbar with a Start menu, window controls at the right), applied live on PrefChanged (SOFTY B629).",
    },
    Key {
        ns: "system", key: "notify.dnd", kind: Kind::Bool, default: Default::Bool(false),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel NOTIFY (`video/notify.rs`)",
        doc: "Do Not Disturb: notifications collect silently in the Notification Center (the bell counts them, no card shows, no sound) (NOTIFY, MACPARITY row 24). Edited in Settings > Notifications; stored in settings/notify (NOTIFYPANE B435).",
    },
    Key {
        ns: "system", key: "notify.dnd_from", kind: Kind::Int { min: 0, max: 23 }, default: Default::Int(0),
        writers: &[Writer::Settings], reader: "kernel NOTIFYPANE (`video/notifypane.rs`)",
        doc: "Do Not Disturb's schedule: the local hour it starts (0..23); equal to `notify.dnd_until` = no schedule (NOTIFYPANE B435).",
    },
    Key {
        ns: "system", key: "notify.dnd_until", kind: Kind::Int { min: 0, max: 23 }, default: Default::Int(0),
        writers: &[Writer::Settings], reader: "kernel NOTIFYPANE (`video/notifypane.rs`)",
        doc: "Do Not Disturb's schedule: the local hour it ends (0..23, wrapping midnight); equal to `notify.dnd_from` = no schedule (NOTIFYPANE B435).",
    },
    Key {
        ns: "system", key: "pointer.speed", kind: Kind::Int { min: 0, max: 2 }, default: Default::Int(1),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel settings (pointer)",
        doc: "0 slow, 1 normal, 2 fast. Legacy (R75): read only while `system.trackpad.speed` is unset (TRACKPADPANE).",
    },
    Key {
        ns: "system", key: "power.lowbat_shutdown_pct", kind: Kind::Int { min: 0, max: 100 },
        default: Default::Consumer("the `UNAOS_LOWBAT_SHUTDOWN` build knob, 0 (off) when unset"),
        writers: &[Writer::Settings], reader: "kernel POWERMENU, Settings > Display (Low battery shutdown, `settings::lowbat_step`)",
        doc: "Battery percent at which the machine shuts down; 0 = off.",
    },
    Key {
        ns: "system", key: "privacy.remember", kind: Kind::Bool, default: Default::Bool(true),
        writers: &[Writer::Settings], reader: "kernel `prefs::decide` (REASK), Settings > Privacy",
        doc: "Keep the answer the user gives to an ask (`system.decisions.*`, see Decisions below) so it is not asked again; off = a new answer is not kept and the ask asks every time (REASK B681, R130 law 2).",
    },
    Key {
        ns: "system", key: "quarry.favorites", kind: Kind::Str { max_len: 512, printable: true },
        default: Default::Consumer("none — the sidebar's six built-in favorites only"),
        writers: &[Writer::Quarry], reader: "kernel Quarry sidebar (`video/quarry/sidebar.rs`)",
        doc: "Comma-joined absolute folder paths the user dragged onto Quarry's sidebar Favorites, in order, after the six built in (DRAGDROP, MACPARITY row 18).",
    },
    Key {
        ns: "system", key: "settings.tab", kind: Kind::Int { min: 0, max: 15 }, default: Default::Int(0),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel settings",
        doc: "The Settings window's open tab (General, Users, Display, About, Login Items, Appearance, Trackpad, File Types, Notifications, Accessibility, Privacy, Date & Time, Keyboard, Storage, Security, Hardware).",
    },
    // ── TRACKPADPANE (B412, MACPARITY row 16): the Trackpad pane; the rules are `crate::trackpad` ──────────────
    Key {
        ns: "system", key: "trackpad.natural_scroll", kind: Kind::Bool, default: Default::Bool(true),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel trackpad gesture stage (`drivers/ehci/tpgest.rs`)",
        doc: "Two-finger scrolling moves the content with the fingers (on) or the other way (off). Edited in Settings > Trackpad.",
    },
    Key {
        ns: "system", key: "trackpad.secondary_click", kind: Kind::Enum(&["two-finger", "off"]), default: Default::Str("two-finger"),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel trackpad gesture stage (`drivers/ehci/tpgest.rs`)",
        doc: "A click (or, with tap to click, a tap) made with two fingers down is a secondary click. Edited in Settings > Trackpad.",
    },
    Key {
        ns: "system", key: "trackpad.speed", kind: Kind::Int { min: 1, max: 10 }, default: Default::Int(5),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel trackpad gesture stage (`drivers/ehci/tpgest.rs`)",
        doc: "Tracking speed: one gain on the TPSPEED curve (5 = the curve as flown, x0.25 at 1 .. x2.5 at 10); the curve's shape never changes. Unset, a stored `system.pointer.speed` maps to 4/5/7. Edited in Settings > Trackpad.",
    },
    Key {
        ns: "system", key: "trackpad.tap_to_click", kind: Kind::Bool, default: Default::Bool(false),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel trackpad gesture stage (`drivers/ehci/tpgest.rs`)",
        doc: "A short touch with no travel and no press is a click. Edited in Settings > Trackpad.",
    },
    Key {
        ns: "system", key: "trackpad.three_finger_drag", kind: Kind::Bool, default: Default::Bool(false),
        writers: &[Writer::Settings, Writer::Program], reader: "kernel trackpad gesture stage (`drivers/ehci/tpgest.rs`)",
        doc: "Three fingers down hold the primary button and move the pointer (a drag without a press). Edited in Settings > Trackpad.",
    },
    // ── tabula — the Text handler (SYNTAXCORE SR89, R104/R105) ─────────────────────────────────────────
    Key {
        ns: "tabula", key: "highlight", kind: Kind::Enum(&["core", "sourceview"]), default: Default::Str("core"),
        writers: OP, reader: "tabula HighlightPrefs (`handlers/tabula/src/highlight.rs`)",
        doc: "Who paints the editor's syntax colours: `core` = UnaOS's own syntax core (`syntax_core`) through text tags, `sourceview` = GtkSourceView's language definitions, the other-OS face kept beside it (R104, R105).",
    },
    // ── vein — the conversation handler's provider slot (VEINPROV B303, EMBED B317, R81) ───────────────
    Key {
        ns: "vein", key: "claude.api_key_env", kind: NAME, default: Default::Str("ANTHROPIC_API_KEY"),
        writers: OP, reader: "gneiss_pal ProviderConfig",
        doc: "NAME of the environment variable holding the Claude key (the key is never a preference).",
    },
    Key {
        ns: "vein", key: "claude.fallbacks", kind: Kind::Bool, default: Default::Bool(true),
        writers: OP, reader: "gneiss_pal ProviderConfig",
        doc: "Let the Claude client fall back to the next model on overload.",
    },
    Key {
        ns: "vein", key: "claudecode.bin", kind: Kind::Str { max_len: 4096, printable: true },
        default: Default::Str("claude"),
        writers: OP, reader: "gneiss_pal ProviderConfig",
        doc: "The Claude Code CLI binary for provider claudecode: a path, or a name looked up on PATH (CLAUDECODE, SR38).",
    },
    Key {
        ns: "vein", key: "embed.dims", kind: Kind::Int { min: 1, max: 65536 },
        default: Default::Consumer("the embedding model's known width"),
        writers: OP, reader: "gneiss_pal EmbedConfig",
        doc: "Embedding vector width.",
    },
    Key {
        ns: "vein", key: "embed.model", kind: NAME,
        default: Default::Consumer("`gemini.embed_model` for gemini, `all-MiniLM-L6-v2` for local"),
        writers: OP, reader: "gneiss_pal EmbedConfig",
        doc: "The embedding model.",
    },
    Key {
        ns: "vein", key: "embed.provider", kind: Kind::Enum(&["gemini", "local", "off"]),
        default: Default::Rule(Rule::Embedder),
        writers: OP, reader: "gneiss_pal EmbedConfig",
        doc: "The embedder, its own setting independent of the chat provider (R81); off = recall disabled, said in-chat.",
    },
    Key {
        ns: "vein", key: "embed.reembed_batch", kind: Kind::Int { min: 1, max: 100_000 }, default: Default::Int(16),
        writers: OP, reader: "vein reembed",
        doc: "Memories per re-embed pass.",
    },
    Key {
        ns: "vein", key: "endpoint", kind: Kind::Str { max_len: 160, printable: true },
        default: Default::Str("https://api.anthropic.com/v1/messages"),
        writers: OP, reader: "vein_ring3 prefs (LUMEN.ELF); kernel tests lumen",
        doc: "Where Vein's ring-3 client POSTs: an https:// URL (the key goes only over a verified TLS connection, VEINTLS) or an http:// relay that holds the key itself (never sent the key).",
    },
    Key {
        ns: "vein", key: "gemini.api_key_env", kind: NAME, default: Default::Str(GEMINI_DEFAULT_KEY_ENV),
        writers: OP, reader: "gneiss_pal ProviderConfig, EmbedConfig",
        doc: "NAME of the environment variable holding the Gemini key.",
    },
    Key {
        ns: "vein", key: "gemini.auth", kind: Kind::Enum(&["gcloud", "api_key", "apikey", "key", "adc", "gcloud_adc"]),
        default: Default::Str("gcloud"),
        writers: OP, reader: "gneiss_pal ProviderConfig, EmbedConfig",
        doc: "Gemini authentication: gcloud ADC or an API key from `gemini.api_key_env`.",
    },
    Key {
        ns: "vein", key: "gemini.embed_model", kind: NAME, default: Default::Str("text-embedding-004"),
        writers: OP, reader: "gneiss_pal ProviderConfig, EmbedConfig",
        doc: "Gemini's embedding model.",
    },
    Key {
        ns: "vein", key: "gemini.embed_region", kind: NAME, default: Default::Str("us-central1"),
        writers: OP, reader: "gneiss_pal ProviderConfig, EmbedConfig",
        doc: "Vertex region for embeddings.",
    },
    Key {
        ns: "vein", key: "gemini.key_file", kind: Kind::Str { max_len: 40, printable: true },
        default: Default::Consumer("unset: Gemini has no key on the image; the Echo provider answers"),
        writers: OP, reader: "vein_ring3 key (LUMEN.ELF, a Gemini conversation)",
        doc: "LUMEN2 (SR121): absolute path of the Gemini API key file on the UnaFS volume, the Gemini twin of `key_file` (same bound and FAT refusal).",
    },
    Key {
        ns: "vein", key: "gemini.project", kind: NAME,
        default: Default::Consumer("none: gcloud auth refuses without one"),
        writers: OP, reader: "gneiss_pal ProviderConfig, EmbedConfig",
        doc: "Google Cloud project for Vertex.",
    },
    Key {
        ns: "vein", key: "gemini.region", kind: NAME, default: Default::Str("global"),
        writers: OP, reader: "gneiss_pal ProviderConfig",
        doc: "Vertex region for chat.",
    },
    Key {
        ns: "vein", key: "key_file", kind: Kind::Str { max_len: 40, printable: true },
        default: Default::Consumer("unset: no key, the Echo provider answers"),
        writers: OP, reader: "vein_ring3 key (LUMEN.ELF); kernel tests lumen",
        doc: "Absolute path of the API key file on the UnaFS volume (read only when it stats with an inode id; refused on FAT). At most 40 bytes: ring 3's SYS_OPEN name bound.",
    },
    Key {
        ns: "vein", key: "max_tokens", kind: Kind::Int { min: 1, max: u32::MAX as i64 }, default: Default::Int(16000),
        writers: OP, reader: "gneiss_pal ProviderConfig",
        doc: "Output token cap per reply.",
    },
    Key {
        ns: "vein", key: "model", kind: NAME, default: Default::Rule(Rule::ChatModel),
        writers: OP, reader: "gneiss_pal ProviderConfig",
        doc: "The chat model.",
    },
    Key {
        ns: "vein", key: "provider", kind: Kind::Enum(&["claude", "gemini", "claudecode", "echo", "relay"]),
        default: Default::Str("claude"),
        writers: OP, reader: "gneiss_pal ProviderConfig; user-vein (metal: echo | relay)",
        doc: "The chat provider (R81: Claude is the default; Gemini is a preference, never hardwired; claudecode = the installed Claude Code CLI on a subscription, host only, SR38).",
    },
    Key {
        ns: "vein", key: "system_prompt", kind: Kind::Str { max_len: 2048, printable: true },
        default: Default::Consumer("unset: Lumen's built-in system prompt"),
        writers: OP, reader: "LUMEN.ELF (LUMEN2, SR121); a conversation's own `lumen:set system` block overrides it",
        doc: "The default system prompt for a new conversation. At most 2048 bytes (Lumen's SYS_CAP).",
    },
    Key {
        ns: "vein", key: "temperature", kind: Kind::Float { min: 0.0, max: 2.0 },
        default: Default::Consumer("the provider's own"),
        writers: OP, reader: "gneiss_pal ProviderConfig",
        doc: "Sampling temperature.",
    },
    // ── vug — the 3D handler's photo face (VUGFACEPHOTOCAMERAPREF SR576; read once at start by vug-view) ──────────
    Key {
        ns: "vug", key: "photo.camera_mm", kind: Kind::Float { min: 20.0, max: 10000.0 },
        default: Default::Consumer("the side photo's own lattice solve (photo_core::camera_at)"),
        writers: OP, reader: "vug-view PhotoPrefs (`vessels/vug-view/src/photo.rs`)",
        doc: "The camera's height above the paper (mm), the once-per-setup datum the side photo's parallax correction takes when its lattice cannot calibrate the camera (a square camera).",
    },
    Key {
        ns: "vug", key: "photo.principal_px", kind: Kind::Str { max_len: 32, printable: true },
        default: Default::Consumer("the photo's centre"),
        writers: OP, reader: "vug-view PhotoPrefs (`vessels/vug-view/src/photo.rs`)",
        doc: "The camera's principal point in photo pixels, `x,y` (a cropped photo's: the uncropped centre less the crop's offset); the camera solve and the lens term are centred on it.",
    },
];

/// The declared row for `ns`/`key`.
pub fn lookup(ns: &str, key: &str) -> Option<&'static Key> {
    SCHEMA.iter().find(|k| k.ns == ns && k.key == key)
}

/// Every declared row of one namespace, in key order.
pub fn namespace(ns: &str) -> impl Iterator<Item = &'static Key> + '_ {
    SCHEMA.iter().filter(move |k| k.ns == ns)
}

// =====================================================================================================
// CLAMP
// =====================================================================================================

/// What a write stores.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    /// The value stored (the written one, or its clamp).
    pub value: PrefValue,
    /// `true` when the written value was outside its range and [`Applied::value`] is the clamp.
    pub clamped: bool,
}

/// Why a write was refused by the schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The value's type is not the key's (`want` names the key's type).
    WrongType { want: &'static str },
    /// A string outside the key's enum.
    NotInEnum,
    /// A string longer than the key's `max_len`.
    TooLong,
    /// A non-printable byte in a printable-only string.
    NotPrintable,
    /// A NaN for a ranged float.
    NotANumber,
}

impl Refusal {
    pub fn as_str(self) -> &'static str {
        match self {
            Refusal::WrongType { .. } => "wrong type for this key",
            Refusal::NotInEnum => "not one of the key's allowed values",
            Refusal::TooLong => "longer than the key allows",
            Refusal::NotPrintable => "only printable ASCII is allowed",
            Refusal::NotANumber => "NaN is not a value",
        }
    }
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Refusal::WrongType { want } => write!(f, "wrong type for this key: expected {}", want),
            other => f.write_str(other.as_str()),
        }
    }
}

/// THE validator both rings run on every write: an undeclared key passes unchanged; a declared one is
/// type-checked, clamped (int/float range) or refused (type, enum, length, printable, NaN). Pure.
/// The kernel's `prefs::set` adopts it at the fold (today it applies only
/// [`crate::display::clamp_brightness`] at the settings call site).
pub fn check(ns: &str, key: &str, v: PrefValue) -> Result<Applied, Refusal> {
    match lookup(ns, key) {
        None => Ok(Applied { value: v, clamped: false }),
        Some(k) => clamp(&k.kind, v),
    }
}

/// [`check`] against a known kind.
pub fn clamp(kind: &Kind, v: PrefValue) -> Result<Applied, Refusal> {
    let want = kind.type_name();
    match (kind, v) {
        (Kind::Int { min, max }, PrefValue::Int(i)) => {
            let c = if i < *min { *min } else if i > *max { *max } else { i };
            Ok(Applied { value: PrefValue::Int(c), clamped: c != i })
        }
        (Kind::Float { min, max }, PrefValue::Float(f)) => {
            if f.is_nan() {
                return Err(Refusal::NotANumber);
            }
            let c = if f < *min { *min } else if f > *max { *max } else { f };
            Ok(Applied { value: PrefValue::Float(c), clamped: c != f })
        }
        (Kind::Bool, v @ PrefValue::Bool(_)) => Ok(Applied { value: v, clamped: false }),
        (Kind::Str { max_len, printable }, PrefValue::Str(s)) => {
            if s.len() > *max_len {
                Err(Refusal::TooLong)
            } else if *printable && !s.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
                Err(Refusal::NotPrintable)
            } else {
                Ok(Applied { value: PrefValue::Str(s), clamped: false })
            }
        }
        (Kind::Enum(allowed), PrefValue::Str(s)) => {
            if allowed.contains(&s.as_str()) {
                Ok(Applied { value: PrefValue::Str(s), clamped: false })
            } else {
                Err(Refusal::NotInEnum)
            }
        }
        _ => Err(Refusal::WrongType { want }),
    }
}

/// PREFSKERNEL (B345): clamp every declared int / float in `tree` into its range, in place — the ONE
/// load-time pass (a hand-edited or pre-schema file holding `display.brightness = 0` loads as 1). A value
/// [`check`] would REFUSE (wrong type, enum miss, …) is left as the operator wrote it: a load never
/// deletes a choice. Returns how many values were clamped.
pub fn clamp_tree(tree: &mut crate::PrefTree) -> usize {
    let mut fix: alloc::vec::Vec<(&'static Key, PrefValue)> = alloc::vec::Vec::new();
    for k in SCHEMA {
        if let Some(v) = tree.get(k.ns, k.key) {
            if let Ok(a) = clamp(&k.kind, v.clone()) {
                if a.clamped {
                    fix.push((k, a.value));
                }
            }
        }
    }
    let n = fix.len();
    for (k, v) in fix {
        let _ = tree.set(k.ns, k.key, v);
    }
    n
}

// =====================================================================================================
// DEFAULTS
// =====================================================================================================

/// Where an effective value came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The store holds it.
    Stored,
    /// The schema's static default.
    Default,
    /// A derived default ([`Rule`]).
    Rule(Rule),
}

/// The declared default of `ns`/`key` under `env` (a rule is evaluated). `None` = undeclared, or the
/// consumer computes it.
pub fn default_of(ns: &str, key: &str, env: &dyn RuleEnv) -> Option<(PrefValue, Source)> {
    let k = lookup(ns, key)?;
    let v = match k.default {
        Default::Int(i) => PrefValue::Int(i),
        Default::Float(f) => PrefValue::Float(f),
        Default::Bool(b) => PrefValue::Bool(b),
        Default::Str(s) => PrefValue::Str(String::from(s)),
        Default::Rule(r) => return r.eval(env).map(|v| (v, Source::Rule(r))),
        Default::Consumer(_) => return None,
    };
    Some((v, Source::Default))
}

/// The value in force: the stored one (`env.pref`), else the default.
pub fn effective(ns: &str, key: &str, env: &dyn RuleEnv) -> Option<(PrefValue, Source)> {
    match env.pref(ns, key) {
        Some(v) => Some((v, Source::Stored)),
        None => default_of(ns, key, env),
    }
}

// =====================================================================================================
// THE DOCUMENT
// =====================================================================================================

fn kind_text(k: &Kind, out: &mut String) {
    let _ = match k {
        Kind::Int { min, max } => write!(out, "int `{}..={}`", min, max),
        Kind::Float { min, max } => write!(out, "float `{:?}..={:?}`", min, max),
        Kind::Bool => write!(out, "bool"),
        Kind::Str { max_len, printable } => {
            write!(out, "string ≤{}{}", max_len, if *printable { " printable" } else { "" })
        }
        Kind::Enum(a) => {
            out.push_str("enum `");
            for (i, s) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(" \\| ");
                }
                out.push_str(s);
            }
            out.push('`');
            Ok(())
        }
    };
}

fn default_text(d: &Default, out: &mut String) {
    let _ = match d {
        Default::Int(i) => write!(out, "`{}`", PrefValue::Int(*i)),
        Default::Float(f) => write!(out, "`{}`", PrefValue::Float(*f)),
        Default::Bool(b) => write!(out, "`{}`", PrefValue::Bool(*b)),
        Default::Str(s) => write!(out, "`{}`", PrefValue::Str(String::from(*s))),
        Default::Rule(r) => write!(out, "rule `{}`", r.name()),
        Default::Consumer(t) => write!(out, "consumer: {}", t),
    };
}

/// `docs/dev/PREFS-SCHEMA.md`, generated from [`SCHEMA`] and the rules. Pure; the gate compares it with
/// the committed file.
pub fn render_markdown() -> String {
    let mut o = String::new();
    o.push_str("# PREFS-SCHEMA — every preference key UnaOS declares\n\n");
    o.push_str("<!-- GENERATED by unaos/libs/sys/prefs_core (schema::render_markdown). Do not edit by hand:\n");
    o.push_str("     PREFS_SCHEMA_BLESS=1 cargo test -p prefs_core --test schema_gate regenerates it. -->\n\n");
    o.push_str("The table lives in `unaos/libs/sys/prefs_core/src/schema.rs` (`SCHEMA`), linked by the kernel and by\n");
    o.push_str("Principia. A write to a declared key goes through `prefs_core::schema::check`: an int or float outside\n");
    o.push_str("its range is CLAMPED and answered `clamped=true`; a wrong type, a string outside its enum, an over-long\n");
    o.push_str("or unprintable string is REFUSED. Undeclared keys pass unchanged (every app keeps its own namespace).\n");
    o.push_str("Defaults are answered by the schema; the store never holds one. Every key may also be written by the\n");
    o.push_str("operator (`pref set`, host `PrefSet`, a hand edit).\n\n");
    o.push_str("PREFSCAP (B454): a ring-3 program's PREF_SET reaches only its own `app.<name>.*`, the namespace named\n");
    o.push_str("after it, and the rows marked `yes` under `ring 3` (writer `program`); every other row is NOT settable\n");
    o.push_str("from ring 3 (`prefs_core::cap`).\n\n");
    let _ = write!(o, "Rows: {}.\n\n", SCHEMA.len());
    o.push_str("| key | type | default | writers | ring 3 | reader | meaning |\n");
    o.push_str("| :-- | :-- | :-- | :-- | :-- | :-- | :-- |\n");
    for k in SCHEMA {
        let _ = write!(o, "| `{}.{}` | ", k.ns, k.key);
        kind_text(&k.kind, &mut o);
        o.push_str(" | ");
        default_text(&k.default, &mut o);
        o.push_str(" | ");
        if k.writers.is_empty() {
            o.push_str("operator");
        } else {
            for (i, w) in k.writers.iter().enumerate() {
                if i > 0 {
                    o.push_str(", ");
                }
                o.push_str(w.name());
            }
        }
        let r3 = if k.writers.contains(&Writer::Program) { "yes" } else { "—" };
        let _ = write!(o, " | {} | {} | {} |\n", r3, k.reader, k.doc);
    }
    o.push_str("\n## Decisions (REASK B681, R130 law 2)\n\n");
    o.push_str("`system.decisions.<domain>.<stem>-<fnv64>` (domains `apptrust`, `opener`, `firmware`, `sysfiles`, `notice`, `net` — NETGRANT B707: a ring-3 program's outbound reach, subject = the program's name, answer `always`/`never`) is a\n");
    o.push_str("string `\"<answer> <at> <bind> <who>\"`: the user's answer to an ask, the civil second it was given (0 = the clock was\n");
    o.push_str("unset), what it is bound to (`-` = nothing; a program's volume and stamp), and the subject. Written by the kernel's ask\n");
    o.push_str("seams (`prefs::decide`: apptrust's Open, a refusal alert, FWPIN's toast) while `system.privacy.remember` is on,\n");
    o.push_str("consulted before the ask is raised again, never expired, dropped only by Settings > Privacy's Revoke. Filed in\n");
    o.push_str("`settings/general`. Undeclared rows: the keys are made per subject, not by this table.\n");
    o.push_str("\n## Rules (derived defaults)\n\n");
    for r in Rule::ALL {
        let _ = write!(o, "- `{}` — {}\n", r.name(), r.describe());
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::tests::Env;

    #[test]
    fn the_table_is_sorted_unique_and_well_formed() {
        for w in SCHEMA.windows(2) {
            assert!((w[0].ns, w[0].key) < (w[1].ns, w[1].key), "{}.{} !< {}.{}", w[0].ns, w[0].key, w[1].ns, w[1].key);
        }
        for k in SCHEMA {
            assert!(crate::validate_ns(k.ns).is_ok() && crate::validate_key(k.key).is_ok(), "{}.{}", k.ns, k.key);
            // A key is a leaf: no declared key is a dotted prefix of another in its namespace.
            assert!(!namespace(k.ns).any(|o| crate::is_prefix_path(o.key, k.key)), "{}.{} collides", k.ns, k.key);
            // Every static default is itself admissible and unclamped.
            if let Some((v, Source::Default)) = default_of(k.ns, k.key, &Env::default()) {
                assert_eq!(clamp(&k.kind, v.clone()), Ok(Applied { value: v, clamped: false }), "{}.{}", k.ns, k.key);
            }
        }
    }

    #[test]
    fn brightness_clamp_is_the_flight19_rule() {
        for x in -40..60 {
            let a = check("system", "display.brightness", PrefValue::Int(x)).unwrap();
            assert_eq!(a.value, PrefValue::Int(crate::display::clamp_brightness(x)), "{x}");
            assert_eq!(a.clamped, crate::display::clamp_brightness(x) != x);
        }
    }

    #[test]
    fn out_of_range_clamps_and_says_so() {
        assert_eq!(check("system", "audio.volume", PrefValue::Int(99)), Ok(Applied { value: PrefValue::Int(16), clamped: true }));
        assert_eq!(check("system", "audio.volume", PrefValue::Int(-1)), Ok(Applied { value: PrefValue::Int(0), clamped: true }));
        assert_eq!(check("system", "audio.volume", PrefValue::Int(7)), Ok(Applied { value: PrefValue::Int(7), clamped: false }));
        assert_eq!(check("vein", "temperature", PrefValue::Float(3.5)), Ok(Applied { value: PrefValue::Float(2.0), clamped: true }));
        assert_eq!(check("vein", "temperature", PrefValue::Float(-0.5)), Ok(Applied { value: PrefValue::Float(0.0), clamped: true }));
        assert_eq!(check("vein", "temperature", PrefValue::Float(f64::NAN)), Err(Refusal::NotANumber));
        assert_eq!(check("system", "power.lowbat_shutdown_pct", PrefValue::Int(250)).unwrap().value, PrefValue::Int(100));
    }

    #[test]
    fn refusals() {
        assert_eq!(check("system", "audio.volume", PrefValue::Str("loud".into())), Err(Refusal::WrongType { want: "int" }));
        assert_eq!(check("system", "audio.mute", PrefValue::Int(1)), Err(Refusal::WrongType { want: "bool" }));
        assert_eq!(check("vein", "provider", PrefValue::Str("hal9000".into())), Err(Refusal::NotInEnum));
        assert!(check("vein", "provider", PrefValue::Str("gemini".into())).is_ok());
        let long = "x".repeat(121);
        assert_eq!(check("system", "display.wallpaper", PrefValue::Str(long)), Err(Refusal::TooLong));
        assert_eq!(check("system", "display.wallpaper", PrefValue::Str("A\tB".into())), Err(Refusal::NotPrintable));
    }

    /// PREFSKERNEL (B345): the load pass clamps declared ranges once, leaves refusals and undeclared keys.
    #[test]
    fn clamp_tree_clamps_ranges_once() {
        let mut t = crate::PrefTree::parse(
            "[system]\ndisplay.brightness = 0\naudio.volume = 40\naudio.mute = 1\npointer.speed = 1\n[aether]\nwidth = -9\n[vein]\ntemperature = 9.0\n",
        )
        .unwrap();
        assert_eq!(clamp_tree(&mut t), 3);
        assert_eq!(t.get("system", "display.brightness"), Some(&PrefValue::Int(1)));
        assert_eq!(t.get("system", "audio.volume"), Some(&PrefValue::Int(16)));
        assert_eq!(t.get("vein", "temperature"), Some(&PrefValue::Float(2.0)));
        assert_eq!(t.get("system", "audio.mute"), Some(&PrefValue::Int(1)), "a wrong type is not deleted");
        assert_eq!(t.get("aether", "width"), Some(&PrefValue::Int(-9)));
        assert_eq!(clamp_tree(&mut t), 0, "once");
    }

    #[test]
    fn undeclared_keys_pass_unchanged() {
        for v in [PrefValue::Int(-9_999), PrefValue::Str("\u{7}".into()), PrefValue::Float(f64::NAN)] {
            let a = check("aether", "window.width", v.clone()).unwrap();
            assert!(!a.clamped);
            assert_eq!(a.value.to_literal(), v.to_literal());
        }
    }
}
