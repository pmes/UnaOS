//! CSS Color Level 4 (the sRGB part): named colors, `transparent`, `currentcolor`, the system colors (as
//! Chromium's light scheme resolves them), hex notations, `rgb()` / `rgba()` / `hsl()` / `hsla()` / `hwb()`
//! in both the legacy (comma) and modern (space, `/ alpha`, `none`) syntaxes.

use alloc::string::String;
use alloc::vec::Vec;

use crate::parser::{trim_ws, CV};
use crate::tokenizer::Token;

/// An sRGB color, channels 0–255 (unclamped fractions kept), alpha 0–1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Color {
    Rgba(Rgba),
    CurrentColor,
}

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba { r: r as f64, g: g as f64, b: b as f64, a: 1.0 }
    }
    /// Chromium's serialization of a legacy sRGB color: `rgb(r, g, b)` / `rgba(r, g, b, a)`, 8-bit channels.
    pub fn serialize(&self) -> String {
        let c = |v: f64| {
            let v = if v.is_nan() { 0.0 } else { v };
            let v = v.clamp(0.0, 255.0);
            // 1e-6 absorbs float error at exact halves (hwb(200 10% 20%) green is exactly 144.5)
            (v + 0.5 + 1e-6) as u32
        };
        let a = self.a.clamp(0.0, 1.0);
        if a >= 1.0 {
            alloc::format!("rgb({}, {}, {})", c(self.r), c(self.g), c(self.b))
        } else {
            // the shortest decimal that round-trips through 8-bit alpha
            let a8 = (a * 255.0 + 0.5) as u32;
            let mut s = alloc::format!("{}", a8 as f64 / 255.0);
            for digits in 1..=6 {
                let t = alloc::format!("{:.*}", digits, a8 as f64 / 255.0);
                let back: f64 = t.parse().unwrap_or(0.0);
                if (back * 255.0 + 0.5) as u32 == a8 {
                    s = t;
                    break;
                }
            }
            let s = if s.contains('.') { String::from(s.trim_end_matches('0').trim_end_matches('.')) } else { s };
            alloc::format!("rgba({}, {}, {}, {})", c(self.r), c(self.g), c(self.b), s)
        }
    }
}

const NAMED: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff), ("aquamarine", 0x7fffd4), ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc), ("bisque", 0xffe4c4), ("black", 0x000000), ("blanchedalmond", 0xffebcd), ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2), ("brown", 0xa52a2a), ("burlywood", 0xdeb887), ("cadetblue", 0x5f9ea0), ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e), ("coral", 0xff7f50), ("cornflowerblue", 0x6495ed), ("cornsilk", 0xfff8dc), ("crimson", 0xdc143c),
    ("cyan", 0x00ffff), ("darkblue", 0x00008b), ("darkcyan", 0x008b8b), ("darkgoldenrod", 0xb8860b), ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400), ("darkgrey", 0xa9a9a9), ("darkkhaki", 0xbdb76b), ("darkmagenta", 0x8b008b), ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00), ("darkorchid", 0x9932cc), ("darkred", 0x8b0000), ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b), ("darkslategray", 0x2f4f4f), ("darkslategrey", 0x2f4f4f), ("darkturquoise", 0x00ced1), ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493), ("deepskyblue", 0x00bfff), ("dimgray", 0x696969), ("dimgrey", 0x696969), ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222), ("floralwhite", 0xfffaf0), ("forestgreen", 0x228b22), ("fuchsia", 0xff00ff), ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff), ("gold", 0xffd700), ("goldenrod", 0xdaa520), ("gray", 0x808080), ("green", 0x008000),
    ("greenyellow", 0xadff2f), ("grey", 0x808080), ("honeydew", 0xf0fff0), ("hotpink", 0xff69b4), ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082), ("ivory", 0xfffff0), ("khaki", 0xf0e68c), ("lavender", 0xe6e6fa), ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00), ("lemonchiffon", 0xfffacd), ("lightblue", 0xadd8e6), ("lightcoral", 0xf08080), ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2), ("lightgray", 0xd3d3d3), ("lightgreen", 0x90ee90), ("lightgrey", 0xd3d3d3), ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a), ("lightseagreen", 0x20b2aa), ("lightskyblue", 0x87cefa), ("lightslategray", 0x778899), ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de), ("lightyellow", 0xffffe0), ("lime", 0x00ff00), ("limegreen", 0x32cd32), ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff), ("maroon", 0x800000), ("mediumaquamarine", 0x66cdaa), ("mediumblue", 0x0000cd), ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db), ("mediumseagreen", 0x3cb371), ("mediumslateblue", 0x7b68ee), ("mediumspringgreen", 0x00fa9a), ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585), ("midnightblue", 0x191970), ("mintcream", 0xf5fffa), ("mistyrose", 0xffe4e1), ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead), ("navy", 0x000080), ("oldlace", 0xfdf5e6), ("olive", 0x808000), ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500), ("orangered", 0xff4500), ("orchid", 0xda70d6), ("palegoldenrod", 0xeee8aa), ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093), ("papayawhip", 0xffefd5), ("peachpuff", 0xffdab9), ("peru", 0xcd853f),
    ("pink", 0xffc0cb), ("plum", 0xdda0dd), ("powderblue", 0xb0e0e6), ("purple", 0x800080), ("rebeccapurple", 0x663399),
    ("red", 0xff0000), ("rosybrown", 0xbc8f8f), ("royalblue", 0x4169e1), ("saddlebrown", 0x8b4513), ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460), ("seagreen", 0x2e8b57), ("seashell", 0xfff5ee), ("sienna", 0xa0522d), ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb), ("slateblue", 0x6a5acd), ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f), ("steelblue", 0x4682b4), ("tan", 0xd2b48c), ("teal", 0x008080), ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347), ("turquoise", 0x40e0d0), ("violet", 0xee82ee), ("wheat", 0xf5deb3), ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5), ("yellow", 0xffff00), ("yellowgreen", 0x9acd32),
    // CSS Color 4 §6.2 system colors, as Chromium 141 resolves them in the light color scheme (probed)
    ("canvas", 0xffffff), ("canvastext", 0x000000), ("linktext", 0x0000ee), ("visitedtext", 0x551a8b),
    ("activetext", 0xff0000), ("buttonface", 0xefefef), ("buttontext", 0x000000), ("buttonborder", 0x000000),
    ("field", 0xffffff), ("fieldtext", 0x000000), ("graytext", 0x808080), ("threedface", 0xefefef),
    ("highlighttext", 0x000000), ("selecteditem", 0x1967d2), ("selecteditemtext", 0xffffff), ("mark", 0xffff00),
    ("marktext", 0x000000), ("accentcolor", 0xefefef), ("accentcolortext", 0x000000),
];

fn from_u32(v: u32) -> Rgba {
    Rgba::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// A named color (case-insensitive), `transparent` included.
pub fn named(name: &str) -> Option<Rgba> {
    let l = name.to_ascii_lowercase();
    if l == "transparent" {
        return Some(Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 });
    }
    NAMED.iter().find(|(n, _)| *n == l).map(|(_, v)| from_u32(*v))
}

fn hex(s: &str) -> Option<Rgba> {
    if !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let d: Vec<u32> = s.chars().map(|c| c.to_digit(16).unwrap()).collect();
    let (r, g, b, a) = match d.len() {
        3 => (d[0] * 17, d[1] * 17, d[2] * 17, 255),
        4 => (d[0] * 17, d[1] * 17, d[2] * 17, d[3] * 17),
        6 => (d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5], 255),
        8 => (d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5], d[6] * 16 + d[7]),
        _ => return None,
    };
    Some(Rgba { r: r as f64, g: g as f64, b: b as f64, a: a as f64 / 255.0 })
}

/// Parse a `<color>` from (whitespace-trimmed) component values.
pub fn parse_color(v: &[CV]) -> Option<Color> {
    match trim_ws(v) {
        [CV::Token(Token::Ident(s))] => {
            if s.eq_ignore_ascii_case("currentcolor") {
                Some(Color::CurrentColor)
            } else {
                named(s).map(Color::Rgba)
            }
        }
        [CV::Token(Token::Hash { value, .. })] => hex(value).map(Color::Rgba),
        [CV::Function(name, args)] => { let n = name.to_ascii_lowercase(); function(&n, args).or_else(|| function_ext(&n, args)).map(Color::Rgba) } // SR1268: function_ext only after `function` refused
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Arg {
    Num(f64),
    Pct(f64),
    Angle(f64),
    None,
}

fn args_of(args: &[CV]) -> Option<(Vec<Arg>, Option<Arg>, bool)> {
    // returns (channels, alpha, legacy-comma-syntax)
    let legacy = args.iter().any(|c| matches!(c, CV::Token(Token::Comma)));
    let mut chans = Vec::new();
    let mut alpha = None;
    let mut after_slash = false;
    let conv = |c: &CV| -> Option<Arg> {
        Some(match c {
            CV::Token(Token::Number(n)) => Arg::Num(n.value),
            CV::Token(Token::Percentage(n)) => Arg::Pct(n.value),
            CV::Token(Token::Dimension(n, u)) => match u.to_ascii_lowercase().as_str() {
                "deg" => Arg::Angle(n.value),
                "rad" => Arg::Angle(n.value * 180.0 / core::f64::consts::PI),
                "grad" => Arg::Angle(n.value * 0.9),
                "turn" => Arg::Angle(n.value * 360.0),
                _ => return None,
            },
            CV::Token(Token::Ident(s)) if s.eq_ignore_ascii_case("none") => Arg::None,
            CV::Function(..) => {
                let calc = crate::values::parse_math(c)?;
                let cx = crate::values::LengthContext { font_size: 16.0, root_font_size: 16.0, viewport_width: 0.0, viewport_height: 0.0, percent_basis: None };
                match calc.resolve(&cx)? {
                    crate::values::Resolved::Number(n) => Arg::Num(n),
                    crate::values::Resolved::LengthPercentage { pct, has_len: false, .. } => Arg::Pct(pct),
                    crate::values::Resolved::Other(crate::values::Dim::Angle, d) => Arg::Angle(d),
                    _ => return None,
                }
            }
            _ => return None,
        })
    };
    if legacy {
        for part in args.split(|c| matches!(c, CV::Token(Token::Comma))) {
            match trim_ws(part) {
                [c] => chans.push(conv(c)?),
                _ => return None,
            }
        }
        if chans.contains(&Arg::None) {
            return None;
        }
        if chans.len() == 4 {
            alpha = chans.pop();
        }
    } else {
        for c in args.iter().filter(|c| !c.is_whitespace()) {
            if c.is_delim('/') {
                if after_slash {
                    return None;
                }
                after_slash = true;
                continue;
            }
            if after_slash {
                if alpha.is_some() {
                    return None;
                }
                alpha = Some(conv(c)?);
            } else {
                chans.push(conv(c)?);
            }
        }
        if after_slash && alpha.is_none() {
            return None;
        }
    }
    if chans.len() != 3 {
        return None;
    }
    Some((chans, alpha, legacy))
}

fn alpha_of(a: Option<Arg>) -> Option<f64> {
    Some(match a {
        None => 1.0,
        Some(Arg::Num(n)) => n,
        Some(Arg::Pct(p)) => p / 100.0,
        Some(Arg::None) => 0.0,
        Some(Arg::Angle(_)) => return None,
    }
    .clamp(0.0, 1.0))
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let f = |n: f64| {
        let k = (n + h / 30.0) % 12.0;
        let a = s * l.min(1.0 - l);
        l - a * (k - 3.0).min(9.0 - k).min(1.0).max(-1.0)
    };
    (f(0.0) * 255.0, f(8.0) * 255.0, f(4.0) * 255.0)
}

fn function(name: &str, args: &[CV]) -> Option<Rgba> {
    let (ch, a, legacy) = args_of(args)?;
    let alpha = alpha_of(a)?;
    match name {
        "rgb" | "rgba" => {
            // legacy syntax: all numbers or all percentages
            if legacy {
                let pct = matches!(ch[0], Arg::Pct(_));
                if ch.iter().any(|c| matches!(c, Arg::Pct(_)) != pct) {
                    return None;
                }
            }
            let c = |x: Arg| -> Option<f64> {
                Some(match x {
                    Arg::Num(n) => n,
                    Arg::Pct(p) => p * 2.55,
                    Arg::None => 0.0,
                    Arg::Angle(_) => return None,
                }
                .clamp(0.0, 255.0))
            };
            Some(Rgba { r: c(ch[0])?, g: c(ch[1])?, b: c(ch[2])?, a: alpha })
        }
        "hsl" | "hsla" | "hwb" => {
            let h = match ch[0] {
                Arg::Num(n) | Arg::Angle(n) => n,
                Arg::None => 0.0,
                Arg::Pct(_) => return None,
            };
            let p = |x: Arg| -> Option<f64> {
                Some(match x {
                    Arg::Pct(p) => p / 100.0,
                    Arg::Num(n) if !legacy => n / 100.0,
                    Arg::None => 0.0,
                    _ => return None,
                })
            };
            let (x, y) = (p(ch[1])?, p(ch[2])?);
            if name == "hwb" {
                if legacy {
                    return None;
                }
                let (w, bk) = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
                if w + bk >= 1.0 {
                    let g = w / (w + bk) * 255.0;
                    return Some(Rgba { r: g, g, b: g, a: alpha });
                }
                let (r, g, b) = hsl_to_rgb(h, 1.0, 0.5);
                let f = |c: f64| (c / 255.0 * (1.0 - w - bk) + w) * 255.0;
                return Some(Rgba { r: f(r), g: f(g), b: f(b), a: alpha });
            }
            let (r, g, b) = hsl_to_rgb(h, x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
            Some(Rgba { r, g, b, a: alpha })
        }
        _ => None,
    }
}

// ---- AETHERCSSCOLORMIXOKLCH (LEDGER SR1268): CSS Color 4 / 5 lab / lch / oklab / oklch / color() / color-mix() (named tail block) ----

/// AETHERCSSCOLORMIXOKLCH (SR1268): the functions [`function`] refuses (it is asked first, so an rgb() / hsl() page pays
/// nothing here): `lab()` `lch()` `oklab()` `oklch()` (modern syntax only, the spec's percentage references, `none` = 0),
/// `color(<space> r g b [/ a])` and `color-mix()`. Every result is converted to sRGB and CLIPPED per channel (the spec's
/// OKLCh chroma-reduction gamut map is owed: AETHER-CSS-GAMUT-MAP).
fn function_ext(name: &str, args: &[CV]) -> Option<Rgba> {
    if name == "color-mix" {
        return color_mix(args);
    }
    let (sp, rest) = if name == "color" {
        let i = args.iter().position(|c| !c.is_whitespace())?;
        let CV::Token(Token::Ident(s)) = &args[i] else { return None };
        (s.to_ascii_lowercase(), &args[i + 1..])
    } else {
        (String::from(name), args)
    };
    let (ch, a, legacy) = args_of(rest)?;
    if legacy || (name == "color" && matches!(sp.as_str(), "lab" | "lch" | "oklab" | "oklch")) {
        return None;
    }
    let alpha = alpha_of(a)?;
    let n = |x: Arg, pct: f64| -> Option<f64> {
        match x {
            Arg::Num(v) => Some(v),
            Arg::Pct(p) => Some(p / 100.0 * pct),
            Arg::None => Some(0.0),
            Arg::Angle(_) => None,
        }
    };
    let hue = |x: Arg| -> Option<f64> {
        match x {
            Arg::Num(v) | Arg::Angle(v) => Some(v),
            Arg::None => Some(0.0),
            Arg::Pct(_) => None,
        }
    };
    let (l100, l1) = (n(ch[0], 100.0)?.clamp(0.0, 100.0), n(ch[0], 1.0)?.clamp(0.0, 1.0));
    let rgb = match sp.as_str() {
        "lab" => from_space([l100, n(ch[1], 125.0)?, n(ch[2], 125.0)?], Sp::Lab),
        "lch" => from_space([l100, n(ch[1], 150.0)?.max(0.0), hue(ch[2])?], Sp::Lch),
        "oklab" => from_space([l1, n(ch[1], 0.4)?, n(ch[2], 0.4)?], Sp::Oklab),
        "oklch" => from_space([l1, n(ch[1], 0.4)?.max(0.0), hue(ch[2])?], Sp::Oklch),
        _ if name == "color" => {
            let v = [n(ch[0], 1.0)?, n(ch[1], 1.0)?, n(ch[2], 1.0)?];
            let m = |f: fn(f64) -> f64| [sgn(v[0], f), sgn(v[1], f), sgn(v[2], f)];
            match sp.as_str() {
                "srgb" => v,
                "srgb-linear" => from_space(v, Sp::SrgbLin),
                "xyz" | "xyz-d65" => from_space(v, Sp::Xyz65),
                "xyz-d50" => from_space(v, Sp::Xyz50),
                "display-p3" => from_space(mul(&P3_XYZ, m(srgb_lin)), Sp::Xyz65),
                "a98-rgb" => from_space(mul(&A98_XYZ, m(|c| pow(c, 563.0 / 256.0))), Sp::Xyz65),
                "prophoto-rgb" => from_space(mul(&PRO_XYZ50, m(|c| if c <= 16.0 / 512.0 { c / 16.0 } else { pow(c, 1.8) })), Sp::Xyz50),
                "rec2020" => from_space(mul(&R2020_XYZ, m(|c| if c < 0.018053968510807 * 4.5 { c / 4.5 } else { pow((c + 0.09929682680944) / 1.09929682680944, 1.0 / 0.45) })), Sp::Xyz65),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(clip(rgb, alpha))
}

/// SR1268: a gamma-encoded sRGB triple (0..1) clipped per channel to the gamut, as an [`Rgba`].
fn clip(c: [f64; 3], a: f64) -> Rgba {
    let k = |v: f64| if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) * 255.0 };
    Rgba { r: k(c[0]), g: k(c[1]), b: k(c[2]), a: a.clamp(0.0, 1.0) }
}

/// SR1268: the interpolation / input spaces.
#[derive(Clone, Copy, PartialEq)]
enum Sp { Srgb, SrgbLin, Xyz65, Xyz50, Lab, Lch, Oklab, Oklch, Hsl, Hwb }

type M3 = [[f64; 3]; 3];
const SRGB_XYZ: M3 = [[506752.0 / 1228815.0, 87881.0 / 245763.0, 12673.0 / 70218.0], [87098.0 / 409605.0, 175762.0 / 245763.0, 12673.0 / 175545.0], [7918.0 / 409605.0, 87881.0 / 737289.0, 1001167.0 / 1053270.0]];
const XYZ_SRGB: M3 = [[12831.0 / 3959.0, -329.0 / 214.0, -1974.0 / 3959.0], [-851781.0 / 878810.0, 1648619.0 / 878810.0, 36519.0 / 878810.0], [705.0 / 12673.0, -2585.0 / 12673.0, 705.0 / 667.0]];
const D50_D65: M3 = [[0.955473421488075, -0.02309845494876471, 0.06325924320057072], [-0.0283697093338637, 1.0099953980813041, 0.021041441191917323], [0.012314014864481998, -0.020507649298898964, 1.330365926242124]];
const D65_D50: M3 = [[1.0479297925449969, 0.022946870601609652, -0.05019226628920524], [0.02962780877005599, 0.9904344267538799, -0.017073799063418826], [-0.009243040646204504, 0.015055191490298152, 0.7518742814281371]];
const P3_XYZ: M3 = [[608311.0 / 1250200.0, 189793.0 / 714400.0, 198249.0 / 1000160.0], [35783.0 / 156275.0, 247089.0 / 357200.0, 198249.0 / 2500400.0], [0.0, 32229.0 / 714400.0, 5220557.0 / 5000800.0]];
const A98_XYZ: M3 = [[573536.0 / 994567.0, 263643.0 / 1420810.0, 187206.0 / 994567.0], [591459.0 / 1989134.0, 6239551.0 / 9945670.0, 374412.0 / 4972835.0], [53769.0 / 1989134.0, 351524.0 / 4972835.0, 4929758.0 / 4972835.0]];
const R2020_XYZ: M3 = [[63426534.0 / 99577255.0, 20160776.0 / 139408157.0, 47086771.0 / 278816314.0], [26158966.0 / 99577255.0, 472592308.0 / 697040785.0, 8267143.0 / 139408157.0], [0.0, 19567812.0 / 697040785.0, 295819943.0 / 278816314.0]];
const PRO_XYZ50: M3 = [[0.7977666449006423, 0.13518129740053308, 0.0313477341283922], [0.2880748288194013, 0.711835234241873, 0.00008993693872564], [0.0, 0.0, 0.8251046025104602]];
const LIN_LMS: M3 = [[0.4122214708, 0.5363325363, 0.0514459929], [0.2119034982, 0.6806995451, 0.1073969566], [0.0883024619, 0.2817188376, 0.6299787005]];
const LMS_OKLAB: M3 = [[0.2104542553, 0.7936177850, -0.0040720468], [1.9779984951, -2.4285922050, 0.4505937099], [0.0259040371, 0.7827717662, -0.8086757660]];
const OKLAB_LMS: M3 = [[1.0, 0.3963377774, 0.2158037573], [1.0, -0.1055613458, -0.0638541728], [1.0, -0.0894841775, -1.2914855480]];
const LMS_LIN: M3 = [[4.0767416621, -3.3077115913, 0.2309699292], [-1.2684380046, 2.6097574011, -0.3413193965], [-0.0041960863, -0.7034186147, 1.7076147010]];
const D50_WHITE: [f64; 3] = [0.3457 / 0.3585, 1.0, (1.0 - 0.3457 - 0.3585) / 0.3585];
const KAPPA: f64 = 24389.0 / 27.0;
const EPS: f64 = 216.0 / 24389.0;

fn mul(m: &M3, v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}
/// `f` on |c|, the sign kept (the spec's extended transfer functions).
fn sgn(c: f64, f: fn(f64) -> f64) -> f64 {
    if c < 0.0 { -f(-c) } else { f(c) }
}
fn srgb_lin(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { pow((c + 0.055) / 1.055, 2.4) }
}
fn lin_srgb(c: f64) -> f64 {
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * pow(c, 1.0 / 2.4) - 0.055 }
}

/// SR1268: gamma sRGB (0..1) -> the coordinates of `sp` (hues in degrees, hsl / hwb fractions 0..1).
fn to_space(c: [f64; 3], sp: Sp) -> [f64; 3] {
    let lin = c.map(|v| sgn(v, srgb_lin));
    let polar = |v: [f64; 3]| [v[0], sqrt(v[1] * v[1] + v[2] * v[2]), atan2_deg(v[2], v[1])];
    let lab = || {
        let f = |i: usize| { let t = mul(&D65_D50, mul(&SRGB_XYZ, lin))[i] / D50_WHITE[i]; if t > EPS { cbrt(t) } else { (KAPPA * t + 16.0) / 116.0 } };
        let (fx, fy, fz) = (f(0), f(1), f(2));
        [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
    };
    let oklab = || mul(&LMS_OKLAB, mul(&LIN_LMS, lin).map(cbrt));
    match sp {
        Sp::Srgb => c,
        Sp::SrgbLin => lin,
        Sp::Xyz65 => mul(&SRGB_XYZ, lin),
        Sp::Xyz50 => mul(&D65_D50, mul(&SRGB_XYZ, lin)),
        Sp::Lab => lab(),
        Sp::Lch => polar(lab()),
        Sp::Oklab => oklab(),
        Sp::Oklch => polar(oklab()),
        Sp::Hsl | Sp::Hwb => {
            let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            let (d, l) = (mx - mn, (mx + mn) / 2.0);
            let h = if d <= 0.0 { 0.0 } else if mx == c[0] { (c[1] - c[2]) / d * 60.0 } else if mx == c[1] { ((c[2] - c[0]) / d + 2.0) * 60.0 } else { ((c[0] - c[1]) / d + 4.0) * 60.0 };
            let h = ((h % 360.0) + 360.0) % 360.0;
            if sp == Sp::Hwb { return [h, mn, 1.0 - mx]; }
            let s = if d <= 0.0 || l <= 0.0 || l >= 1.0 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
            [h, s, l]
        }
    }
}

/// SR1268: the coordinates of `sp` -> gamma sRGB (0..1, unclipped).
fn from_space(v: [f64; 3], sp: Sp) -> [f64; 3] {
    let cart = |v: [f64; 3]| { let (s, c) = sin_cos_deg(v[2]); [v[0], v[1] * c, v[1] * s] };
    let gam = |lin: [f64; 3]| lin.map(|x| sgn(x, lin_srgb));
    let lab = |v: [f64; 3]| {
        let fy = (v[0] + 16.0) / 116.0;
        let (fx, fz) = (v[1] / 500.0 + fy, fy - v[2] / 200.0);
        let g = |f: f64| { let c = f * f * f; if c > EPS { c } else { (116.0 * f - 16.0) / KAPPA } };
        let y = if v[0] > KAPPA * EPS { fy * fy * fy } else { v[0] / KAPPA };
        let xyz = [g(fx) * D50_WHITE[0], y, g(fz) * D50_WHITE[2]];
        gam(mul(&XYZ_SRGB, mul(&D50_D65, xyz)))
    };
    let oklab = |v: [f64; 3]| gam(mul(&LMS_LIN, mul(&OKLAB_LMS, v).map(|x| x * x * x)));
    match sp {
        Sp::Srgb => v,
        Sp::SrgbLin => gam(v),
        Sp::Xyz65 => gam(mul(&XYZ_SRGB, v)),
        Sp::Xyz50 => gam(mul(&XYZ_SRGB, mul(&D50_D65, v))),
        Sp::Lab => lab(v),
        Sp::Lch => lab(cart(v)),
        Sp::Oklab => oklab(v),
        Sp::Oklch => oklab(cart(v)),
        Sp::Hsl => { let (r, g, b) = hsl_to_rgb(v[0], v[1].clamp(0.0, 1.0), v[2].clamp(0.0, 1.0)); [r / 255.0, g / 255.0, b / 255.0] }
        Sp::Hwb => {
            let (w, bk) = (v[1].clamp(0.0, 1.0), v[2].clamp(0.0, 1.0));
            if w + bk >= 1.0 { let g = w / (w + bk); return [g, g, g]; }
            let (r, g, b) = hsl_to_rgb(v[0], 1.0, 0.5);
            [r, g, b].map(|c| c / 255.0 * (1.0 - w - bk) + w)
        }
    }
}

/// SR1268: css-color-5 §2 `color-mix(in <space> [<hue-method> hue], <color> [<pct>], <color> [<pct>])`: §2.1 percentage
/// normalization, premultiplied alpha, a powerless hue takes the other colour's, the four hue methods (shorter
/// default). A currentColor input is no colour at parse time (None: AETHER-CSS-COLOR-MIX-CURRENTCOLOR owed).
fn color_mix(args: &[CV]) -> Option<Rgba> {
    let parts: Vec<&[CV]> = args.split(|c| matches!(c, CV::Token(Token::Comma))).collect();
    let [head, c1, c2] = parts[..] else { return None };
    let idents: Vec<String> = head.iter().filter(|c| !c.is_whitespace()).map(|c| match c { CV::Token(Token::Ident(s)) => s.to_ascii_lowercase(), _ => String::new() }).collect();
    let sp = match idents.get(1).map(String::as_str) {
        _ if idents.first().map(String::as_str) != Some("in") => return None,
        Some("srgb") => Sp::Srgb, Some("srgb-linear") => Sp::SrgbLin, Some("xyz") | Some("xyz-d65") => Sp::Xyz65, Some("xyz-d50") => Sp::Xyz50,
        Some("lab") => Sp::Lab, Some("lch") => Sp::Lch, Some("oklab") => Sp::Oklab, Some("oklch") => Sp::Oklch, Some("hsl") => Sp::Hsl, Some("hwb") => Sp::Hwb,
        _ => return None,
    };
    let hi = match sp { Sp::Lch | Sp::Oklch => Some(2), Sp::Hsl | Sp::Hwb => Some(0), _ => None };
    let method = match &idents[2..] {
        [] => "shorter",
        [m, h] if h == "hue" && hi.is_some() && matches!(m.as_str(), "shorter" | "longer" | "increasing" | "decreasing") => m.as_str(),
        _ => return None,
    };
    let item = |p: &[CV]| -> Option<(Rgba, Option<f64>)> {
        let p = trim_ws(p);
        let pct = |c: &CV| match c { CV::Token(Token::Percentage(n)) => Some(n.value), _ => None };
        let (rest, pc) = match (p.first().and_then(pct), p.last().and_then(pct)) {
            (Some(v), _) => (&p[1..], Some(v)),
            (None, Some(v)) => (&p[..p.len() - 1], Some(v)),
            _ => (p, None),
        };
        match parse_color(rest)? { Color::Rgba(c) => Some((c, pc)), Color::CurrentColor => None }
    };
    let ((ca, pa), (cb, pb)) = (item(c1)?, item(c2)?);
    let (pa, pb) = match (pa, pb) { (None, None) => (50.0, 50.0), (Some(a), None) => (a, 100.0 - a), (None, Some(b)) => (100.0 - b, b), (Some(a), Some(b)) => (a, b) };
    if !(0.0..=100.0).contains(&pa) || !(0.0..=100.0).contains(&pb) || pa + pb <= 0.0 {
        return None;
    }
    let (t, amul) = (pb / (pa + pb), ((pa + pb) / 100.0).min(1.0));
    let mut va = to_space([ca.r, ca.g, ca.b].map(|x| x / 255.0), sp);
    let mut vb = to_space([cb.r, cb.g, cb.b].map(|x| x / 255.0), sp);
    if let Some(h) = hi {
        let powerless = |v: &[f64; 3]| match sp { Sp::Lch => v[1] < 0.0015, Sp::Oklch => v[1] < 0.0002, Sp::Hsl => v[1] < 1e-9, _ => v[1] + v[2] >= 1.0 - 1e-9 };
        match (powerless(&va), powerless(&vb)) { (true, false) => va[h] = vb[h], (false, true) => vb[h] = va[h], _ => {} }
        let d = vb[h] - va[h];
        match method {
            "shorter" if d > 180.0 => va[h] += 360.0,
            "shorter" if d < -180.0 => vb[h] += 360.0,
            "longer" if d > 0.0 && d < 180.0 => va[h] += 360.0,
            "longer" if d > -180.0 && d <= 0.0 => vb[h] += 360.0,
            "increasing" if d < 0.0 => vb[h] += 360.0,
            "decreasing" if d > 0.0 => va[h] += 360.0,
            _ => {}
        }
    }
    let a = ca.a * (1.0 - t) + cb.a * t;
    let mut out = [0.0; 3];
    for i in 0..3 {
        out[i] = if Some(i) == hi {
            (va[i] * (1.0 - t) + vb[i] * t) % 360.0
        } else if a > 0.0 {
            (va[i] * ca.a * (1.0 - t) + vb[i] * cb.a * t) / a
        } else {
            va[i] * (1.0 - t) + vb[i] * t
        };
    }
    Some(clip(from_space(out, sp), a * amul))
}

// SR1268: the f64 maths css_core has no libm for (private; tested to 1e-9 over the domains the conversions use).
const LN2: f64 = core::f64::consts::LN_2;
fn ln(x: f64) -> f64 {
    if x <= 0.0 {
        return f64::NEG_INFINITY;
    }
    let (mut x, mut e) = (x, 0i64);
    if x < 1e-300 {
        x *= 18014398509481984.0; // 2^54: subnormals to normal
        e -= 54;
    }
    let bits = x.to_bits();
    e += ((bits >> 52) & 0x7ff) as i64 - 1023;
    let mut m = f64::from_bits((bits & 0x000f_ffff_ffff_ffff) | (1023u64 << 52));
    if m > core::f64::consts::SQRT_2 {
        m /= 2.0;
        e += 1;
    }
    let s = (m - 1.0) / (m + 1.0);
    let (s2, mut term, mut sum) = (s * s, s, 0.0);
    for k in 0..40 {
        sum += term / (2 * k + 1) as f64;
        term *= s2;
    }
    2.0 * sum + e as f64 * LN2
}
fn exp(x: f64) -> f64 {
    let x = x.clamp(-700.0, 700.0);
    let k = (x / LN2 + if x < 0.0 { -0.5 } else { 0.5 }) as i64;
    let r = x - k as f64 * LN2;
    let (mut term, mut sum) = (1.0, 1.0);
    for i in 1..30 {
        term *= r / i as f64;
        sum += term;
    }
    sum * f64::from_bits(((k + 1023) as u64) << 52)
}
/// x^y for x >= 0 (0 for x <= 0).
fn pow(x: f64, y: f64) -> f64 {
    if x <= 0.0 { 0.0 } else { exp(y * ln(x)) }
}
fn cbrt(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let a = x.abs();
    let mut y = exp(ln(a) / 3.0);
    for _ in 0..3 {
        y -= (y * y * y - a) / (3.0 * y * y);
    }
    if x < 0.0 { -y } else { y }
}
fn sqrt(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut y = exp(ln(x) / 2.0);
    for _ in 0..3 {
        y = 0.5 * (y + x / y);
    }
    y
}
/// (sin, cos) of an angle in degrees: quadrant reduction to |r| <= 45 deg, then Taylor.
fn sin_cos_deg(d: f64) -> (f64, f64) {
    let d = d % 360.0;
    let q = (d / 90.0 + if d < 0.0 { -0.5 } else { 0.5 }) as i64;
    let r = (d - q as f64 * 90.0) * core::f64::consts::PI / 180.0;
    let (r2, mut s, mut c, mut ts, mut tc) = (r * r, 0.0, 0.0, r, 1.0);
    for k in 0..14 {
        s += ts;
        c += tc;
        ts *= -r2 / ((2 * k + 2) * (2 * k + 3)) as f64;
        tc *= -r2 / ((2 * k + 1) * (2 * k + 2)) as f64;
    }
    match q.rem_euclid(4) { 0 => (s, c), 1 => (c, -s), 2 => (-s, -c), _ => (-c, s) }
}
fn atan(z: f64) -> f64 {
    if z.abs() > 1.0 {
        let h = core::f64::consts::FRAC_PI_2;
        return if z > 0.0 { h - atan(1.0 / z) } else { -h - atan(1.0 / z) };
    }
    let mut t = z;
    for _ in 0..3 {
        t /= 1.0 + sqrt(1.0 + t * t); // atan(z) = 2 atan(z / (1 + sqrt(1 + z^2)))
    }
    let (t2, mut term, mut sum) = (t * t, t, 0.0);
    for k in 0..20 {
        sum += term / (2 * k + 1) as f64;
        term *= -t2;
    }
    8.0 * sum
}
/// atan2(y, x) in degrees, 0..360.
fn atan2_deg(y: f64, x: f64) -> f64 {
    let pi = core::f64::consts::PI;
    let r = if x > 0.0 { atan(y / x) } else if x < 0.0 { atan(y / x) + if y >= 0.0 { pi } else { -pi } } else if y > 0.0 { pi / 2.0 } else if y < 0.0 { -pi / 2.0 } else { 0.0 };
    let d = r * 180.0 / pi;
    if d < 0.0 { d + 360.0 } else { d }
}

#[cfg(test)]
mod color_fn_tests {
    use super::*;

    fn p(s: &str) -> Option<Rgba> {
        match parse_color(&crate::parser::parse_component_values(s))? {
            Color::Rgba(c) => Some(c),
            Color::CurrentColor => None,
        }
    }
    fn near(s: &str, want: (f64, f64, f64), tol: f64) {
        let c = p(s).unwrap_or_else(|| panic!("{s} parses"));
        let ok = (c.r - want.0).abs() <= tol && (c.g - want.1).abs() <= tol && (c.b - want.2).abs() <= tol;
        assert!(ok, "{s}: got ({}, {}, {}), want {want:?} ±{tol}", c.r, c.g, c.b);
    }
    fn close(a: f64, b: f64, what: &str) {
        assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{what}: {a} vs {b}");
    }

    /// The private maths against known values across the domains the conversions use, to 1e-9.
    #[test]
    fn css_color_fn_math_helpers() {
        let e = core::f64::consts::E;
        close(ln(e), 1.0, "ln e");
        close(ln(1.0), 0.0, "ln 1");
        close(ln(0.5), -core::f64::consts::LN_2, "ln 0.5");
        close(ln(1e-6), -13.815510557964274, "ln 1e-6");
        close(exp(1.0), e, "exp 1");
        close(exp(-2.5), 0.0820849986238988, "exp -2.5");
        // pow with the transfer exponents near 0 and 1
        close(pow(0.5, 2.4), 0.18946457081379978, "0.5^2.4");
        close(pow(0.999, 2.4), 0.9976016797759664, "0.999^2.4");
        close(pow(0.0031308, 1.0 / 2.4), 0.09047384595515653, "0.0031308^(1/2.4)");
        close(pow(0.001, 1.0 / 2.4), 0.056234132519034905, "0.001^(1/2.4)");
        close(pow(1.0, 1.0 / 2.4), 1.0, "1^(1/2.4)");
        close(pow(0.75, 1.0 / 3.0), 0.9085602964160698, "0.75^(1/3)");
        close(pow(2.0, 563.0 / 256.0), 4.592305915360716, "2^(563/256)");
        close(pow(0.3, 1.8), 0.11450336728854528, "0.3^1.8");
        assert_eq!(pow(0.0, 2.4), 0.0);
        close(cbrt(27.0), 3.0, "cbrt 27");
        close(cbrt(-8.0), -2.0, "cbrt -8");
        close(cbrt(1e-6), 0.01, "cbrt 1e-6");
        close(cbrt(0.008856451679035631), 0.20689655172413796, "cbrt eps");
        close(sqrt(2.0), core::f64::consts::SQRT_2, "sqrt 2");
        close(sqrt(1e-8), 1e-4, "sqrt 1e-8");
        for d in (0..=720).map(|i| i as f64 * 0.5 - 0.25) {
            // the identities over -0.25..359.75 deg (and 2x that), the hue domain
            let (s, c) = sin_cos_deg(d);
            close(s * s + c * c, 1.0, "sin^2 + cos^2");
            let (s2, c2) = sin_cos_deg(2.0 * d);
            close(s2, 2.0 * s * c, "sin 2x");
            close(c2, c * c - s * s, "cos 2x");
        }
        close(sin_cos_deg(30.0).0, 0.5, "sin 30");
        close(sin_cos_deg(29.23).0, 0.48831665317395334, "sin 29.23");
        close(sin_cos_deg(264.052).1, -0.1036258209012935, "cos 264.052");
        close(sin_cos_deg(-90.0).0, -1.0, "sin -90");
        close(sin_cos_deg(360.0).1, 1.0, "cos 360");
        close(atan2_deg(1.0, 1.0), 45.0, "q1");
        close(atan2_deg(1.0, -1.0), 135.0, "q2");
        close(atan2_deg(-1.0, -1.0), 225.0, "q3");
        close(atan2_deg(-1.0, 1.0), 315.0, "q4");
        close(atan2_deg(0.1258, 0.2249), 29.220891183452586, "oklab red hue");
        close(atan2_deg(1.0, 0.0), 90.0, "+y");
        close(atan2_deg(0.0, -1.0), 180.0, "-x");
        assert_eq!(atan2_deg(0.0, 0.0), 0.0);
    }

    /// Lab-family and color() against the spec's sample code (an independent Python run of it, ref.py in the arc's scratch).
    #[test]
    fn css_color_fn_spaces() {
        near("oklch(0.628 0.2577 29.23)", (255.0, 0.0, 0.0), 1.0);
        near("oklab(0.628 0.2249 0.1258)", (255.0, 0.0, 0.0), 1.0);
        near("lab(29.2345% 39.3825 20.0664)", (125.11, 35.36, 40.55), 1.0);
        near("lch(52.2345% 72.2 56.2)", (197.92, 92.66, 6.26), 1.0);
        near("oklch(62.8% 64.425% 29.23deg)", (255.0, 0.0, 0.0), 1.0); // 64.425% of 0.4 = 0.2577
        near("lab(100 0 0)", (255.0, 255.0, 255.0), 1.0);
        near("oklch(0 0 0)", (0.0, 0.0, 0.0), 0.5);
        near("oklch(1 0 none)", (255.0, 255.0, 255.0), 1.0);
        near("color(display-p3 1 0 0)", (255.0, 0.0, 0.0), 0.5); // out of sRGB gamut: clipped
        near("color(display-p3 0.5 0.5 0.5)", (127.5, 127.5, 127.5), 0.5);
        near("color(srgb 1 0.5 0)", (255.0, 127.5, 0.0), 0.01);
        near("color(srgb 100% 50% 0%)", (255.0, 127.5, 0.0), 0.01);
        near("color(srgb-linear 0.5 0 0)", (187.52, 0.0, 0.0), 1.0);
        for s in ["xyz", "xyz-d65"] {
            near(&alloc::format!("color({s} 0.95047 1 1.08883)"), (255.0, 255.0, 255.0), 1.0);
        }
        near("color(xyz-d50 0.96422 1 0.82521)", (255.0, 255.0, 255.0), 1.0);
        for s in ["a98-rgb", "prophoto-rgb", "rec2020", "display-p3"] {
            near(&alloc::format!("color({s} 1 1 1)"), (255.0, 255.0, 255.0), 1.0);
            near(&alloc::format!("color({s} 0 0 0)"), (0.0, 0.0, 0.0), 0.5);
        }
        assert!((p("oklch(0.628 0.2577 29.23 / 50%)").unwrap().a - 0.5).abs() < 1e-9);
        assert!((p("lab(50 0 0 / 0.25)").unwrap().a - 0.25).abs() < 1e-9);
        assert!(p("lab(50, 0, 0)").is_none(), "legacy commas refused");
        assert!(p("oklch(0.5 0.1 10%)").is_none(), "a percentage hue refused");
        assert!(p("color(bogus 1 0 0)").is_none());
        assert!(p("color(lab 50 0 0)").is_none(), "color() takes no lab-family space");
        assert!(p("color(srgb 1 0)").is_none());
        assert!(p("oklch(0.5 0.1)").is_none());
    }

    #[test]
    fn css_color_fn_mix() {
        near("color-mix(in srgb, red 50%, blue)", (127.5, 0.0, 127.5), 0.01);
        let s = |v: &str| p(v).unwrap().serialize();
        assert_eq!(s("color-mix(in srgb, red 50%, blue)"), "rgb(128, 0, 128)");
        assert_eq!(s("color-mix(in srgb, red, blue)"), "rgb(128, 0, 128)");
        assert_eq!(s("color-mix(in srgb, red 25%, blue)"), "rgb(64, 0, 191)");
        assert_eq!(s("color-mix(in srgb, 25% red, blue 75%)"), "rgb(64, 0, 191)");
        assert_eq!(s("color-mix(in srgb, red 20%, blue 20%)"), "rgba(128, 0, 128, 0.4)");
        assert!(p("color-mix(in srgb, red 0%, blue 0%)").is_none(), "0% + 0% is invalid");
        assert!(p("color-mix(in srgb, red 150%, blue)").is_none(), "a percentage over 100% is invalid");
        assert!(p("color-mix(in srgb, red -10%, blue)").is_none());
        assert!(p("color-mix(srgb, red, blue)").is_none(), "no `in`");
        assert!(p("color-mix(in bogus, red, blue)").is_none());
        assert!(p("color-mix(in srgb longer hue, red, blue)").is_none(), "a hue method needs a polar space");
        assert!(p("color-mix(in srgb, currentcolor, blue)").is_none(), "currentColor is not resolved at parse (owed)");
        assert_eq!(s("color-mix(in srgb, transparent, red)"), "rgba(255, 0, 0, 0.5)", "premultiplied alpha");
        near("color-mix(in srgb-linear, red, blue)", (187.52, 0.0, 187.52), 1.0);
        near("color-mix(in oklab, red, blue)", (140.36, 83.03, 162.31), 2.0);
        near("color-mix(in lab, red, blue)", (192.99, 0.0, 136.17), 2.0);
        // WPT css-color computed value oklch(0.539985 0.285449 326.643), clipped to sRGB (ref.py)
        near("color-mix(in oklch, red, blue)", (186.13, 0.0, 193.82), 2.0);
        near("color-mix(in oklch longer hue, red, blue)", (0.0, 146.82, 0.0), 2.0);
        near("color-mix(in hsl, red, blue)", (255.0, 0.0, 255.0), 0.5);
        near("color-mix(in hsl longer hue, red, blue)", (0.0, 255.0, 0.0), 0.5);
        near("color-mix(in hsl increasing hue, red, blue)", (0.0, 255.0, 0.0), 0.5);
        near("color-mix(in hsl decreasing hue, red, blue)", (255.0, 0.0, 255.0), 0.5);
        near("color-mix(in oklch, white, blue)", (115.52, 162.71, 255.0), 2.0); // white's hue is powerless: blue's (a hue of 0 gives (199, 135, 237))
        near("color-mix(in hwb, red, white)", (255.0, 127.5, 127.5), 0.5);
        near("color-mix(in xyz, black, white)", p("color(srgb-linear 0.5 0.5 0.5)").map(|c| (c.r, c.g, c.b)).unwrap(), 0.5);
        near("color-mix(in srgb, color-mix(in srgb, red, blue), white)", (191.25, 127.5, 191.25), 0.01);
        near("color-mix(in srgb, oklch(0.628 0.2577 29.23), blue)", (127.5, 0.0, 127.5), 0.6);
    }
}
