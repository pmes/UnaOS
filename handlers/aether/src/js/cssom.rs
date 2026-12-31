//! CSSOM (§6) and CSSOM View over Aether's style and layout.
//!
//! - `element.style`: a CSSStyleDeclaration whose declaration block is the element's `style`
//!   attribute, parsed by css_core and re-serialized after every mutation (CSSOM §6.7: "update style
//!   attribute"). Values are normalized the way Blink serializes specified values (hex/functional colors
//!   to `rgb()`/`rgba()`, keywords lowercase, unitless zero lengths to `0px`, numbers shortest), and the
//!   common shorthands expand to longhands and recompose on serialization.
//! - `getComputedStyle`: the 20 properties AETHERSTYLE's `computed_report` computes from Aether's
//!   cascade + layout (the values its renderer actually uses); any other property reads its inline or
//!   initial value and is ledgered.
//! - geometry (`getBoundingClientRect`, `getClientRects`, `offset*`, `client*`, `scroll*`): from the
//!   laid-out tree — taffy boxes for block-level boxes, AETHERINLINE's line fragments for inline boxes
//!   (one rect per fragment), atomic inlines at their fragment position. Layout is flushed (rebuilt
//!   against the current DOM and stylesheets) when the DOM changed since the last query, exactly when a
//!   browser would force a style/layout update.

use super::dom::{self, attr_value, iface, register_iface, set_attr, this_element, with_doc};
use super::idl::*;
use super::page;
use css_core::{ComponentValue as CV, Token};
use html_core::NodeId;
use js_core::vm::*;
use std::collections::HashMap;

// =================================================================================================
// Properties
// =================================================================================================

/// The CSS properties CSSStyleDeclaration exposes as attributes (camelCase and dashed).
pub const PROPERTIES: &[&str] = &[
    "align-content", "align-items", "align-self", "animation", "animation-delay", "animation-direction",
    "animation-duration", "animation-fill-mode", "animation-iteration-count", "animation-name",
    "animation-play-state", "animation-timing-function", "appearance", "aspect-ratio", "backdrop-filter",
    "backface-visibility", "background", "background-attachment", "background-blend-mode", "background-clip",
    "background-color", "background-image", "background-origin", "background-position", "background-position-x",
    "background-position-y", "background-repeat", "background-size", "block-size", "border", "border-block",
    "border-bottom", "border-bottom-color", "border-bottom-left-radius", "border-bottom-right-radius",
    "border-bottom-style", "border-bottom-width", "border-collapse", "border-color", "border-image",
    "border-inline", "border-left", "border-left-color", "border-left-style", "border-left-width",
    "border-radius", "border-right", "border-right-color", "border-right-style", "border-right-width",
    "border-spacing", "border-style", "border-top", "border-top-color", "border-top-left-radius",
    "border-top-right-radius", "border-top-style", "border-top-width", "border-width", "bottom", "box-shadow",
    "box-sizing", "break-after", "break-before", "break-inside", "caption-side", "caret-color", "clear", "clip",
    "clip-path", "color", "column-count", "column-gap", "column-rule", "column-width", "columns", "contain",
    "content", "counter-increment", "counter-reset", "cursor", "direction", "display", "empty-cells", "fill",
    "filter", "flex", "flex-basis", "flex-direction", "flex-flow", "flex-grow", "flex-shrink", "flex-wrap",
    "float", "font", "font-family", "font-feature-settings", "font-kerning", "font-size", "font-stretch",
    "font-style", "font-synthesis", "font-synthesis-position", "font-synthesis-small-caps", "font-synthesis-style", "font-synthesis-weight", "font-variant", "font-variant-caps", "font-weight", "gap", "grid", "grid-area", "grid-auto-columns",
    "grid-auto-flow", "grid-auto-rows", "grid-column", "grid-column-end", "grid-column-start", "grid-row",
    "grid-row-end", "grid-row-start", "grid-template", "grid-template-areas", "grid-template-columns",
    "grid-template-rows", "height", "hyphens", "image-rendering", "inline-size", "inset", "isolation",
    "justify-content", "justify-items", "justify-self", "left", "letter-spacing", "line-height", "list-style",
    "list-style-image", "list-style-position", "list-style-type", "margin", "margin-block", "margin-bottom",
    "margin-inline", "margin-left", "margin-right", "margin-top", "mask", "mask-image", "max-block-size",
    "max-height", "max-inline-size", "max-width", "min-block-size", "min-height", "min-inline-size", "min-width",
    "mix-blend-mode", "object-fit", "object-position", "opacity", "order", "orphans", "outline", "outline-color",
    "outline-offset", "outline-style", "outline-width", "overflow", "overflow-wrap", "overflow-x", "overflow-y", "overscroll-behavior", "overscroll-behavior-x", "overscroll-behavior-y", // AETHERINPUTKEYPATH (SR1296)
    "padding", "padding-block", "padding-bottom", "padding-inline", "padding-left", "padding-right",
    "padding-top", "page-break-after", "page-break-before", "page-break-inside", "perspective",
    "perspective-origin", "place-content", "place-items", "place-self", "pointer-events", "position", "quotes",
    "resize", "right", "rotate", "row-gap", "scale", "scroll-behavior", "stroke", "stroke-width", "tab-size",
    "table-layout", "text-align", "text-align-all", "text-align-last", "text-decoration", "text-decoration-color",
    "text-decoration-line", "text-decoration-style", "text-decoration-thickness", "text-indent", "text-justify",
    "text-overflow", "text-rendering", "text-shadow", "text-transform", "text-underline-offset", "text-underline-position", "text-wrap", "text-wrap-mode", "top",
    "touch-action", "transform", "transform-origin", "transform-style", "transition", "transition-delay",
    "transition-duration", "transition-property", "transition-timing-function", "translate", "unicode-bidi",
    "user-select", "vertical-align", "visibility", "white-space", "white-space-collapse", "widows", "width", "will-change",
    "word-break", "word-spacing", "word-wrap", "writing-mode", "z-index", "zoom",
];

fn camel(dashed: &str) -> String {
    if dashed == "float" {
        return "cssFloat".into();
    }
    let mut out = String::new();
    let mut up = false;
    for c in dashed.chars() {
        if c == '-' {
            up = true;
        } else if up {
            out.push(c.to_ascii_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn is_color_prop(p: &str) -> bool {
    matches!(
        p,
        "color" | "background-color" | "border-top-color" | "border-right-color" | "border-bottom-color"
            | "border-left-color" | "outline-color" | "text-decoration-color" | "caret-color" | "column-rule-color"
            | "fill" | "stroke" | "accent-color"
    )
}

fn is_length_prop(p: &str) -> bool {
    matches!(
        p,
        "width" | "height" | "min-width" | "min-height" | "max-width" | "max-height" | "margin-top" | "margin-right"
            | "margin-bottom" | "margin-left" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left"
            | "top" | "right" | "bottom" | "left" | "border-top-width" | "border-right-width" | "border-bottom-width"
            | "border-left-width" | "font-size" | "letter-spacing" | "word-spacing" | "text-indent" | "row-gap"
            | "column-gap" | "outline-width" | "outline-offset" | "flex-basis" | "border-top-left-radius"
            | "border-top-right-radius" | "border-bottom-right-radius" | "border-bottom-left-radius"
            | "inline-size" | "block-size"
    )
}

fn length_keywords(p: &str) -> &'static [&'static str] {
    match p {
        "width" | "height" | "inline-size" | "block-size" | "min-width" | "min-height" | "flex-basis" => {
            &["auto", "min-content", "max-content", "fit-content", "content"]
        }
        "max-width" | "max-height" => &["none", "min-content", "max-content", "fit-content"],
        "margin-top" | "margin-right" | "margin-bottom" | "margin-left" | "top" | "right" | "bottom" | "left" => &["auto"],
        "border-top-width" | "border-right-width" | "border-bottom-width" | "border-left-width" | "outline-width" => {
            &["thin", "medium", "thick"]
        }
        "font-size" => &["xx-small", "x-small", "small", "medium", "large", "x-large", "xx-large", "xxx-large", "larger", "smaller", "math"],
        "letter-spacing" | "word-spacing" | "row-gap" | "column-gap" => &["normal"],
        _ => &[],
    }
}

/// Properties whose identifiers are author-defined (case kept).
fn keeps_ident_case(p: &str) -> bool {
    matches!(
        p,
        "font-family" | "font" | "animation" | "animation-name" | "transition-property" | "transition" | "grid-area"
            | "grid-template-areas" | "counter-reset" | "counter-increment" | "will-change" | "content" | "quotes"
            | "list-style-type" | "font-feature-settings"
    ) || p.starts_with("--")
}

const CSS_WIDE: &[&str] = &["initial", "inherit", "unset", "revert", "revert-layer"];

fn trim(v: &[CV]) -> &[CV] {
    css_core::parser::trim_ws(v)
}

fn ident_of(cv: &CV) -> Option<&str> {
    match cv {
        CV::Token(Token::Ident(s)) => Some(s),
        _ => None,
    }
}

fn has_var(v: &[CV]) -> bool {
    css_core::values::contains_var(v)
}

/// Serializes component values with Blink's spacing: one space between tokens, `a, b` around commas,
/// identifiers lowercased unless the property keeps them.
fn serialize_generic(prop: &str, v: &[CV]) -> String {
    let lower = !keeps_ident_case(prop);
    let mut out = String::new();
    fn walk(v: &[CV], out: &mut String, lower: bool, prop: &str) {
        for cv in v {
            match cv {
                CV::Token(Token::Whitespace) => {
                    if !out.ends_with(' ') && !out.ends_with('(') && !out.is_empty() {
                        out.push(' ');
                    }
                }
                CV::Token(Token::Comma) => {
                    while out.ends_with(' ') {
                        out.pop();
                    }
                    out.push_str(", ");
                }
                CV::Token(Token::Ident(s)) if lower => out.push_str(&s.to_ascii_lowercase()),
                CV::Token(Token::Dimension(n, u)) => {
                    css_core::serialize::number(n, out);
                    out.push_str(&u.to_ascii_lowercase());
                }
                CV::Token(Token::Hash { .. }) if is_color_prop(prop) => {
                    if let Some(c) = css_core::color::parse_color(std::slice::from_ref(cv)) {
                        out.push_str(&color_string(&c));
                    }
                }
                CV::Function(name, args) => {
                    let lname = name.to_ascii_lowercase();
                    if matches!(lname.as_str(), "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab" | "oklch" | "color") {
                        if let Some(c) = css_core::color::parse_color(std::slice::from_ref(cv)) {
                            out.push_str(&color_string(&c));
                            continue;
                        }
                    }
                    out.push_str(&if lower { lname } else { name.clone() });
                    out.push('(');
                    let mut inner = String::new();
                    walk(css_core::parser::trim_ws(args), &mut inner, lower, prop);
                    out.push_str(inner.trim_end());
                    out.push(')');
                }
                other => out.push_str(&css_core::serialize::to_css(std::slice::from_ref(other))),
            }
        }
    }
    walk(trim(v), &mut out, lower, prop);
    out.trim().to_string()
}

fn color_string(c: &css_core::color::Color) -> String {
    match c {
        css_core::color::Color::CurrentColor => "currentcolor".into(),
        css_core::color::Color::Rgba(r) => r.serialize(),
    }
}

/// A `<color>` value as Blink stores it: named colors and keywords stay keywords, the rest is `rgb()`.
fn normalize_color(v: &[CV]) -> Option<String> {
    let v = trim(v);
    if let [CV::Token(Token::Ident(s))] = v {
        let l = s.to_ascii_lowercase();
        if l == "currentcolor" || l == "transparent" || css_core::color::named(&l).is_some() {
            return Some(l);
        }
        return None;
    }
    css_core::color::parse_color(v).map(|c| color_string(&c))
}

/// One length-percentage component (a single token or math function).
fn normalize_length_token(prop: &str, cv: &CV) -> Option<String> {
    match cv {
        CV::Token(Token::Number(n)) if n.value == 0.0 => Some("0px".into()),
        CV::Token(Token::Dimension(n, u)) => {
            let u = u.to_ascii_lowercase();
            let ok = matches!(
                u.as_str(),
                "px" | "em" | "rem" | "ex" | "ch" | "cm" | "mm" | "in" | "pt" | "pc" | "q" | "vw" | "vh" | "vmin" | "vmax"
                    | "vi" | "vb" | "svw" | "svh" | "lvw" | "lvh" | "dvw" | "dvh" | "cap" | "ic" | "lh" | "rlh" | "fr"
            );
            if !ok {
                return None;
            }
            let mut s = String::new();
            css_core::serialize::number(n, &mut s);
            s.push_str(&u);
            Some(s)
        }
        CV::Token(Token::Percentage(n)) => {
            let mut s = String::new();
            css_core::serialize::number(n, &mut s);
            s.push('%');
            Some(s)
        }
        CV::Token(Token::Ident(i)) => {
            let l = i.to_ascii_lowercase();
            length_keywords(prop).contains(&l.as_str()).then_some(l)
        }
        CV::Function(name, _) if css_core::values::is_math_function(&name.to_ascii_lowercase()) => {
            Some(serialize_generic(prop, std::slice::from_ref(cv)))
        }
        _ => None,
    }
}

/// Normalizes one longhand value; None when the value is invalid for the property.
pub fn normalize_value(prop: &str, v: &[CV]) -> Option<String> {
    let v = trim(v);
    if v.is_empty() {
        return None;
    }
    if prop.starts_with("--") {
        return Some(css_core::serialize::to_css(v).trim().to_string());
    }
    if has_var(v) {
        return Some(css_core::serialize::to_css(v).trim().to_string());
    }
    if let [CV::Token(Token::Ident(s))] = v {
        let l = s.to_ascii_lowercase();
        if CSS_WIDE.contains(&l.as_str()) {
            return Some(l);
        }
    }
    if is_color_prop(prop) {
        return normalize_color(v);
    }
    if is_length_prop(prop) {
        let parts: Vec<&CV> = v.iter().filter(|c| !c.is_whitespace()).collect();
        if parts.len() != 1 {
            return None;
        }
        return normalize_length_token(prop, parts[0]);
    }
    match prop {
        "opacity" | "flex-grow" | "flex-shrink" | "z-index" | "order" | "orphans" | "widows" => {
            if let [one] = v {
                return match one {
                    CV::Token(Token::Number(n)) => {
                        let mut s = String::new();
                        css_core::serialize::number(n, &mut s);
                        Some(s)
                    }
                    CV::Token(Token::Percentage(n)) if prop == "opacity" => {
                        let mut s = String::new();
                        css_core::serialize::number_f64(n.value / 100.0, &mut s);
                        Some(s)
                    }
                    CV::Token(Token::Ident(i)) if prop == "z-index" && i.eq_ignore_ascii_case("auto") => Some("auto".into()),
                    CV::Function(n, _) if css_core::values::is_math_function(&n.to_ascii_lowercase()) => {
                        Some(serialize_generic(prop, v))
                    }
                    _ => None,
                };
            }
            return None;
        }
        "line-height" => {
            if let [one] = v {
                return match one {
                    CV::Token(Token::Number(n)) => {
                        let mut s = String::new();
                        css_core::serialize::number(n, &mut s);
                        Some(s)
                    }
                    CV::Token(Token::Ident(i)) if i.eq_ignore_ascii_case("normal") => Some("normal".into()),
                    other => normalize_length_token("width", other).filter(|x| x != "auto"),
                };
            }
            return None;
        }
        _ => {}
    }
    Some(serialize_generic(prop, v))
}

// =================================================================================================
// Shorthands
// =================================================================================================

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];
const BORDER_IMAGE: [&str; 5] =
    ["border-image-source", "border-image-slice", "border-image-width", "border-image-outset", "border-image-repeat"];

/// The longhands of a shorthand this binding expands.
fn longhands(sh: &str) -> Option<Vec<String>> {
    SHORTHANDS.iter().find(|(s, _)| *s == sh).map(|(_, ls)| ls.iter().map(|l| l.to_string()).collect())
}

fn bg_initial(p: &str) -> &'static str {
    match p {
        "background-image" => "none",
        "background-position-x" | "background-position-y" => "0%",
        "background-size" => "auto",
        "background-repeat" => "repeat",
        "background-attachment" => "scroll",
        "background-origin" => "padding-box",
        "background-clip" => "border-box",
        _ => "transparent",
    }
}

fn split_values(v: &[CV]) -> Vec<CV> {
    trim(v).iter().filter(|c| !c.is_whitespace()).cloned().collect()
}

fn four(vals: &[String]) -> Option<[String; 4]> {
    match vals.len() {
        1 => Some([vals[0].clone(), vals[0].clone(), vals[0].clone(), vals[0].clone()]),
        2 => Some([vals[0].clone(), vals[1].clone(), vals[0].clone(), vals[1].clone()]),
        3 => Some([vals[0].clone(), vals[1].clone(), vals[2].clone(), vals[1].clone()]),
        4 => Some([vals[0].clone(), vals[1].clone(), vals[2].clone(), vals[3].clone()]),
        _ => None,
    }
}

const BORDER_STYLES: &[&str] = &["none", "hidden", "dotted", "dashed", "solid", "double", "groove", "ridge", "inset", "outset", "auto"];

/// `<line-width> || <line-style> || <color>` (border sides, outline): (width, style, color).
fn parse_border_side(v: &[CV], width_prop: &str) -> Option<(String, String, String)> {
    let (mut w, mut st, mut c) = (None, None, None);
    for cv in split_values(v) {
        if let Some(i) = ident_of(&cv) {
            let l = i.to_ascii_lowercase();
            if BORDER_STYLES.contains(&l.as_str()) && st.is_none() {
                st = Some(l);
                continue;
            }
        }
        if w.is_none() {
            if let Some(x) = normalize_length_token(width_prop, &cv) {
                w = Some(x);
                continue;
            }
        }
        if c.is_none() {
            if let Some(x) = normalize_color(std::slice::from_ref(&cv)) {
                c = Some(x);
                continue;
            }
        }
        return None;
    }
    if w.is_none() && st.is_none() && c.is_none() {
        return None;
    }
    Some((w.unwrap_or_else(|| "medium".into()), st.unwrap_or_else(|| "none".into()), c.unwrap_or_else(|| "currentcolor".into())))
}

/// Expands `prop: value` into longhand declarations; `Ok(None)` stores it opaquely (unknown
/// shorthand or longhand); `Err` rejects an invalid value.
fn expand(prop: &str, v: &[CV]) -> Result<Vec<(String, String)>, ()> {
    let tv = trim(v);
    if let [CV::Token(Token::Ident(s))] = tv {
        let l = s.to_ascii_lowercase();
        if CSS_WIDE.contains(&l.as_str()) {
            return Ok(match longhands(prop) {
                Some(ls) => ls.into_iter().map(|p| (p, l.clone())).collect(),
                None => vec![(prop.to_string(), l)],
            });
        }
    }
    if has_var(tv) {
        return Ok(vec![(prop.to_string(), css_core::serialize::to_css(tv).trim().to_string())]);
    }
    match prop {
        "margin" | "padding" | "inset" | "border-width" => {
            let lp = match prop {
                "margin" => "margin-top",
                "padding" => "padding-top",
                "inset" => "top",
                _ => "border-top-width",
            };
            plain_expand(prop, plain_n(prop).ok_or(())?, tv, |c| normalize_length_token(lp, c))
        }
        "border-style" => plain_expand(prop, plain_n(prop).ok_or(())?, tv, |c| ident_of(c).map(|i| i.to_ascii_lowercase()).filter(|i| BORDER_STYLES.contains(&i.as_str()))),
        "border-color" => plain_expand(prop, plain_n(prop).ok_or(())?, tv, |c| normalize_color(std::slice::from_ref(c))),
        "border-top" | "border-right" | "border-bottom" | "border-left" | "border" => {
            let (w, s, c) = parse_border_side(v, "border-top-width").ok_or(())?;
            let sides: Vec<&str> = if prop == "border" { SIDES.to_vec() } else { vec![&prop[7..]] };
            let mut out = Vec::new();
            for k in ["width", "style", "color"] {
                for sd in &sides {
                    let val = match k {
                        "width" => w.clone(),
                        "style" => s.clone(),
                        _ => c.clone(),
                    };
                    out.push((format!("border-{sd}-{k}"), val));
                }
            }
            if prop == "border" {
                for (b, v) in BORDER_IMAGE.iter().zip(BORDER_IMAGE_INITIAL) {
                    out.push((b.to_string(), v.to_string()));
                }
            }
            Ok(out)
        }
        "outline" => {
            let (w, s, c) = parse_border_side(v, "outline-width").ok_or(())?;
            Ok(vec![("outline-color".into(), c), ("outline-style".into(), s), ("outline-width".into(), w)])
        }
        "gap" => plain_expand(prop, plain_n(prop).ok_or(())?, tv, |c| normalize_length_token("row-gap", c)),
        "overflow" => plain_expand(prop, plain_n(prop).ok_or(())?, tv, |c| ident_of(c).map(|i| i.to_ascii_lowercase()).filter(|x| matches!(x.as_str(), "visible" | "hidden" | "clip" | "scroll" | "auto" | "overlay"))),
        "overscroll-behavior" => plain_expand(prop, plain_n(prop).ok_or(())?, tv, |c| ident_of(c).map(|i| i.to_ascii_lowercase()).filter(|x| matches!(x.as_str(), "auto" | "contain" | "none"))), // AETHERINPUTKEYPATH (SR1296): css-overscroll-1 §3, one or two keywords
        "place-content" | "place-items" | "place-self" | "align-content" | "justify-content" | "align-items" | "justify-items" | "align-self" | "justify-self" => alignment_expand(prop, tv),
        "flex" => {
            let parts = split_values(v);
            let num_of = |c: &CV| match c {
                CV::Token(Token::Number(n)) => {
                    let mut s = String::new();
                    css_core::serialize::number(n, &mut s);
                    Some(s)
                }
                _ => None,
            };
            let (g, sh, b) = match parts.as_slice() {
                [one] => match ident_of(one).map(|i| i.to_ascii_lowercase()).as_deref() {
                    Some("none") => ("0".to_string(), "0".to_string(), "auto".to_string()),
                    Some("auto") => ("1".into(), "1".into(), "auto".into()),
                    _ => match num_of(one) {
                        Some(n) => (n, "1".into(), "0%".into()),
                        None => ("1".into(), "1".into(), normalize_length_token("flex-basis", one).ok_or(())?),
                    },
                },
                [a, b2] => match (num_of(a), num_of(b2)) {
                    (Some(x), Some(y)) => (x, y, "0%".into()),
                    (Some(x), None) => (x, "1".into(), normalize_length_token("flex-basis", b2).ok_or(())?),
                    _ => return Err(()),
                },
                [a, b2, c] => (num_of(a).ok_or(())?, num_of(b2).ok_or(())?, normalize_length_token("flex-basis", c).ok_or(())?),
                _ => return Err(()),
            };
            Ok(vec![("flex-grow".into(), g), ("flex-shrink".into(), sh), ("flex-basis".into(), b)])
        }
        "border-top-left-radius" | "border-top-right-radius" | "border-bottom-right-radius" | "border-bottom-left-radius" => radius_corner(prop, tv).map(|x| vec![(prop.to_string(), x)]).ok_or(()), "border-radius" => { // SR1186: a corner is 1-2 radii (`h` or `h v`)
            if tv.iter().any(|c| matches!(c, CV::Token(Token::Delim('/')))) { return radius_expand(prop, tv); } // SR1186: `h{1,4} / v{1,4}` expands to four `h v` corners
            plain_expand(prop, plain_n(prop).ok_or(())?, tv, |c| normalize_length_token("border-top-left-radius", c))
        }
        "background" => match normalize_color(tv) {
            Some(c) => Ok(longhands("background")
                .unwrap()
                .into_iter()
                .map(|p| {
                    let val = if p == "background-color" { c.clone() } else { bg_initial(&p).to_string() };
                    (p, val)
                })
                .collect()),
            None => Ok(vec![(prop.to_string(), serialize_generic(prop, v))]),
        },
        "font-synthesis" | "font-synthesis-weight" | "font-synthesis-style" | "font-synthesis-small-caps" | "font-synthesis-position" => {
            let (w, s, c, p) = layout_core::css::parse_font_synthesis(prop, &css_core::serialize::to_css(tv)).ok_or(())?;
            let kw = |b: bool| (if b { "auto" } else { "none" }).to_string();
            Ok([("font-synthesis-weight", w), ("font-synthesis-style", s), ("font-synthesis-small-caps", c), ("font-synthesis-position", p)].into_iter().filter_map(|(p, b)| Some((p.to_string(), kw(b?)))).collect())
        }
        "text-decoration" => text_decoration_expand(v),
        "border-image" => expand_border_image(v).map(Vec::from),
        "word-wrap" => normalize_value("overflow-wrap", v).map(|x| vec![("overflow-wrap".into(), x)]).ok_or(()),
        _ => normalize_value(prop, v).map(|x| vec![(prop.to_string(), x)]).ok_or(()),
    }
}

/// The shorthands that may stand for longhand `p` in serialization, in preference order.
fn shorthands_of(p: &str) -> Vec<&'static str> {
    SHORTHANDS.iter().filter(|(_, ls)| ls.contains(&p)).map(|(sh, _)| *sh).collect()
}

fn four_serialize(v: [&str; 4]) -> String {
    let [t, r, b, l] = v;
    if t == r && r == b && b == l {
        t.to_string()
    } else if t == b && r == l {
        format!("{t} {r}")
    } else if r == l {
        format!("{t} {r} {b}")
    } else {
        format!("{t} {r} {b} {l}")
    }
}

/// Serializes shorthand `sh` from the block when every longhand is present with one priority.
fn serialize_shorthand(block: &Block, sh: &str) -> Option<(String, bool)> {
    let ls = longhands(sh)?;
    let mut vals = Vec::new();
    let mut imp = None;
    for l in &ls {
        let d = block.decls.iter().find(|d| d.name == *l)?;
        if imp.is_some_and(|i| i != d.important) {
            return None;
        }
        imp = Some(d.important);
        vals.push(d.value.as_str());
    }
    let important = imp.unwrap_or(false);
    // CSS-wide keyword: all longhands equal.
    if CSS_WIDE.contains(&vals[0]) {
        return vals.iter().all(|v| *v == vals[0]).then(|| (vals[0].to_string(), important));
    }
    // `border` serializes only while its border-image part is still the reset value.
    let checked = if sh == "border" {
        if !vals[12..].iter().zip(BORDER_IMAGE_INITIAL).all(|(v, i)| *v == "initial" || *v == i) {
            return None;
        }
        &vals[..12]
    } else {
        &vals[..]
    };
    if checked.iter().any(|v| CSS_WIDE.contains(v)) {
        return None;
    }
    let side = |w: &str, s: &str, c: &str| {
        let mut parts = Vec::new();
        if w != "medium" {
            parts.push(w);
        }
        if s != "none" {
            parts.push(s);
        }
        if c != "currentcolor" {
            parts.push(c);
        }
        if parts.is_empty() {
            "none".to_string()
        } else {
            parts.join(" ")
        }
    };
    if sh == "border-radius" { return radius_serialize(&vals).map(|v| (v, important)); } if let Some(&(_, n)) = PLAIN_N.iter().find(|(s, _)| *s == sh) { return Some((plain_serialize(n, &vals), important)); }
    let s = match sh {
        "border-top" | "border-right" | "border-bottom" | "border-left" => side(vals[0], vals[1], vals[2]),
        "border" => {
            // widths 0..4, styles 4..8, colors 8..12
            let same = |a: usize| vals[a] == vals[a + 1] && vals[a] == vals[a + 2] && vals[a] == vals[a + 3];
            if !(same(0) && same(4) && same(8)) {
                return None;
            }
            side(vals[0], vals[4], vals[8])
        }
        "flex" => format!("{} {} {}", vals[0], vals[1], vals[2]),
        "font-synthesis" => font_synthesis_words(&vals)?,
        "outline" => side(vals[2], vals[1], vals[0]),
        "background" => {
            let color = vals[8];
            let rest_initial = ls.iter().zip(vals.iter()).take(8).all(|(l, v)| bg_initial(l) == *v);
            if !rest_initial {
                return None;
            }
            if color == "transparent" { "none".to_string() } else { color.to_string() }
        }
        "text-decoration" => text_decoration_serialize(&vals),
        "border-image" => border_image_serialize(&vals)?,
        _ => return None,
    };
    Some((s, important))
}

// =================================================================================================
// Declaration blocks
// =================================================================================================

#[derive(Clone, Debug)]
pub struct Decl {
    pub name: String,
    pub value: String,
    pub important: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Block {
    pub decls: Vec<Decl>,
}

impl Block {
    /// Parses a declaration list (a `style` attribute); invalid declarations are dropped, later ones win.
    pub fn parse(text: &str) -> Block {
        let mut b = Block::default();
        for d in css_core::stylesheet::parse_style_attribute(text) {
            let name = if d.name.starts_with("--") { d.name.clone() } else { d.name.to_ascii_lowercase() };
            b.set(&name, &d.value, d.important);
        }
        b
    }

    /// CSSOM "set a CSS declaration" (expanding shorthands). Returns false for an invalid value.
    pub fn set(&mut self, name: &str, value: &[CV], important: bool) -> bool {
        let Ok(pairs) = expand(name, value) else { return false };
        for (n, v) in pairs {
            match self.decls.iter_mut().find(|d| d.name == n) {
                Some(d) => {
                    d.value = v;
                    d.important = important;
                }
                None => self.decls.push(Decl { name: n, value: v, important }),
            }
        }
        true
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let targets: Vec<String> = longhands(name).unwrap_or_else(|| vec![name.to_string()]);
        let before = self.decls.len();
        self.decls.retain(|d| !targets.contains(&d.name) && d.name != name);
        self.decls.len() != before
    }

    /// getPropertyValue: a longhand's value, or a shorthand's serialization.
    pub fn get(&self, name: &str) -> String {
        if let Some(d) = self.decls.iter().find(|d| d.name == name) {
            return d.value.clone();
        }
        if longhands(name).is_some() {
            return serialize_shorthand(self, name).map(|x| x.0).unwrap_or_default();
        }
        String::new()
    }

    pub fn priority(&self, name: &str) -> bool {
        if let Some(d) = self.decls.iter().find(|d| d.name == name) {
            return d.important;
        }
        if longhands(name).is_some() {
            return serialize_shorthand(self, name).is_some_and(|x| x.1);
        }
        false
    }

    /// CSSOM "serialize a CSS declaration block" (shorthands recomposed at their first longhand).
    pub fn serialize(&self) -> String {
        let mut out: Vec<String> = Vec::new();
        let mut done: Vec<String> = Vec::new();
        for d in &self.decls {
            if done.contains(&d.name) {
                continue;
            }
            let mut emitted = false;
            for sh in shorthands_of(&d.name) {
                if let Some((v, imp)) = serialize_shorthand(self, sh) {
                    out.push(format!("{sh}: {v}{};", if imp { " !important" } else { "" }));
                    done.extend(longhands(sh).unwrap());
                    emitted = true;
                    break;
                }
            }
            if !emitted {
                out.push(format!("{}: {}{};", d.name, d.value, if d.important { " !important" } else { "" }));
                done.push(d.name.clone());
            }
        }
        out.join(" ")
    }
}

/// The inline declaration block of `el`.
pub fn inline_block(el: usize) -> Block {
    Block::parse(&attr_value(el, "style").unwrap_or_default())
}

fn store_block(vm: &mut Vm, el: usize, b: &Block) {
    set_attr(vm, el, "style", &b.serialize());
}

/// Maps an attribute name used on CSSStyleDeclaration (camel, webkit-cased, dashed) to a property.
fn prop_from_attr(name: &str) -> String {
    if name == "cssFloat" {
        return "float".into();
    }
    if name.contains('-') || name.starts_with("--") {
        return name.to_ascii_lowercase();
    }
    let mut out = String::new();
    let (name, prefix) = match name.strip_prefix("webkit") {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_uppercase()) => (rest, "-webkit-"),
        _ => (name, ""),
    };
    out.push_str(prefix);
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

// =================================================================================================
// CSSStyleDeclaration natives
// =================================================================================================

enum Decl_ {
    Inline(usize),
    Computed(usize),
}

fn this_decl(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Decl_> {
    if let Some(o) = this_tagged(vm, &ctx.this, T_STYLE) {
        return Ok(Decl_::Inline(slot_num(vm, o, 0) as usize));
    }
    if let Some(o) = this_tagged(vm, &ctx.this, T_COMPSTYLE) {
        return Ok(Decl_::Computed(slot_num(vm, o, 0) as usize));
    }
    vm.throw_type("Illegal invocation")
}

fn read_prop(d: &Decl_, prop: &str) -> String {
    match d {
        Decl_::Inline(el) => inline_block(*el).get(prop),
        Decl_::Computed(el) => computed_value(*el, prop),
    }
}

fn write_prop(vm: &mut Vm, d: &Decl_, prop: &str, value: &str, important: bool) -> JsResult<()> {
    let Decl_::Inline(el) = d else {
        return throw_dom(vm, "NoModificationAllowedError", &format!("Failed to set the '{prop}' property on 'CSSStyleDeclaration': These styles are computed, and therefore the '{prop}' property is read-only."));
    };
    let mut b = inline_block(*el);
    if value.trim().is_empty() {
        b.remove(prop);
    } else {
        let cvs = css_core::parser::parse_component_values(value);
        if !b.set(prop, &cvs, important) {
            return Ok(()); // invalid values are ignored
        }
    }
    store_block(vm, *el, &b);
    Ok(())
}

fn prop_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_decl(vm, ctx)?;
    let prop = prop_from_attr(&callee_str(vm, ctx));
    Ok(s(&read_prop(&d, &prop)))
}

fn prop_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_decl(vm, ctx)?;
    let prop = prop_from_attr(&callee_str(vm, ctx));
    let v = string_null_empty(vm, &arg(vm, ctx, 0))?;
    write_prop(vm, &d, &prop, &v, false)?;
    Ok(Value::Undefined)
}

fn get_property_value(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_decl(vm, ctx)?;
    need(vm, ctx, 1, "CSSStyleDeclaration", "getPropertyValue")?;
    let p = string(vm, &arg(vm, ctx, 0))?;
    let p = if p.starts_with("--") { p } else { p.to_ascii_lowercase() };
    Ok(s(&read_prop(&d, &p)))
}

fn get_property_priority(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_decl(vm, ctx)?;
    need(vm, ctx, 1, "CSSStyleDeclaration", "getPropertyPriority")?;
    let p = string(vm, &arg(vm, ctx, 0))?.to_ascii_lowercase();
    Ok(s(match d {
        Decl_::Inline(el) if inline_block(el).priority(&p) => "important",
        _ => "",
    }))
}

fn set_property(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_decl(vm, ctx)?;
    need(vm, ctx, 2, "CSSStyleDeclaration", "setProperty")?;
    let p = string(vm, &arg(vm, ctx, 0))?;
    let p = if p.starts_with("--") { p } else { p.to_ascii_lowercase() };
    let v = string_null_empty(vm, &arg(vm, ctx, 1))?;
    let prio = arg(vm, ctx, 2);
    let prio = if prio.is_undefined() { String::new() } else { string(vm, &prio)? };
    if !prio.is_empty() && !prio.eq_ignore_ascii_case("important") {
        return Ok(Value::Undefined);
    }
    write_prop(vm, &d, &p, &v, !prio.is_empty())?;
    Ok(Value::Undefined)
}

fn remove_property(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_decl(vm, ctx)?;
    need(vm, ctx, 1, "CSSStyleDeclaration", "removeProperty")?;
    let p = string(vm, &arg(vm, ctx, 0))?;
    let p = if p.starts_with("--") { p } else { p.to_ascii_lowercase() };
    let Decl_::Inline(el) = d else {
        return throw_dom(vm, "NoModificationAllowedError", "These styles are computed, and therefore read-only.");
    };
    let mut b = inline_block(el);
    let old = b.get(&p);
    if b.remove(&p) {
        store_block(vm, el, &b);
    }
    Ok(s(&old))
}

fn css_text_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_decl(vm, ctx)?;
    Ok(s(&match d {
        Decl_::Inline(el) => inline_block(el).serialize(),
        Decl_::Computed(_) => String::new(),
    }))
}

fn css_text_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_decl(vm, ctx)?;
    let v = string_null_empty(vm, &arg(vm, ctx, 0))?;
    let Decl_::Inline(el) = d else {
        return throw_dom(vm, "NoModificationAllowedError", "These styles are computed, and therefore read-only.");
    };
    let b = Block::parse(&v);
    store_block(vm, el, &b);
    Ok(Value::Undefined)
}

fn decl_length(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_decl(vm, ctx)?;
    Ok(num(match d {
        Decl_::Inline(el) => inline_block(el).decls.len(),
        Decl_::Computed(_) => crate::css::REPORT_PROPS.len(),
    } as f64))
}

fn decl_item(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_decl(vm, ctx)?;
    need(vm, ctx, 1, "CSSStyleDeclaration", "item")?;
    let i = unsigned_long(vm, &arg(vm, ctx, 0))? as usize;
    Ok(s(&match d {
        Decl_::Inline(el) => inline_block(el).decls.get(i).map(|d| d.name.clone()).unwrap_or_default(),
        Decl_::Computed(_) => crate::css::REPORT_PROPS.get(i).map(|x| x.to_string()).unwrap_or_default(),
    }))
}

fn parent_rule(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    this_decl(vm, ctx)?;
    Ok(Value::Null)
}

/// `element.style` ([SameObject], [PutForwards=cssText]).
fn style_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(dom::cached(vm, el, dom::SO_STYLE, |vm| {
        let p = iface("CSSStyleDeclaration").unwrap().proto;
        host_obj(vm, p, T_STYLE, vec![num(el as f64)])
    }))
}

fn style_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string_null_empty(vm, &arg(vm, ctx, 0))?;
    let b = Block::parse(&v);
    store_block(vm, el, &b);
    Ok(Value::Undefined)
}

/// `getComputedStyle(element, pseudo)`.
pub fn get_computed_style(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    need(vm, ctx, 1, "Window", "getComputedStyle")?;
    let v = arg(vm, ctx, 0);
    let el = match dom::node_of(vm, &v) {
        Some(n) if dom::kind(n) == dom::NK::Element => n,
        _ => return vm.throw_type("Failed to execute 'getComputedStyle' on 'Window': parameter 1 is not of type 'Element'."),
    };
    let p = iface("CSSStyleDeclaration").unwrap().proto;
    Ok(Value::Object(host_obj(vm, p, T_COMPSTYLE, vec![num(el as f64)])))
}

// =================================================================================================
// Layout flush and computed values
// =================================================================================================

/// The page's stylesheets as the loader applies them: the document's `<style>` elements (now, in
/// tree order) then the external sheets.
pub(crate) fn current_sheets() -> Vec<String> {
    let mut sheets: Vec<String> = style_element_sheets(&dom::node_ref(dom::main_doc())); // AETHERSTYLEELEMENTSCRIPTINSERTED (SR1240): the one collector (tail block)
    sheets.extend(page(|p| p.external_css.clone()));
    sheets
}

pub(super) struct Flushed {
    version: u64,
    tree: crate::layout::LayoutTree,
    report: HashMap<NodeId, [String; crate::css::REPORT_COLS]>,
    boxes: HashMap<NodeId, Vec<(f32, f32, f32, f32)>>,
    /// AETHERFIT2 (SR191): every element in a `position: fixed` box's subtree, with the axes `LayoutTree::fixed_at`
    /// pins to the viewport — its rects do not move with the scroll on those axes (applied at read time,
    /// [`client_rect`]: this cache is keyed by DOM version, not by scroll).
    pinned: HashMap<NodeId, (bool, bool)>,
    /// AETHERCSSOMBOUNDINGSTICKY (SR1144): every element in a `position: sticky` box's subtree, with the box that moves it
    /// (SR1173: its own box, or its IFC's) and that box's parent document origin — the box's hold for the current scroll is
    /// applied at read time ([`client_rect`] through `layout_core::scroll::sticky_shift`), like `pinned`.
    held: HashMap<NodeId, (taffy::NodeId, (f32, f32))>,
    /// AETHERCSSOMNESTEDSCROLLERRECTS (SR1154): every element inside a scroll container, with its scroll-container ancestor
    /// elements (outermost first) — their CURRENT offsets are subtracted at read time ([`client_rect`]), like `pinned`.
    scrolled: HashMap<NodeId, Vec<NodeId>>, extent: std::cell::RefCell<HashMap<taffy::NodeId, (f32, f32)>>, // AETHERCSSOMSCROLLEXTENT (SR1275): per-flush memo of [`scroll_extent_of`]
    tids: HashMap<NodeId, taffy::NodeId>, any_tf: bool, // AETHERHITRECTTRANSFORM (SR1266): each element's taffy node, and whether any box carries a transform (built once per flush)
}

thread_local! {
    static FLUSHED: std::cell::RefCell<Option<Flushed>> = const { std::cell::RefCell::new(None) };
}

pub fn reset() {
    FLUSHED.with(|f| *f.borrow_mut() = None);
    CASCADED.with(|c| *c.borrow_mut() = None);
}

/// Runs `f` over an up-to-date layout of the main document (rebuilt when the DOM changed).
fn with_layout<R>(f: impl FnOnce(&Flushed) -> R) -> R {
    let version = page(|p| p.version);
    let cached = FLUSHED.with(|c| c.borrow_mut().take());
    let flushed = match cached {
        Some(c) if c.version == version => c,
        _ => {
            let (w, h) = page(|p| p.viewport);
            let doc = dom::node_ref(dom::main_doc());
            let sheets = current_sheets();
            let mut tree = crate::layout::build_tree(&doc, w, h);
            crate::css::apply_stylesheets(&mut tree, &sheets);
            let report = crate::css::computed_report(&tree);
            let (boxes, pinned, held, scrolled) = element_boxes(&tree);
            Flushed { version, tids: element_tids(&tree), any_tf: any_transform(&tree), tree, report, boxes, pinned, held, scrolled, extent: Default::default() } // AETHERCSSOMSCROLLEXTENT (SR1275): the extent memo starts empty per flush
        }
    };
    let mut flushed = flushed; flushed_live_scroll(&mut flushed); let r = f(&flushed); // AETHERCSSOMBOUNDINGSTICKYNESTED (SR1173): the hold reads the live panel offsets
    FLUSHED.with(|c| *c.borrow_mut() = Some(flushed));
    r
}

/// Every element's border-box rects in document coordinates (one rect for a block-level or atomic box, one per line
/// fragment for an inline box), and AETHERFIT2 (SR191) the elements a fixed box pins to the viewport, per axis: a
/// fixed box takes its origin from `LayoutTree::fixed_at` (the one viewport-origin map the painter reads) on each
/// pinned axis, and its subtree inherits the pin.
#[allow(clippy::type_complexity)]
fn element_boxes(tree: &crate::layout::LayoutTree) -> (HashMap<NodeId, Vec<(f32, f32, f32, f32)>>, HashMap<NodeId, (bool, bool)>, HashMap<NodeId, (taffy::NodeId, (f32, f32))>, HashMap<NodeId, Vec<NodeId>>) {
    use crate::layout::inline::Frag;
    let mut out: HashMap<NodeId, Vec<(f32, f32, f32, f32)>> = HashMap::new();
    let mut pinned: HashMap<NodeId, (bool, bool)> = HashMap::new();
    let (mut held, mut hold_of) = (HashMap::new(), HashMap::new()); let (mut scrolled, mut chain_of) = (HashMap::new(), HashMap::new()); // AETHERCSSOMBOUNDINGSTICKY (SR1144)
    let mut work: Vec<(taffy::NodeId, f32, f32, (bool, bool))> = vec![(tree.root_node, 0.0, 0.0, (false, false))];
    let elem_of = |t: taffy::NodeId| tree.node_map.get(&t).filter(|n| n.is_element()).map(|n| n.id());
    // The root's own location.
    if let Ok(l) = tree.taffy.layout(tree.root_node) {
        work[0] = (tree.root_node, l.location.x, l.location.y, (false, false));
    }
    while let Some((t, mut x, mut y, mut pin)) = work.pop() {
        let Ok(l) = tree.taffy.layout(t) else { continue };
        let hold = sticky_hold(tree, t, x, y, l, pin, tree.fixed_at.contains_key(&t), &mut hold_of); let chain = scroller_chain(tree, t, tree.fixed_at.contains_key(&t), &mut chain_of); // AETHERCSSOMBOUNDINGSTICKY (SR1144): before the fixed origin replaces (x, y)
        if let Some(&(fx, fy)) = tree.fixed_at.get(&t) {
            if let Some(fx) = fx {
                x = fx;
                pin.0 = true;
            }
            if let Some(fy) = fy {
                y = fy;
                pin.1 = true;
            }
        }
        if let Some(id) = elem_of(t) {
            out.entry(id).or_default().push((x, y, l.size.width, l.size.height));
            if let Some(hd) = hold { held.insert(id, hd); } if !chain.is_empty() { scrolled.insert(id, chain.clone()); }
            if pin != (false, false) {
                pinned.insert(id, pin);
            }
        }
        if let Some(il) = tree.inline.get(&t) {
            let cx = x + l.border.left + l.padding.left;
            let cy = y + l.border.top + l.padding.top;
            for fr in &il.frags {
                match fr {
                    Frag::Box { node, x: fx, y: fy, w, h, .. } => {
                        if let Some(id) = elem_of(*node) {
                            out.entry(id).or_default().push((cx + fx, cy + fy, *w, *h));
                            if let Some(hd) = hold { held.insert(id, hd); } if let Some(c) = chain_of.get(&t) { scrolled.insert(id, c.clone()); }
                            if pin != (false, false) {
                                pinned.insert(id, pin);
                            }
                        }
                    }
                    Frag::Atomic { node, x: fx, y: fy } => work.push((*node, cx + fx, cy + fy, pin)),
                    Frag::Text { .. } => {}
                }
            }
            // Out-of-flow children are still placed by taffy against the root.
            for c in tree.taffy.children(t).unwrap_or_default() {
                if matches!(tree.paint_map.get(&c).and_then(|p| p.position_kind), Some(2 | 3)) {
                    if let Ok(cl) = tree.taffy.layout(c) {
                        work.push((c, x + cl.location.x, y + cl.location.y, pin));
                    }
                }
            }
        } else {
            for c in tree.taffy.children(t).unwrap_or_default() {
                if let Ok(cl) = tree.taffy.layout(c) {
                    let cs = layout_core::col_shift(tree, c); work.push((c, x + cl.location.x + cs.0, y + cl.location.y + cs.1, pin));
                }
            }
        }
    }
    (out, pinned, held, scrolled)
}

/// AETHERFIT2 (SR191): a document-space rect of element `id` in viewport coordinates — the scroll is subtracted
/// only on the axes a fixed box does not pin (CSS 2.2 §9.6.1: a fixed box does not move when the document scrolls).
/// The one conversion: [`client_rects`] and [`hit_test`] both read it.
fn client_rect(f: &Flushed, id: NodeId, r: (f32, f32, f32, f32), scroll: (f64, f64)) -> (f64, f64, f64, f64) {
    let (px, py) = f.pinned.get(&id).copied().unwrap_or((false, false));
    let (x, y, w, h) = rect_transformed(f, id, r); // AETHERHITRECTTRANSFORM (SR1266): the transformed box's bounding box
    let (x, y) = scroller_shifted(f, id, sticky_held_at(f, id, x, y, scroll));
    (x as f64 - if px { 0.0 } else { scroll.0 }, y as f64 - if py { 0.0 } else { scroll.1 }, w as f64, h as f64)
}

/// The border-box rects of element `el` in viewport coordinates.
pub fn client_rects(el: usize) -> Vec<(f64, f64, f64, f64)> {
    let scroll = page(|p| p.scroll);
    with_layout(|f| {
        f.boxes
            .get(&NodeId(el))
            .map(|v| v.iter().map(|r| client_rect(f, NodeId(el), *r, scroll)).collect())
            .unwrap_or_default()
    })
}

pub(super) fn union_of(rects: Vec<(f64, f64, f64, f64)>) -> (f64, f64, f64, f64) { // AETHERRANGERECTSCARETPOINT (SR1284): bounding's union, shared with Range.getBoundingClientRect ([`bounding`] at the tail)
    let rects: Vec<_> = if rects.len() > 1 { rects.into_iter().filter(|r| r.2 > 0.0 || r.3 > 0.0).collect() } else { rects };
    if rects.is_empty() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let x0 = rects.iter().map(|r| r.0).fold(f64::INFINITY, f64::min);
    let y0 = rects.iter().map(|r| r.1).fold(f64::INFINITY, f64::min);
    let x1 = rects.iter().map(|r| r.0 + r.2).fold(f64::NEG_INFINITY, f64::max);
    let y1 = rects.iter().map(|r| r.1 + r.3).fold(f64::NEG_INFINITY, f64::max);
    (x0, y0, x1 - x0, y1 - y0)
}

/// Initial values for the properties `computed_report` does not cover (CSS specs' initial values,
/// serialized as Chromium's getComputedStyle does).
fn initial_value(p: &str) -> &'static str {
    match p {
        "opacity" => "1",
        "z-index" | "width" | "height" | "top" | "left" | "right" | "bottom" | "flex-basis" | "cursor" => "auto",
        "float" | "clear" | "transform" | "box-shadow" | "text-shadow" | "max-width" | "max-height" | "filter"
        | "animation-name" | "text-transform" | "background-image" | "list-style-image" => "none",
        "overflow-x" | "overflow-y" => "visible",
        "overscroll-behavior-x" | "overscroll-behavior-y" => "auto", // AETHERINPUTKEYPATH (SR1296)
        "box-sizing" => "content-box",
        "vertical-align" => "baseline",
        "background-repeat" => "repeat",
        "flex-wrap" => "nowrap",
        "flex-grow" | "order" => "0",
        "flex-shrink" => "1",
        "justify-content" | "align-content" | "align-items" | "align-self" | "justify-items" | "justify-self" => "normal",
        "direction" => "ltr", "unicode-bidi" => "normal",
        "pointer-events" => "auto",
        "fill" => "rgb(0, 0, 0)", "stroke" => "none", "stroke-width" => "1px", // AETHERSVGDOMGEOMETRY (SR1297): SVG 2 §13 initial values
        "letter-spacing" | "word-spacing" | "row-gap" | "column-gap" => "normal",
        "font-synthesis-weight" | "font-synthesis-style" | "font-synthesis-small-caps" => "auto", "font-synthesis-position" => "none", "font-variant" | "font-variant-caps" => "normal",
        "min-width" | "min-height" | "border-top-left-radius" | "border-top-right-radius" | "border-bottom-right-radius" | "border-bottom-left-radius" => "0px",
        "margin-top" | "margin-right" | "margin-bottom" | "margin-left" | "padding-top" | "padding-right" | "padding-bottom" | "padding-left" => "0px",
        "border-top-width" | "border-right-width" | "border-bottom-width" | "border-left-width" => "0px",
        "border-top-style" | "border-right-style" | "border-bottom-style" | "border-left-style" => "none",
        _ => "",
    }
}

/// A computed value: AETHERSTYLE's report for its 20 properties, else the inline value, else the
/// initial value (ledgered — no number is invented for a property Aether does not compute).
pub fn computed_value(el: usize, prop: &str) -> String {
    // An element that is not in the document has no computed style: every property reads "" (CSSOM
    // §9 "getComputedStyle": the declarations are empty when the element is not connected).
    if !dom::is_connected(el) {
        return String::new();
    }
    if let Some(i) = crate::css::REPORT_PROPS.iter().position(|p| *p == prop || (prop == "text-align-all" && *p == "text-align")) { // AETHERTEXTALIGNALL (SR1185): text-align-all reads the text-align column (one store)
        let v = with_layout(|f| f.report.get(&NodeId(el)).map(|r| r[i].clone()));
        // An element without a box (detached, display:none ancestor) reports what the report says
        // for missing elements: display none, the rest from its own declared/initial values.
        if let Some(v) = v {
            return v;
        }
        if prop == "display" {
            return "none".into();
        }
    }
    if prop == "font-stretch" { return font_stretch_computed(el); } // AETHERRANGERECTSCARETPOINT (SR1284): the percentage, as Chromium computes it
    if report_covered(prop) { if let Some(s) = shorthand_computed(el, prop) { return s; } } if prop == "caption-side" { return caption_side_computed(el); } if prop == "font-synthesis" { return font_synthesis_computed(el); } if prop == "font-variant-caps" { return font_variant_caps_computed(el); } if prop == "text-decoration" { if let Some(v) = text_decoration_computed(el) { return v; } } if prop == "transform" { if let Some(v) = transform_computed(el).or_else(|| svg_transform_computed(el)) { return v; } } if let Some(v) = overflow_aspect_computed(el, prop) { return v; } // AETHERHITRECTTRANSFORM (SR1266): the computed matrix; AETHERLAYOUTREMAINDERS (SR1299): the overflow pair, aspect-ratio
    if matches!(prop, "width" | "height") {
        if let Some(v) = with_layout(|f| size_used(f, el, prop == "width")) { // AETHERCSSOMWIDTHHEIGHTUSED (SR1194): Blink's used size for a box (block-level or atomic inline), else the computed value below
            return format!("{}px", trim_num(v as f64));
        }
    }
    // AETHERWPT4 (SR142): the cascaded value (every author sheet and the style attribute), inherited from the parent
    // for an inherited property the element does not declare — CSSOM §9's resolved value for the properties the
    // layout report does not compute.
    if let Some(v) = crate::css::anim::applied_value(NodeId(el), prop) { return v; } if let Some(v) = cascaded_value(el, prop) {
        return if matches!(prop, "min-width" | "max-width" | "min-height" | "max-height") { minmax_computed(el, &v) } else { svg_computed(prop, v) }; // AETHERCSSOMMINMAXUSED (SR1227); AETHERSVGDOMGEOMETRY (SR1297): SVG paint values as Chromium serializes them
    }
    let inline = inline_block(el).get(prop);
    if !inline.is_empty() {
        crate::ledger::record_css(&format!("getComputedStyle-inline-not-cascaded:{prop}"));
        return inline;
    }
    crate::ledger::record_css(&format!("getComputedStyle-initial-not-cascaded:{prop}"));
    shorthand_computed(el, prop).or_else(|| (prop == "vertical-align").then(|| with_doc(|d| dom::local_name_in(d, el))).and_then(|t| if matches!(t.as_str(), "td" | "th") { Some("middle".to_string()) } else { layout_core::default_vertical_align(&t).map(|v| if v.0 == 1 { "sub" } else { "super" }.to_string()) })).unwrap_or_else(|| initial_value(prop).to_string()) // SR1207: the UA sub / super; AETHERTABLECELLFACTS (SR1294): td / th `middle` (html.css via thead / tbody / tfoot)
}

thread_local! {
    /// AETHERWPT4 (SR142): each element's cascaded declarations as a declaration block, for the DOM version they
    /// were computed at.
    static CASCADED: std::cell::RefCell<Option<(u64, HashMap<NodeId, Block>)>> = const { std::cell::RefCell::new(None) };
}

/// The cascaded value of `prop` on `el` (shorthands expanded to longhands, the cascade's last declaration of a longhand
/// winning), serialized as `element.style` serializes it; None when no author declaration sets it.
fn cascaded_declared(el: usize, prop: &str) -> Option<String> {
    let version = page(|p| p.version);
    let stale = CASCADED.with(|c| c.borrow().as_ref().map(|x| x.0) != Some(version));
    if stale {
        let (w, h) = page(|p| p.viewport);
        let sheets = current_sheets();
        let root = dom::main_doc();
        let decls = with_doc(|d| crate::css::author_declarations(d, NodeId(root), &sheets, w, h));
        let blocks: HashMap<NodeId, Block> = decls
            .into_iter()
            .map(|(id, list)| {
                let mut b = Block::default();
                for d in list {
                    let name = if d.name.starts_with("--") { d.name.clone() } else { d.name.to_ascii_lowercase() };
                    b.set(&name, &d.value, d.important);
                }
                (id, b)
            })
            .collect();
        CASCADED.with(|c| *c.borrow_mut() = Some((version, blocks)));
    }
    CASCADED.with(|c| {
        let c = c.borrow();
        let v = c.as_ref()?.1.get(&NodeId(el))?.get(prop);
        (!v.is_empty()).then_some(v)
    })
}

/// CSS Cascade 5 §7.3 (the CSS-wide keywords) and §7.2 (inheritance) over [`cascaded_declared`]: `inherit` and an
/// undeclared inherited property take the parent's computed value, `initial` the initial value, `unset` / `revert`
/// either by whether the property inherits. A value that still holds `var()` is left to the fallback path.
fn cascaded_value(el: usize, prop: &str) -> Option<String> {
    let declared = cascaded_declared(el, prop).or_else(|| svg_presentation(el, prop)); // AETHERSVGDOMGEOMETRY (SR1297): an SVG presentation attribute, below every author declaration
    let parent = || with_doc(|d| d.parent_element(NodeId(el)).map(|p| p.0)).filter(|p| with_doc(|d| d.element(NodeId(*p)).is_some()));
    let inherits = css_core::container::inherited_property(prop);
    let from_parent = || parent().map(|p| computed_value(p, prop)).filter(|v| !v.is_empty());
    let initial = || Some(initial_of(prop)).filter(|v| !v.is_empty());
    match declared.as_deref() {
        Some("inherit") => from_parent(),
        Some("initial") => initial(),
        Some("unset" | "revert" | "revert-layer") => {
            if inherits {
                from_parent()
            } else {
                initial()
            }
        }
        Some(v) if v.contains("var(") => None,
        Some(v) => Some(v.to_string()),
        None if inherits => from_parent(),
        None => None,
    }
}

fn trim_num(v: f64) -> String {
    let r = (v * 10000.0).round() / 10000.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

// =================================================================================================
// CSSOM View: DOMRect, Element/HTMLElement geometry
// =================================================================================================

fn rect_obj(vm: &mut Vm, r: (f64, f64, f64, f64), readonly: bool) -> Value {
    let p = iface(if readonly { "DOMRectReadOnly" } else { "DOMRect" }).unwrap().proto;
    Value::Object(host_obj(vm, p, T_RECT, vec![num(r.0), num(r.1), num(r.2), num(r.3)]))
}

fn this_rect(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Obj> {
    match this_tagged(vm, &ctx.this, T_RECT) {
        Some(o) => Ok(o),
        None => vm.throw_type("Illegal invocation"),
    }
}

fn rect_field(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let o = this_rect(vm, ctx)?;
    let f = callee_str(vm, ctx);
    let (x, y, w, h) = (slot_num(vm, o, 0), slot_num(vm, o, 1), slot_num(vm, o, 2), slot_num(vm, o, 3));
    let minmax = |a: f64, b: f64, max: bool| {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else if max {
            a.max(b)
        } else {
            a.min(b)
        }
    };
    Ok(num(match f.as_str() {
        "x" => x,
        "y" => y,
        "width" => w,
        "height" => h,
        "top" => minmax(y, y + h, false),
        "right" => minmax(x, x + w, true),
        "bottom" => minmax(y, y + h, true),
        "left" => minmax(x, x + w, false),
        _ => f64::NAN,
    }))
}

fn rect_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let o = this_rect(vm, ctx)?;
    let f = callee_str(vm, ctx);
    let v = vm.to_number(&arg(vm, ctx, 0))?;
    let i = match f.as_str() {
        "x" => 0,
        "y" => 1,
        "width" => 2,
        _ => 3,
    };
    set_slot(vm, o, i, num(v));
    Ok(Value::Undefined)
}

fn rect_ctor(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    if ctx.new_target.is_undefined() {
        return vm.throw_type("Failed to construct 'DOMRect': Please use the 'new' operator");
    }
    let mut v = [0.0; 4];
    for (i, slot) in v.iter_mut().enumerate() {
        let a = arg(vm, ctx, i);
        if !a.is_undefined() {
            *slot = vm.to_number(&a)?;
        }
    }
    let ro = callee_str(vm, ctx) == "ro";
    let default = iface(if ro { "DOMRectReadOnly" } else { "DOMRect" }).unwrap().proto;
    let p = proto_from_new_target(vm, &ctx.new_target, default)?;
    Ok(Value::Object(host_obj(vm, p, T_RECT, vec![num(v[0]), num(v[1]), num(v[2]), num(v[3])])))
}

fn rect_to_json(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let o = this_rect(vm, ctx)?;
    let (x, y, w, h) = (slot_num(vm, o, 0), slot_num(vm, o, 1), slot_num(vm, o, 2), slot_num(vm, o, 3));
    let out = vm.new_plain_object();
    for (k, v) in [("x", x), ("y", y), ("width", w), ("height", h), ("top", y.min(y + h)), ("right", x.max(x + w)), ("bottom", y.max(y + h)), ("left", x.min(x + w))] {
        vm.create_data_property(out, PropertyKey::from_str(k), num(v))?;
    }
    Ok(Value::Object(out))
}

fn get_bounding_client_rect(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let r = bounding(el);
    Ok(rect_obj(vm, r, false))
}

fn get_client_rects(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(rect_list(vm, client_rects(el))) // AETHERRANGERECTSCARETPOINT (SR1284): the one DOMRectList builder (Range.getClientRects too)
}

fn box_metric(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let which = callee_str(vm, ctx);
    let first = with_layout(|f| offset_held_first(f, el)); // AETHERCSSOMOFFSETTOPSTICKY (SR1149): the origin at a stuck sticky root's held place
    let Some((x, y, w, h)) = first else { return Ok(num(0.0)) };
    let (bt, bl, br, bb) = with_layout(|f| {
        // borders from the taffy layout of this element's box
        let t = f.tree.node_map.iter().find(|(_, n)| n.id() == NodeId(el)).map(|(t, _)| *t);
        t.and_then(|t| f.tree.taffy.layout(t).ok()).map(|l| (l.border.top, l.border.left, l.border.right, l.border.bottom)).unwrap_or((0.0, 0.0, 0.0, 0.0))
    });
    // AETHERFIT2 (SR191): CSSOM View §7 — the root element's clientWidth / clientHeight are the viewport's (minus
    // any scrollbar: Aether paints none), its scrollWidth / scrollHeight the viewport's scrolling area (the
    // document's extent, never smaller than the viewport).
    let is_root = with_doc(|d| d.element_children(NodeId(dom::main_doc())).next() == Some(NodeId(el)));
    if is_root && matches!(which.as_str(), "clientWidth" | "clientHeight" | "scrollWidth" | "scrollHeight") {
        let (vw, vh) = page(|p| p.viewport);
        let (vw, vh) = (vw as f64, vh as f64);
        let v = match which.as_str() {
            "clientWidth" => vw,
            "clientHeight" => vh,
            "scrollWidth" => document_extent().0.max(vw),
            _ => document_extent().1.max(vh),
        };
        return Ok(num(v.round()));
    }
    let v = match which.as_str() {
        "offsetWidth" => w,
        "offsetHeight" => h,
        "clientWidth" => w - bl - br, "scrollWidth" => scroll_extent_of(el).map_or(w - bl - br, |e| e.0), // AETHERCSSOMSCROLLEXTENT (SR1275): the scrolling area, layout_core's one extent
        "clientHeight" => h - bt - bb, "scrollHeight" => scroll_extent_of(el).map_or(h - bt - bb, |e| e.1), // AETHERCSSOMSCROLLEXTENT (SR1275)
        "clientTop" => bt,
        "clientLeft" => bl,
        // CSSOM View §7: relative to the offsetParent's padding edge, or to the initial containing
        // block when the offsetParent is the body (or there is none).
        "offsetTop" | "offsetLeft" => {
            let top = which == "offsetTop";
            let parent = offset_parent(el);
            let is_body = parent.is_some_and(|p| with_doc(|d| dom::is_html_tag(d, p, "body")));
            match parent.filter(|_| !is_body) {
                Some(p) => {
                    let pr = with_layout(|f| offset_held_first(f, p)); // AETHERCSSOMOFFSETTOPSTICKY (SR1149): the offsetParent through the same hold
                    let pb = border_of(p);
                    match pr {
                        Some(r) => {
                            if top {
                                y - r.1 - pb.0
                            } else {
                                x - r.0 - pb.1
                            }
                        }
                        None => {
                            if top {
                                y
                            } else {
                                x
                            }
                        }
                    }
                }
                None => {
                    if top {
                        y
                    } else {
                        x
                    }
                }
            }
        }
        _ => 0.0,
    };
    // CSSOM View rounds these integer-typed metrics.
    Ok(num((v as f64).round()))
}

/// (top, left) border widths of `el`'s box.
fn border_of(el: usize) -> (f32, f32) {
    with_layout(|f| {
        let t = f.tree.node_map.iter().find(|(_, n)| n.id() == NodeId(el)).map(|(t, _)| *t);
        t.and_then(|t| f.tree.taffy.layout(t).ok()).map(|l| (l.border.top, l.border.left)).unwrap_or((0.0, 0.0))
    })
}

/// CSSOM View "offsetParent": the nearest positioned ancestor, `td`/`th`/`table`, or the body.
fn offset_parent(el: usize) -> Option<usize> {
    let mut cur = with_doc(|d| d.parent_element(NodeId(el)).map(|p| p.0));
    while let Some(c) = cur {
        let tag = with_doc(|d| dom::local_name_in(d, c));
        if tag == "body" || matches!(tag.as_str(), "td" | "th" | "table") {
            return Some(c);
        }
        let pos = computed_value(c, "position");
        if pos != "static" && !pos.is_empty() {
            return Some(c);
        }
        cur = with_doc(|d| d.parent_element(NodeId(c)).map(|p| p.0));
    }
    None
}

fn offset_parent_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let p = offset_parent(el);
    Ok(dom::wrap_opt(vm, p))
}

/// AETHERSTYLE3B (SR115): `scrollTop` / `scrollLeft` read the element's scroll offset of the last frame.
fn scroll_pos_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let (x, y) = if is_page_root(el) { page(|p| (p.scroll.0 as f32, p.scroll.1 as f32)) } else { element_scroll_now(el) }; // AETHERWINDOWSCROLLAPPLY (SR1177): the root reads the viewport; AETHERAUDITJSSMALLFIXES (SR1263): an element reads its queued request
    Ok(num(if callee_str(vm, ctx) == "scrollTop" { y } else { x } as f64))
}

/// A write queues a scroll request; the new offset shows after the next frame.
fn scroll_pos_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = vm.to_number(&arg(vm, ctx, 0))? as f32;
    let (x, y) = if callee_str(vm, ctx) == "scrollTop" { (None, Some(v)) } else { (Some(v), None) };
    if !is_page_root(el) && no_scroll_container(el) { return Ok(Value::Undefined); } // AETHERLAYOUTREMAINDERS (SR1299): no scroll container, no scroll
    if is_page_root(el) { page_scroll_to(x.map(f64::from), y.map(f64::from), false) } else { crate::layout::request_element_scroll(NodeId(el), x, y, crate::layout::ScrollBehavior::Auto) } // AETHERWINDOWSCROLLAPPLY (SR1177): the root scrolls the viewport
    Ok(Value::Undefined)
}

/// `scroll()` / `scrollTo()` take `(x, y)` or `{left, top, behavior}`; `scrollBy()` adds to the offset.
fn scroll_to(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let by = callee_str(vm, ctx) == "scrollBy";
    let a0 = arg(vm, ctx, 0);
    let mut behavior = crate::layout::ScrollBehavior::Auto;
    let (mut x, mut y) = (None, None);
    if let Value::Object(o) = a0 {
        for (k, slot) in [("left", &mut x), ("top", &mut y)] {
            let v = vm.get(o, &PropertyKey::from_str(k))?;
            if !matches!(v, Value::Undefined) {
                *slot = Some(vm.to_number(&v)? as f32);
            }
        }
        let b = vm.get(o, &PropertyKey::from_str("behavior"))?;
        if !matches!(b, Value::Undefined) {
            let bs = vm.to_string(&b)?;
            behavior = if bs.eq_str("smooth") {
                crate::layout::ScrollBehavior::Smooth
            } else if bs.eq_str("instant") {
                crate::layout::ScrollBehavior::Instant
            } else {
                crate::layout::ScrollBehavior::Auto
            };
        }
    } else {
        x = Some(vm.to_number(&a0)? as f32);
        y = Some(vm.to_number(&arg(vm, ctx, 1))? as f32);
    }
    if is_page_root(el) { page_scroll_to(x.map(f64::from), y.map(f64::from), by); return Ok(Value::Undefined); } if by { // AETHERWINDOWSCROLLAPPLY (SR1177): the root scrolls the viewport
        let (cx, cy) = element_scroll_now(el); // AETHERAUDITJSSMALLFIXES (SR1263): two scrollBy in one task add up
        x = x.map(|d| cx + d);
        y = y.map(|d| cy + d);
    }
    crate::layout::request_element_scroll(NodeId(el), x, y, behavior);
    Ok(Value::Undefined)
}

// =================================================================================================
// AETHERWPT4 (SR142): CSSOM View §6.1 hit testing and §7 scrollIntoView
// =================================================================================================

/// The document's extent (the union of every box) — the scrollable overflow of the viewport. AETHERFIT2 (SR191): a
/// box a fixed box pins is not in it (css-overflow-3 §2.2: a fixed box's containing block is the viewport, so it
/// is not part of the document's scrollable overflow).
fn document_extent() -> (f64, f64) {
    with_layout(|f| {
        let mut w = 0f32;
        let mut h = 0f32;
        for (id, rs) in &f.boxes {
            if f.pinned.contains_key(id) {
                continue;
            }
            for (x, y, bw, bh) in rs {
                w = w.max(x + bw);
                h = h.max(y + bh);
            }
        }
        (w as f64, h as f64)
    })
}

/// The paint layer an element is hit in: positioned boxes (and their descendants) above in-flow ones, ordered by the
/// nearest positioned ancestor-or-self's `z-index` (CSS 2 Appendix E's stacking order, without nested contexts).
/// AETHERFIT2 (SR191): an element in a top-layer element's subtree is above every document layer, a later top-layer
/// entry above an earlier one (HTML "top layer" / CSS Position 4) — `top` is the rendered top layer in order.
fn paint_layer(el: usize, top: &[usize]) -> (i32, i64) {
    let mut cur = Some(el);
    while let Some(c) = cur {
        if let Some(i) = top.iter().position(|&t| t == c) {
            return (2, i as i64);
        }
        cur = with_doc(|d| d.parent_element(NodeId(c)).map(|p| p.0));
    }
    let mut cur = Some(el);
    while let Some(c) = cur {
        let pos = computed_value(c, "position");
        if !pos.is_empty() && pos != "static" {
            let z = computed_value(c, "z-index").parse::<i64>().unwrap_or(0);
            return (1, z);
        }
        cur = with_doc(|d| d.parent_element(NodeId(c)).map(|p| p.0));
    }
    (0, 0)
}

/// CSSOM View §6.1 `elementsFromPoint`: every element whose border box contains the viewport point, topmost first
/// (positioned layers above the flow, then later in tree order — descendants and later siblings — above earlier), the
/// root element last; `pointer-events: none` and `visibility: hidden` boxes are not hit-test targets. Empty when the
/// point is outside the viewport.
fn hit_test(x: f64, y: f64) -> Vec<usize> {
    let (vw, vh) = page(|p| p.viewport);
    if x < 0.0 || y < 0.0 || x > vw as f64 || y > vh as f64 || !x.is_finite() || !y.is_finite() {
        return Vec::new();
    }
    let scroll = page(|p| p.scroll);
    let doc = dom::main_doc();
    let order: Vec<usize> = with_doc(|d| d.descendants(NodeId(doc)).filter(|i| d.element(*i).is_some()).map(|i| i.0).collect());
    // AETHERFIT2 (SR191): compared in CLIENT space through the one conversion (a fixed box's rect does not move with
    // the scroll), and the top layer as rendered — the same `top_layer()` list through the same `top_layer_box` path
    // the painter and the shell's hit test use — computed once per call.
    let (raw, top): (Vec<(usize, usize)>, Vec<usize>) = with_layout(|f| {
        let raw = order
            .iter()
            .enumerate()
            .filter(|(_, id)| {
                inside_scrollers(f, NodeId(**id), x, y, scroll) && f.boxes.get(&NodeId(**id)).is_some_and(|rs| {
                    rs.iter().any(|r| {
                        let (bx, by, bw, bh) = client_rect(f, NodeId(**id), *r, scroll);
                        x >= bx && x < bx + bw && y >= by && y < by + bh
                    })
                })
            })
            .map(|(i, id)| (i, *id))
            .collect();
        let top = super::toplayer::top_layer()
            .into_iter()
            .map(|(n, _)| n)
            .filter(|&n| crate::render::top_layer_box(&f.tree, NodeId(n)).is_some())
            .collect();
        (raw, top)
    });
    let mut hits: Vec<((i32, i64), usize, usize)> = raw
        .into_iter()
        .filter(|(_, id)| !hit_excluded(*id)) // AETHERHITRECTTRANSFORM (SR1266): the ONE hit predicate real pointer input shares
        .map(|(i, id)| (paint_layer(id, &top), i, id))
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let mut out: Vec<usize> = hits.into_iter().map(|h| h.2).collect();
    let root = with_doc(|d| d.element_children(NodeId(doc)).next().map(|r| r.0));
    if let Some(r) = root {
        out.retain(|e| *e != r);
        out.push(r);
    }
    super::svg_dom::hits_into(out, x, y) // AETHERSVGDOMGEOMETRY (SR1297): the shape under the point inside an svg first
}

fn point_args(vm: &mut Vm, ctx: &CallCtx, what: &str) -> JsResult<(f64, f64)> {
    if ctx.argc < 2 {
        return vm.throw_type(&format!("Failed to execute '{what}' on 'Document': 2 arguments required, but only {} present.", ctx.argc));
    }
    let x = vm.to_number(&arg(vm, ctx, 0))?;
    let y = vm.to_number(&arg(vm, ctx, 1))?;
    if !x.is_finite() || !y.is_finite() {
        return vm.throw_type(&format!("Failed to execute '{what}' on 'Document': The provided double value is non-finite."));
    }
    Ok((x, y))
}

/// The document a hit test runs against: the page's own (other documents have no viewport, CSSOM View §6.1 "If
/// the document has no viewport, return null / the empty sequence").
fn this_main_doc(vm: &mut Vm, ctx: &CallCtx) -> bool {
    dom::node_of(vm, &ctx.this) == Some(dom::main_doc())
}

fn element_from_point(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let (x, y) = point_args(vm, ctx, "elementFromPoint")?;
    if !this_main_doc(vm, ctx) {
        return Ok(Value::Null);
    }
    let first = hit_test(x, y).first().copied();
    Ok(dom::wrap_opt(vm, first))
}

fn elements_from_point(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let (x, y) = point_args(vm, ctx, "elementsFromPoint")?;
    let hits = if this_main_doc(vm, ctx) { hit_test(x, y) } else { Vec::new() };
    let vals: Vec<Value> = hits.into_iter().map(|e| dom::wrap(vm, e)).collect();
    Ok(Value::Object(vm.new_array(vals)))
}

/// One axis of CSSOM View "determine the scroll-into-view position": the new scroll offset of a scrolling box whose
/// visible range is `[view0, view0 + view_len)` (in the same coordinates as the element's `[el0, el0 + el_len)`),
/// for `start` / `center` / `end` / `nearest`.
fn align_axis(how: &str, el0: f64, el_len: f64, view0: f64, view_len: f64) -> f64 {
    let el1 = el0 + el_len;
    let view1 = view0 + view_len;
    match how {
        "start" => el0,
        "end" => el1 - view_len,
        "center" => el0 + el_len / 2.0 - view_len / 2.0,
        _ => {
            // "nearest": both edges outside — nothing; else align the edge that brings the most of it in view.
            if (el0 < view0 && el1 > view1) || (el0 >= view0 && el1 <= view1) {
                view0
            } else if (el0 < view0 && el_len <= view_len) || (el1 > view1 && el_len > view_len) {
                el0
            } else {
                el1 - view_len
            }
        }
    }
}

fn enum_member(vm: &mut Vm, o: Obj, key: &str, allowed: &[&str], default: &'static str) -> JsResult<String> {
    let v = vm.get(o, &PropertyKey::from_str(key))?;
    if v.is_undefined() {
        return Ok(default.to_string());
    }
    let s = vm.to_string(&v)?.to_rust();
    if !allowed.contains(&s.as_str()) {
        return vm.throw_type(&format!("Failed to execute 'scrollIntoView' on 'Element': The provided value '{s}' is not a valid enum value of type {}.", if key == "behavior" { "ScrollBehavior" } else { "ScrollLogicalPosition" }));
    }
    Ok(s)
}

/// CSSOM View `Element.scrollIntoView(arg)`: `true` / absent → block start, inline nearest; `false` → block end; a
/// ScrollIntoViewOptions dictionary otherwise. "Scroll an element into view": every scroll-container ancestor (an
/// `overflow` other than `visible` / `clip`) is asked to bring the element into its scrollport (applied with the next
/// frame, as `scrollTo` is), then the viewport (its offset moves at once). An element without a box does nothing.
fn scroll_into_view(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let a = arg(vm, ctx, 0);
    let (mut block, mut inline, mut behavior) = ("start".to_string(), "nearest".to_string(), "auto".to_string());
    match &a {
        Value::Object(o) => {
            let o = *o;
            let pos = ["start", "center", "end", "nearest"];
            behavior = enum_member(vm, o, "behavior", &["auto", "instant", "smooth"], "auto")?;
            block = enum_member(vm, o, "block", &pos, "start")?;
            inline = enum_member(vm, o, "inline", &pos, "nearest")?;
        }
        Value::Undefined | Value::Null => {}
        other => {
            if !vm.to_boolean(other) {
                block = "end".into();
            }
        }
    }
    if !dom::is_connected(el) {
        return Ok(Value::Undefined);
    }
    let rects = client_rects(el);
    if rects.is_empty() {
        return Ok(Value::Undefined);
    }
    let ((x, y, w, h), m, _) = into_view_box(el); let (x, y, w, h) = (x - m[3], y - m[0], w + m[1] + m[3], h + m[0] + m[2]); // AETHERCSSOMSCROLLINTOVIEWSTICKY (SR1169): the FLOW rect (css-position-3 §3.4) outset by scroll-margin
    let sb = match behavior.as_str() {
        "smooth" => crate::layout::ScrollBehavior::Smooth,
        "instant" => crate::layout::ScrollBehavior::Instant,
        _ => crate::layout::ScrollBehavior::Auto,
    };
    // Scroll-container ancestors, innermost first.
    let mut cur = with_doc(|d| d.parent_element(NodeId(el)).map(|p| p.0)); let (mut dx, mut dy) = (0.0_f64, 0.0_f64); // AETHERCSSOMSCROLLINTOVIEWNESTED (SR1175): the running shift every inner scroller WILL apply
    while let Some(c) = cur {
        let is_root = with_doc(|d| d.parent(NodeId(c)).is_some_and(|p| p.0 == dom::main_doc()));
        let is_body = with_doc(|d| dom::is_html_tag(d, c, "body"));
        if !is_root && !is_body {
            let ox = computed_value(c, "overflow-x");
            let oy = computed_value(c, "overflow-y");
            let scrolls = |v: &str| matches!(v, "auto" | "scroll" | "hidden");
            if scrolls(&ox) || scrolls(&oy) {
                let ((cx, cy, _, _), _, cp) = into_view_box(c); // AETHERCSSOMSCROLLINTOVIEWSTICKY (SR1169): the panel's flow rect and its scroll-padding
                let (bt, bl) = border_of(c);
                let first = with_layout(|f| f.boxes.get(&NodeId(c)).and_then(|v| v.first().copied()));
                if let Some((_, _, cw, ch)) = first {
                    let (sx, sy) = crate::layout::element_scroll_offset(NodeId(c));
                    // The element's position in the container's scrolled content.
                    let ex = x - dx - cx - bl as f64 + sx as f64; // AETHERCSSOMSCROLLINTOVIEWNESTED (SR1175): seen after the inner scrollers' landing
                    let ey = y - dy - cy - bt as f64 + sy as f64; // AETHERCSSOMSCROLLINTOVIEWNESTED (SR1175): seen after the inner scrollers' landing
                    let tx = align_axis(&inline, ex, w, sx as f64 + cp[3], ((cw - 2.0 * bl) as f64 - cp[3] - cp[1]).max(0.0)) - cp[3];
                    let ty = align_axis(&block, ey, h, sy as f64 + cp[0], ((ch - 2.0 * bt) as f64 - cp[0] - cp[2]).max(0.0)) - cp[0];
                    let nx = scrolls(&ox).then_some(tx.max(0.0) as f32);
                    let ny = scrolls(&oy).then_some(ty.max(0.0) as f32);
                    crate::layout::request_element_scroll(NodeId(c), nx, ny, sb); let (ddx, ddy) = into_view_shift(c, (sx, sy), (nx, ny)); dx += ddx; dy += ddy; // AETHERCSSOMSCROLLINTOVIEWNESTED (SR1175): this panel's clamped, snapped delta, accumulated outward
                }
            }
        }
        cur = with_doc(|d| d.parent_element(NodeId(c)).map(|p| p.0));
    }
    // The viewport.
    let (sx, sy) = page(|p| p.scroll);
    let (vw, vh) = page(|p| p.viewport);
    let (dw, dh) = document_extent();
    let vp = with_doc(|d| d.element_children(NodeId(dom::main_doc())).next().map(|r| r.0)).map_or([0.0; 4], |r| into_view_box(r).2); let tx = (align_axis(&inline, x - dx + sx, w, sx + vp[3], (vw as f64 - vp[3] - vp[1]).max(0.0)) - vp[3]).clamp(0.0, (dw - vw as f64).max(0.0)); // AETHERCSSOMSCROLLINTOVIEWSTICKY (SR1169): the root's scroll-padding is the viewport's
    let ty = (align_axis(&block, y - dy + sy, h, sy + vp[0], (vh as f64 - vp[0] - vp[2]).max(0.0)) - vp[0]).clamp(0.0, (dh - vh as f64).max(0.0)); // AETHERCSSOMSCROLLINTOVIEWNESTED (SR1175): the element where the panels leave it
    page_scroll_to(Some(tx), Some(ty), false); // AETHERWINDOWSCROLLAPPLY (SR1177): requested, applied by the next frame
    Ok(Value::Undefined)
}


pub fn install(vm: &mut Vm) {
    let csd = interface(vm, "CSSStyleDeclaration", None, None);
    register_iface("CSSStyleDeclaration", csd);
    let p = csd.proto;
    attr(vm, p, "cssText", css_text_get, Some(css_text_set));
    attr(vm, p, "length", decl_length, None);
    op(vm, p, "item", 1, decl_item);
    op(vm, p, "getPropertyValue", 1, get_property_value);
    op(vm, p, "getPropertyPriority", 1, get_property_priority);
    op(vm, p, "setProperty", 2, set_property);
    op(vm, p, "removeProperty", 1, remove_property);
    attr(vm, p, "parentRule", parent_rule, None);
    for prop in PROPERTIES {
        let c = camel(prop);
        attr_with(vm, p, &c, prop_get, Some(prop_set), s(&c));
        if c != *prop {
            attr_with(vm, p, prop, prop_get, Some(prop_set), s(prop));
        }
        // webkit-prefixed aliases Blink still exposes for the common transform/transition family.
        if matches!(*prop, "transform" | "transition" | "animation" | "user-select" | "appearance" | "box-shadow" | "filter") {
            let w = format!("webkit{}{}", c[..1].to_ascii_uppercase(), &c[1..]);
            attr_with(vm, p, &w, prop_get, Some(prop_set), s(&w));
        }
    }

    let element = iface("Element").unwrap().proto;
    attr(vm, iface("HTMLElement").unwrap().proto, "style", style_get, Some(style_set));
    attr(vm, iface("SVGElement").unwrap().proto, "style", style_get, Some(style_set));
    op(vm, element, "getBoundingClientRect", 0, get_bounding_client_rect);
    op(vm, element, "getClientRects", 0, get_client_rects);
    for m in ["clientTop", "clientLeft", "clientWidth", "clientHeight", "scrollWidth", "scrollHeight"] {
        attr_with(vm, element, m, box_metric, None, s(m));
    }
    for m in ["scrollTop", "scrollLeft"] {
        attr_with(vm, element, m, scroll_pos_get, Some(scroll_pos_set), s(m));
    }
    for m in ["scroll", "scrollTo", "scrollBy"] {
        op_with(vm, element, m, 0, scroll_to, s(m));
    }
    op(vm, element, "scrollIntoView", 0, scroll_into_view);
    let dp = iface("Document").unwrap().proto;
    op(vm, dp, "elementFromPoint", 2, element_from_point);
    op(vm, dp, "elementsFromPoint", 2, elements_from_point);
    let he = iface("HTMLElement").unwrap().proto;
    for m in ["offsetTop", "offsetLeft", "offsetWidth", "offsetHeight"] {
        attr_with(vm, he, m, box_metric, None, s(m));
    }
    attr(vm, he, "offsetParent", offset_parent_get, None);

    let fpr = vm.intr().function_proto;
    let ro = interface(vm, "DOMRectReadOnly", None, None);
    let roc = vm.make_native_with("DOMRectReadOnly", 0, rect_ctor, true, Some(fpr), vec![s("ro")]);
    rewire(vm, ro, roc, "DOMRectReadOnly");
    let ro = Iface { ctor: roc, proto: ro.proto };
    register_iface("DOMRectReadOnly", ro);
    for f in ["x", "y", "width", "height", "top", "right", "bottom", "left"] {
        attr_with(vm, ro.proto, f, rect_field, None, s(f));
    }
    op(vm, ro.proto, "toJSON", 0, rect_to_json);
    let r = interface(vm, "DOMRect", Some(ro), None);
    let rc = vm.make_native_with("DOMRect", 0, rect_ctor, true, Some(ro.ctor), vec![s("rw")]);
    rewire(vm, r, rc, "DOMRect");
    let r = Iface { ctor: rc, proto: r.proto };
    register_iface("DOMRect", r);
    for f in ["x", "y", "width", "height"] {
        attr_with(vm, r.proto, f, rect_field, Some(rect_set), s(f));
    }
    let rl = interface(vm, "DOMRectList", None, None);
    register_iface("DOMRectList", rl);
    // A DOMRectList here is an Array whose prototype is DOMRectList.prototype → %Array.prototype%
    // (length, indexing and iteration are the array's; `item` is DOMRectList's).
    let ap = vm.intr().array_proto;
    vm.heap.get_mut(rl.proto).proto = Some(ap);
    op(vm, rl.proto, "item", 1, rect_list_item);
}

fn rect_list_item(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some(o) = ctx.this.as_object() else { return vm.throw_type("Illegal invocation") };
    let i = unsigned_long(vm, &arg(vm, ctx, 0))?;
    let v = vm.get(o, &PropertyKey::Index(i))?;
    Ok(if v.is_undefined() { Value::Null } else { v })
}

fn rewire(vm: &mut Vm, i: Iface, c: Obj, name: &str) {
    vm.heap.get_mut(c).props.insert(PropertyKey::from_str("prototype"), Prop::data(Value::Object(i.proto), 0));
    vm.heap.get_mut(i.proto).props.insert(PropertyKey::from_str("constructor"), Prop::data(Value::Object(c), WC));
    let g = vm.realm().global;
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str(name), Prop::data(Value::Object(c), WC));
    root(vm, Value::Object(c));
}

/// Unit-test hook: normalize `prop: value` through the inline-style path.
pub fn normalize_for_test(prop: &str, value: &str) -> Option<String> {
    let mut b = Block::default();
    if !b.set(prop, &css_core::parser::parse_component_values(value), false) {
        return None;
    }
    Some(b.serialize())
}

// ---- AETHERCAPTIONCSSOM (LEDGER SR686): getComputedStyle reports caption-side's used value (named tail block) ----

/// AETHERCAPTIONCSSOM (SR686): `caption-side` as Chromium computes it (the specified keyword, inherited, initial top;
/// a caption's align= is its presentation hint): the used value layout_core folded into `PaintStyle::caption_side`,
/// read through its ONE walk (`layout_core::caption_side_used`) on the flushed tree. An element without a box
/// (display: none) reads the cascaded value, else top.
fn caption_side_computed(el: usize) -> String {
    let used = with_layout(|f| {
        let (tid, _) = f.tree.node_map.iter().find(|(_, n)| n.is_element() && n.id() == NodeId(el))?;
        Some(layout_core::caption_side_used(&f.tree, *tid))
    });
    match used {
        Some(true) => "bottom".to_string(),
        Some(false) => "top".to_string(),
        None => cascaded_value(el, "caption-side").unwrap_or_else(|| "top".to_string()),
    }
}

// ---- AETHERFONTSYNTHESISCSSOM (LEDGER SR764): getComputedStyle's font-synthesis recomposed from its longhands (named tail block) ----

/// AETHERFONTSYNTHESISCSSOM (SR764): the computed `font-synthesis` is the shorthand serialization of its two longhands'
/// computed values (each cascaded, inherited or initial on its own), in Chromium's canonical order (`weight style`,
/// `weight`, `style`, `none`): an element that declares only `font-synthesis-weight: none` reads `style`, not the
/// shorthand its parent computes.
fn font_synthesis_computed(el: usize) -> String {
    shorthand_computed(el, "font-synthesis").unwrap_or_default()
}

// ---- AETHERFONTSYNTHESISSMALLCAPS (LEDGER SR772): the font-synthesis shorthand serialized over its three longhands (named tail block) ----

/// AETHERFONTSYNTHESISSMALLCAPS (SR772): `font-synthesis` from its `weight` / `style` / `small-caps` longhands' values
/// (in `longhands` order): each one that is `auto` names its keyword, in Chromium's canonical order (weight, style,
/// small-caps); all three `none` is `none`; any other value (a mix with a CSS-wide keyword) has no shorthand.
/// AETHERFONTSYNTHESISPOSITION (SR1080): the fourth longhand `position` last (css-fonts-4 §6 order).
fn font_synthesis_words(vals: &[&str]) -> Option<String> {
    let mut on = Vec::new();
    for (k, v) in ["weight", "style", "small-caps", "position"].iter().zip(vals.iter()) {
        match *v {
            "auto" => on.push(*k),
            "none" => {}
            _ => return None,
        }
    }
    Some(if on.is_empty() { "none".to_string() } else { on.join(" ") })
}

// ---- AETHERCSSOMSHORTHANDTABLE (LEDGER SR786): every shorthand's longhands in one table (named tail block) ----

/// AETHERCSSOMSHORTHANDTABLE (SR786): every shorthand this binding expands and its longhands in canonical order —
/// the ONE table [`longhands`] looks up and [`shorthands_of`] scans in reverse (a longhand's shorthands in row order,
/// which is `Block::serialize`'s preference order: `border` before `border-width` before `border-top`). The per-shorthand
/// grammar stays in [`expand`] and [`serialize_shorthand`]; the table holds only the pairs, so the two directions
/// cannot drift (owed AETHER-CSSOM-SHORTHAND-TABLE-SERIALIZE / -INITIAL).
const SHORTHANDS: &[(&str, &[&str])] = &[
    (
        "border",
        &[
            "border-top-width", "border-right-width", "border-bottom-width", "border-left-width", "border-top-style",
            "border-right-style", "border-bottom-style", "border-left-style", "border-top-color", "border-right-color",
            "border-bottom-color", "border-left-color", "border-image-source", "border-image-slice",
            "border-image-width", "border-image-outset", "border-image-repeat",
        ],
    ),
    (
        "border-image",
        &[
            "border-image-source", "border-image-slice", "border-image-width", "border-image-outset",
            "border-image-repeat",
        ],
    ),
    ("border-width", &["border-top-width", "border-right-width", "border-bottom-width", "border-left-width"]),
    ("border-style", &["border-top-style", "border-right-style", "border-bottom-style", "border-left-style"]),
    ("border-color", &["border-top-color", "border-right-color", "border-bottom-color", "border-left-color"]),
    ("border-top", &["border-top-width", "border-top-style", "border-top-color"]),
    ("border-right", &["border-right-width", "border-right-style", "border-right-color"]),
    ("border-bottom", &["border-bottom-width", "border-bottom-style", "border-bottom-color"]),
    ("border-left", &["border-left-width", "border-left-style", "border-left-color"]),
    ("margin", &["margin-top", "margin-right", "margin-bottom", "margin-left"]),
    ("padding", &["padding-top", "padding-right", "padding-bottom", "padding-left"]),
    ("inset", &["top", "right", "bottom", "left"]),
    ("gap", &["row-gap", "column-gap"]),
    ("overflow", &["overflow-x", "overflow-y"]),
    ("overscroll-behavior", &["overscroll-behavior-x", "overscroll-behavior-y"]), // AETHERINPUTKEYPATH (SR1296)
    ("font-synthesis", &["font-synthesis-weight", "font-synthesis-style", "font-synthesis-small-caps", "font-synthesis-position"]),
    ("flex", &["flex-grow", "flex-shrink", "flex-basis"]),
    ("outline", &["outline-color", "outline-style", "outline-width"]),
    (
        "border-radius",
        &[
            "border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius",
            "border-bottom-left-radius",
        ],
    ),
    (
        "background",
        &[
            "background-image", "background-position-x", "background-position-y", "background-size",
            "background-repeat", "background-attachment", "background-origin", "background-clip", "background-color",
        ],
    ),
    ("place-content", &["align-content", "justify-content"]),
    ("place-items", &["align-items", "justify-items"]),
    ("place-self", &["align-self", "justify-self"]),
    ("text-decoration", &["text-decoration-line", "text-decoration-style", "text-decoration-color", "text-decoration-thickness"]),
];

#[cfg(test)]
mod shorthand_table_tests {
    use super::*;

    /// The old `longhands` (`sh=...`) and `shorthands_of` (`p>...`, non-empty only) results, captured from the two
    /// hand-written matches at cd877b54d over PROPERTIES and every longhand (242 names) before the table replaced them.
    const OLD_CAPTURE: &str = "border=border-top-width border-right-width border-bottom-width border-left-width border-top-style border-right-style border-bottom-style border-left-style border-top-color border-right-color border-bottom-color border-left-color border-image-source border-image-slice border-image-width border-image-outset border-image-repeat
border-image=border-image-source border-image-slice border-image-width border-image-outset border-image-repeat
border-width=border-top-width border-right-width border-bottom-width border-left-width
border-style=border-top-style border-right-style border-bottom-style border-left-style
border-color=border-top-color border-right-color border-bottom-color border-left-color
border-top=border-top-width border-top-style border-top-color
border-right=border-right-width border-right-style border-right-color
border-bottom=border-bottom-width border-bottom-style border-bottom-color
border-left=border-left-width border-left-style border-left-color
margin=margin-top margin-right margin-bottom margin-left
padding=padding-top padding-right padding-bottom padding-left
inset=top right bottom left
gap=row-gap column-gap
overflow=overflow-x overflow-y
font-synthesis=font-synthesis-weight font-synthesis-style font-synthesis-small-caps font-synthesis-position
flex=flex-grow flex-shrink flex-basis
outline=outline-color outline-style outline-width
border-radius=border-top-left-radius border-top-right-radius border-bottom-right-radius border-bottom-left-radius
background=background-image background-position-x background-position-y background-size background-repeat background-attachment background-origin background-clip background-color
text-decoration=text-decoration-line text-decoration-style text-decoration-color text-decoration-thickness
background-attachment>background
background-blend-mode>background
background-clip>background
background-color>background
background-image>background
background-origin>background
background-position>background
background-position-x>background
background-position-y>background
background-repeat>background
background-size>background
border-bottom-color>border border-color border-bottom
border-bottom-left-radius>border-radius
border-bottom-right-radius>border-radius
border-bottom-style>border border-style border-bottom
border-bottom-width>border border-width border-bottom
border-color>border border-color
border-image-outset>border border-image
border-image-repeat>border border-image
border-image-slice>border border-image
border-image-source>border border-image
border-image-width>border border-image
border-left-color>border border-color border-left
border-left-style>border border-style border-left
border-left-width>border border-width border-left
border-radius>border-radius
border-right-color>border border-color border-right
border-right-style>border border-style border-right
border-right-width>border border-width border-right
border-style>border border-style
border-top-color>border border-color border-top
border-top-left-radius>border-radius
border-top-right-radius>border-radius
border-top-style>border border-style border-top
border-top-width>border border-width border-top
border-width>border border-width
bottom>inset
column-gap>gap
flex-basis>flex
flex-grow>flex
flex-shrink>flex
font-synthesis-position>font-synthesis
font-synthesis-small-caps>font-synthesis
font-synthesis-style>font-synthesis
font-synthesis-weight>font-synthesis
left>inset
margin-block>margin
margin-bottom>margin
margin-inline>margin
margin-left>margin
margin-right>margin
margin-top>margin
outline-color>outline
outline-style>outline
outline-width>outline
overflow-x>overflow
overflow-y>overflow
padding-block>padding
padding-bottom>padding
padding-inline>padding
padding-left>padding
padding-right>padding
padding-top>padding
right>inset
row-gap>gap
text-decoration-color>text-decoration
text-decoration-line>text-decoration
text-decoration-style>text-decoration
text-decoration-thickness>text-decoration
top>inset";

    /// The ten names the old `shorthands_of` prefix rules mapped to a shorthand whose longhands do not include them;
    /// the table (the `longhands` side) maps each to none.
    const FIXED: [&str; 10] = [
        "background-blend-mode", "background-position", "border-color", "border-radius", "border-style", "border-width",
        "margin-block", "margin-inline", "padding-block", "padding-inline",
    ];

    const PROBES: [&str; 9] = ["1px", "solid", "red", "1px solid red", "hidden", "1", "weight style small-caps", "center" /* SR1102: an alignment word for the place-* rows under alignment_expand */, "contain" /* SR1296: an overscroll-behavior keyword */];

    fn universe() -> Vec<String> {
        let mut names: Vec<String> = PROPERTIES.iter().map(|s| s.to_string()).collect();
        names.extend(SHORTHANDS.iter().flat_map(|(_, ls)| ls.iter().map(|l| l.to_string())));
        names.sort();
        names.dedup();
        names
    }

    fn expand_str(prop: &str, value: &str) -> Result<Vec<(String, String)>, ()> {
        expand(prop, &css_core::parser::parse_component_values(value))
    }

    /// The identity: the table reproduces the old matches byte for byte, but for the ten named prefix over-matches.
    #[test]
    fn shorthand_table_reproduces_the_old_matches() {
        let mut keys = 0;
        let mut old_of: HashMap<&str, Vec<&str>> = HashMap::new();
        for line in OLD_CAPTURE.lines() {
            if let Some((sh, ls)) = line.split_once('=') {
                keys += 1;
                let want: Vec<String> = ls.split(' ').map(|s| s.to_string()).collect();
                assert_eq!(longhands(sh), Some(want), "longhands({sh})");
            } else if let Some((p, shs)) = line.split_once('>') {
                old_of.insert(p, shs.split(' ').collect());
            }
        }
        assert_eq!(keys + PLACE_SHORTHANDS.len() + 1 /* AETHERINPUTKEYPATH (SR1296): + overscroll-behavior */, SHORTHANDS.len(), "every old shorthand is a table row, plus SR1087's three place-* rows (SR1113: text-decoration joins the capture: 20 + 3 = 23)");
        let names = universe();
        assert_eq!(names.len(), 253) /* SR1296: + overscroll-behavior, -x, -y; SR800 fold: + font-variant-caps; SR1109: + text-wrap, text-wrap-mode, white-space-collapse; SR1113: + text-underline-position; + text-justify (SR1179); SR1185: + text-align-all; SR1080: + font-synthesis-position */;
        for p in &names {
            let want = if let Some(sh) = PLACE_SHORTHANDS.iter().find(|sh| longhands(sh).unwrap().contains(p)) { vec![*sh] /* SR1087: a place-* longhand maps to its place row */ } else if p.starts_with("overscroll-behavior-") { vec!["overscroll-behavior"] /* SR1296: its new row */ } else if FIXED.contains(&p.as_str()) { Vec::new() } else { old_of.get(p.as_str()).cloned().unwrap_or_default() };
            assert_eq!(shorthands_of(p), want, "shorthands_of({p})");
        }
        for p in FIXED {
            assert!(!old_of.get(p).unwrap().is_empty(), "{p} was an old over-match");
        }
    }

    /// The table is closed: no duplicate shorthand or longhand in a row, every longhand maps back to its shorthand,
    /// no shorthand is itself a longhand, and every name is a PROPERTIES entry (but border-image's five longhands).
    #[test]
    fn shorthand_table_is_closed() {
        for (i, (sh, ls)) in SHORTHANDS.iter().enumerate() {
            assert!(SHORTHANDS[..i].iter().all(|(s, _)| s != sh), "{sh} is one row");
            assert!(PROPERTIES.contains(sh), "{sh} in PROPERTIES");
            assert!(shorthands_of(sh).is_empty(), "{sh} is no longhand");
            for (j, l) in ls.iter().enumerate() {
                assert!(!ls[..j].contains(l), "{sh}: {l} once");
                assert!(shorthands_of(l).contains(sh), "{l} maps back to {sh}");
                assert!(PROPERTIES.contains(l) || l.starts_with("border-image-"), "{l} in PROPERTIES");
            }
        }
    }

    /// expand knows every table shorthand and no other: (a) each row's shorthand expands to exactly its longhands
    /// under some probe value; (b) a PROPERTIES name whose expansion names any other property is a row
    /// or `word-wrap` (expand's overflow-wrap alias).
    #[test]
    fn shorthand_table_matches_expand() {
        for (sh, ls) in SHORTHANDS {
            let want: Vec<&str> = ls.to_vec();
            let hit = PROBES.iter().any(|v| {
                expand_str(sh, v).is_ok_and(|pairs| pairs.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>() == want)
            });
            assert!(hit, "{sh} expands to its table longhands");
        }
        for p in PROPERTIES {
            for v in PROBES {
                if let Ok(pairs) = expand_str(p, v) {
                    if pairs.iter().any(|(n, _)| n != p) {
                        assert!(*p == "word-wrap" || longhands(p).is_some(), "{p}: {v} expands but is no table row");
                    }
                }
            }
        }
    }

    #[test]
    fn shorthand_font_synthesis_longhands_map_back() {
        for l in ["font-synthesis-weight", "font-synthesis-style", "font-synthesis-small-caps", "font-synthesis-position"] {
            assert_eq!(shorthands_of(l), vec!["font-synthesis"], "{l}");
        }
    }

    #[test]
    fn shorthand_border_top_width_order() {
        assert_eq!(shorthands_of("border-top-width"), vec!["border", "border-width", "border-top"]);
        assert_eq!(shorthands_of("border-image-source"), vec!["border", "border-image"]);
    }

    /// The fixed drift's behaviour: a stored non-longhand is no longer dropped behind a prefix shorthand that serializes.
    #[test]
    fn shorthand_serialize_keeps_a_non_longhand() {
        assert_eq!(
            Block::parse("background: red; background-position: 10px").serialize(),
            "background: red; background-position: 10px;"
        );
        assert_eq!(Block::parse("margin: 1px; margin-block: 2px").serialize(), "margin: 1px; margin-block: 2px;");
    }
}

// ---- AETHERFONTVARIANTSMALLCAPS (LEDGER SR800): getComputedStyle's font-variant-caps from the flushed layout (named tail block) ----

/// AETHERFONTVARIANTSMALLCAPS (SR800): the computed `font-variant-caps`, read as SR686 reads caption-side: the used value
/// layout_core folded into `PaintStyle::small_caps` (the longhand, `font-variant`'s caps half or the `font` shorthand's
/// `small-caps` prefix, which this CSSOM does not expand), inherited through its ONE walk (`layout_core::inline::
/// small_caps_used`) on the flushed tree. An element without a box reads the cascaded value, else `normal`.
fn font_variant_caps_computed(el: usize) -> String {
    let used = with_layout(|f| {
        let (tid, _) = f.tree.node_map.iter().find(|(_, n)| n.is_element() && n.id() == NodeId(el))?;
        Some(layout_core::inline::small_caps_used(&f.tree, *tid))
    });
    match used {
        Some(c) => c.word().to_string(),
        None => cascaded_value(el, "font-variant-caps").unwrap_or_else(|| "normal".to_string()),
    }
}

// ---- AETHERCSSOMBORDERIMAGEEXPAND (LEDGER SR1030): border-image shorthand expand + serialize (named tail block) ----

/// AETHERCSSOMBORDERIMAGEEXPAND (SR1030): css-backgrounds-3 §6.6 `border-image: <source> || <slice> [ / <width> |
/// / <width>? / <outset> ]? || <repeat>` into its five longhands in [`BORDER_IMAGE`] order; an omitted part takes its
/// initial value (`none`, `100%`, `1`, `0`, `stretch`). `Err` drops the declaration. The CSS-wide keywords and `var()`
/// never reach here ([`expand`]'s guards). layout_core reads no border-image (owed AETHER-BORDER-IMAGE-PAINT).
fn expand_border_image(v: &[CV]) -> Result<[(String, String); 5], ()> {
    const REPEATS: [&str; 4] = ["stretch", "repeat", "round", "space"];
    let parts = split_values(v);
    if parts.is_empty() {
        return Err(());
    }
    let num = |c: &CV| match c {
        CV::Token(Token::Number(n)) if n.value >= 0.0 => {
            let mut s = String::new();
            css_core::serialize::number(n, &mut s);
            Some(s)
        }
        _ => None,
    };
    let num_or_pct = |c: &CV| match c {
        CV::Token(Token::Percentage(n)) if n.value >= 0.0 => {
            let mut s = String::new();
            css_core::serialize::number(n, &mut s);
            s.push('%');
            Some(s)
        }
        _ => num(c),
    };
    let negative = |c: &CV| matches!(c, CV::Token(Token::Dimension(n, _)) | CV::Token(Token::Percentage(n)) if n.value < 0.0);
    let width_tok = |c: &CV| -> Option<String> {
        if let Some(s) = num(c) {
            return Some(s);
        }
        if ident_of(c).is_some_and(|i| i.eq_ignore_ascii_case("auto")) {
            return Some("auto".into());
        }
        if negative(c) {
            return None;
        }
        normalize_length_token("border-image-width", c)
    };
    let outset_tok = |c: &CV| -> Option<String> {
        if let Some(s) = num(c) {
            return Some(s);
        }
        if negative(c) || matches!(c, CV::Token(Token::Percentage(_))) {
            return None;
        }
        normalize_length_token("border-image-outset", c)
    };
    let is_slash = |c: &CV| matches!(c, CV::Token(Token::Delim('/')));
    let is_image = |c: &CV| match c {
        CV::Token(Token::Url(_)) => true,
        CV::Function(name, _) => {
            let l = name.to_ascii_lowercase();
            matches!(l.as_str(), "url" | "image" | "image-set" | "cross-fade" | "element") || l.ends_with("gradient")
        }
        _ => false,
    };
    let quad = |xs: &[String]| four(xs).map(|q| four_serialize([q[0].as_str(), q[1].as_str(), q[2].as_str(), q[3].as_str()]));
    let (mut source, mut slice, mut width, mut outset, mut repeat): (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = (None, None, None, None, None);
    let mut i = 0;
    while i < parts.len() {
        let c = &parts[i];
        let id = ident_of(c).map(|s| s.to_ascii_lowercase());
        if source.is_none() && (is_image(c) || id.as_deref() == Some("none")) {
            source = Some(if is_image(c) { serialize_generic("border-image-source", std::slice::from_ref(c)) } else { "none".into() });
            i += 1;
        } else if repeat.is_none() && id.as_deref().is_some_and(|k| REPEATS.contains(&k)) {
            let mut ks: Vec<String> = Vec::new();
            while i < parts.len() && ks.len() < 2 {
                match ident_of(&parts[i]).map(|s| s.to_ascii_lowercase()) {
                    Some(k) if REPEATS.contains(&k.as_str()) => {
                        ks.push(k);
                        i += 1;
                    }
                    _ => break,
                }
            }
            if ks.len() == 2 && ks[0] == ks[1] {
                ks.pop();
            }
            repeat = Some(ks.join(" "));
        } else if slice.is_none() && (num_or_pct(c).is_some() || id.as_deref() == Some("fill")) {
            // `[<number> | <percentage>]{1,4} && fill?`: `fill` once, before or after the numbers.
            let mut fill = false;
            let mut vals: Vec<String> = Vec::new();
            while i < parts.len() {
                let t = &parts[i];
                if !fill && ident_of(t).is_some_and(|k| k.eq_ignore_ascii_case("fill")) {
                    fill = true;
                    i += 1;
                    if !vals.is_empty() {
                        break;
                    }
                } else if vals.len() < 4 && num_or_pct(t).is_some() {
                    vals.push(num_or_pct(t).unwrap());
                    i += 1;
                } else {
                    break;
                }
            }
            if vals.is_empty() {
                return Err(());
            }
            slice = Some(format!("{}{}", quad(&vals[..]).ok_or(())?, if fill { " fill" } else { "" }));
            // `[ / <width> | / <width>? / <outset> ]?`
            if i < parts.len() && is_slash(&parts[i]) {
                i += 1;
                let mut ws: Vec<String> = Vec::new();
                while i < parts.len() && ws.len() < 4 {
                    match width_tok(&parts[i]) {
                        Some(s) => {
                            ws.push(s);
                            i += 1;
                        }
                        None => break,
                    }
                }
                if i < parts.len() && is_slash(&parts[i]) {
                    i += 1;
                    let mut os: Vec<String> = Vec::new();
                    while i < parts.len() && os.len() < 4 {
                        match outset_tok(&parts[i]) {
                            Some(s) => {
                                os.push(s);
                                i += 1;
                            }
                            None => break,
                        }
                    }
                    if os.is_empty() {
                        return Err(());
                    }
                    outset = Some(quad(&os[..]).ok_or(())?);
                } else if ws.is_empty() {
                    return Err(());
                }
                if !ws.is_empty() {
                    width = Some(quad(&ws[..]).ok_or(())?);
                }
            }
        } else {
            return Err(());
        }
    }
    let vals = [
        source.unwrap_or_else(|| "none".into()),
        slice.unwrap_or_else(|| "100%".into()),
        width.unwrap_or_else(|| "1".into()),
        outset.unwrap_or_else(|| "0".into()),
        repeat.unwrap_or_else(|| "stretch".into()),
    ];
    let mut it = vals.into_iter();
    Ok(BORDER_IMAGE.map(|p| (p.to_string(), it.next().unwrap())))
}

/// What `border` resets [`BORDER_IMAGE`] to (Chromium 159 stores the values; 141 stored `initial`).
const BORDER_IMAGE_INITIAL: [&str; 5] = ["none", "100%", "1", "0", "stretch"];

/// SR1030: Blink's `border-image` serialization from the five stored longhands, as Chromium 159 writes it: the source
/// alone while the other four are initial, else all five (`none 30 / 1 / 5px stretch`).
fn border_image_serialize(vals: &[&str]) -> Option<String> {
    let [src, slice, width, outset, repeat] = vals else { return None };
    if vals[1..] == BORDER_IMAGE_INITIAL[1..] {
        return Some(src.to_string());
    }
    Some(format!("{src} {slice} / {width} / {outset} {repeat}"))
}

#[cfg(test)]
mod border_image_tests {
    use super::*;

    /// The five longhands `css` leaves in a parsed block, in [`BORDER_IMAGE`] order.
    fn five(css: &str) -> Vec<String> {
        let b = Block::parse(css);
        BORDER_IMAGE.iter().map(|p| b.get(p)).collect()
    }

    #[test]
    fn border_image_chromium_case() {
        let css = "border-image: url(a.png) 30 / 10px round";
        assert_eq!(five(css), ["url(\"a.png\")", "30", "10px", "0", "round"]);
        assert_eq!(Block::parse(css).get("border-image"), "url(\"a.png\") 30 / 10px / 0 round");
    }

    #[test]
    fn border_image_none_takes_the_initials() {
        assert_eq!(five("border-image: none"), ["none", "100%", "1", "0", "stretch"]);
        assert_eq!(Block::parse("border-image: none").get("border-image"), "none");
    }

    #[test]
    fn border_image_source_alone() {
        assert_eq!(five("border-image: url(a.png)"), ["url(\"a.png\")", "100%", "1", "0", "stretch"]);
        assert_eq!(Block::parse("border-image: url(a.png)").get("border-image"), "url(\"a.png\")");
    }

    #[test]
    fn border_image_every_part() {
        let css = "border-image: 30 fill / 10px 20px / 5px space";
        assert_eq!(five(css), ["none", "30 fill", "10px 20px", "5px", "space"]);
        assert_eq!(Block::parse(css).get("border-image"), "none 30 fill / 10px 20px / 5px space");
    }

    #[test]
    fn border_image_omitted_width_is_written() {
        let css = "border-image: 30 / / 5px";
        assert_eq!(five(css), ["none", "30", "1", "5px", "stretch"]);
        assert_eq!(Block::parse(css).get("border-image"), "none 30 / 1 / 5px stretch");
    }

    /// Chromium 159.0.8154.112: `border` leaves the values, not the keyword, and still reads back whole over either.
    #[test]
    fn border_leaves_border_image_none() {
        let b = Block::parse("border: 1px solid red; border-left-width: 5px");
        assert_eq!((b.get("border-image").as_str(), b.get("border-image-slice").as_str()), ("none", "100%"));
        assert_eq!(b.get("border"), "");
        for css in ["border: 1px solid red", "border: 1px solid red; border-image: initial", "border: 1px solid red; border-image-source: initial"] {
            assert_eq!(Block::parse(css).get("border"), "1px solid red", "{css}");
        }
    }

    #[test]
    fn border_image_css_wide_reaches_the_five() {
        assert_eq!(five("border-image: inherit"), ["inherit"; 5]);
        assert_eq!(Block::parse("border-image: inherit").get("border-image"), "inherit");
    }

    #[test]
    fn border_image_invalid_is_dropped() {
        for bad in ["10px 10px 10px 10px 10px 10px", "30 /", "round round round", "fill", "30 / 10px /"] {
            assert!(Block::parse(&format!("border-image: {bad}")).decls.is_empty(), "{bad} is dropped");
        }
    }

    #[test]
    fn border_image_longhands_round_trip() {
        let b = Block::parse(
            "border-image-source: url(a.png); border-image-slice: 30; border-image-width: 10px; border-image-outset: 0; border-image-repeat: round",
        );
        assert_eq!(b.serialize(), "border-image: url(\"a.png\") 30 / 10px / 0 round;");
    }

    #[test]
    fn border_image_keeps_the_border_reset_guard() {
        let b = Block::parse("border: 1px solid red; border-image: url(a.png) 30");
        assert_eq!(b.get("border"), "");
        assert_eq!(b.serialize(), "border-width: 1px; border-style: solid; border-color: red; border-image: url(\"a.png\") 30 / 1 / 0 stretch;");
    }
}

// ---- AETHERFONTSYNTHESISPOSITION (LEDGER SR1080): css-fonts-4 §6.4 font-synthesis-position in the CSSOM (named tail block) ----

#[cfg(test)]
mod font_synthesis_position_tests {
    use super::*;

    /// AETHERFONTSYNTHESISPOSITION (SR1080): the shorthand's `position` word reaches its longhand and reads back in
    /// canonical order (it was dropped whole before: `position` was no keyword).
    #[test]
    fn cssom_font_synthesis_position_shorthand_round_trip() {
        let b = Block::parse("font-synthesis: weight position");
        assert_eq!(b.get("font-synthesis"), "weight position");
        assert_eq!(b.get("font-synthesis-position"), "auto");
        assert_eq!(b.get("font-synthesis-small-caps"), "none");
        let b = Block::parse("font-synthesis: weight style");
        assert_eq!(b.get("font-synthesis-position"), "none", "a word the shorthand omits is none");
    }

    /// AETHERFONTSYNTHESISPOSITION (SR1080): the longhand reads back `none` / `auto`; an invalid value is dropped.
    #[test]
    fn cssom_font_synthesis_position_longhand() {
        assert_eq!(Block::parse("font-synthesis-position: none").get("font-synthesis-position"), "none");
        assert_eq!(Block::parse("font-synthesis-position: AUTO").get("font-synthesis-position"), "auto");
        assert!(Block::parse("font-synthesis-position: sub").decls.is_empty(), "bogus is dropped");
    }

    /// AETHERFONTSYNTHESISPOSITION (SR1080): the table row has four longhands; `none` expands to four `none`.
    #[test]
    fn cssom_font_synthesis_position_table_row() {
        assert_eq!(longhands("font-synthesis").map(|l| l.len()), Some(4));
        assert_eq!(shorthands_of("font-synthesis-position"), vec!["font-synthesis"]);
        let pairs = expand("font-synthesis", &css_core::parser::parse_component_values("none")).unwrap();
        assert_eq!(pairs.len(), 4);
        assert!(pairs.iter().all(|(_, v)| v == "none"));
        assert_eq!(pairs[3].0, "font-synthesis-position");
    }

    /// AETHERFONTSYNTHESISPOSITION (SR1080): the longhand's initial is `none` (css-fonts-4 §6.4), so the shorthand's
    /// initial serialization stays `weight style small-caps`; four `auto` longhands (what `font_synthesis_computed`
    /// serializes for a box declaring only `font-synthesis-position: auto`) read `weight style small-caps position`.
    #[test]
    fn cssom_font_synthesis_position_initial_and_computed_words() {
        assert_eq!(initial_value("font-synthesis-position"), "none");
        assert_eq!(shorthand_from("font-synthesis", |l| initial_value(l).to_string()).as_deref(), Some("weight style small-caps"), "the shorthand's initial is serialized from its longhands (the table road; composed at the fold: trunk dropped the literal)");
        let mut b = Block::default();
        for (l, v) in [("font-synthesis-weight", "auto"), ("font-synthesis-style", "auto"), ("font-synthesis-small-caps", "auto"), ("font-synthesis-position", "auto")] {
            b.decls.push(Decl { name: l.to_string(), value: v.to_string(), important: false });
        }
        assert_eq!(serialize_shorthand(&b, "font-synthesis").map(|x| x.0), Some("weight style small-caps position".to_string()));
        b.decls[3].value = "none".to_string();
        assert_eq!(serialize_shorthand(&b, "font-synthesis").map(|x| x.0), Some("weight style small-caps".to_string()));
    }
}

// ---- AETHERCSSOMSHORTHANDTABLESERIALIZE (LEDGER SR1078): the plain n-value serialization rules as table data (named tail block) ----

/// AETHERCSSOMSHORTHANDTABLESERIALIZE (SR1078): the shorthands whose serialization is the plain n-value collapse —
/// n = 4 (top right bottom left: 4 -> 1-4 values through [`four_serialize`]) or n = 2 (2 -> 1-2 values). Each name is a
/// [`SHORTHANDS`] row with exactly n longhands; every other row has a grammar arm in [`serialize_shorthand`]. The
/// `shorthand_table_serialize_*` tests pin both, so a new 2- or 4-longhand row cannot silently read "".
const PLAIN_N: &[(&str, u8)] = &[
    ("overscroll-behavior", 2), // AETHERINPUTKEYPATH (SR1296)
    ("margin", 4),
    ("padding", 4),
    ("inset", 4),
    ("border-width", 4),
    ("border-style", 4),
    ("border-color", 4),
    ("border-radius", 4),
    ("gap", 2),
    ("overflow", 2),
    ("place-content", 2),
    ("place-items", 2),
    ("place-self", 2),
];

/// The plain n-value serialization of a [`PLAIN_N`] shorthand's longhand values (in [`SHORTHANDS`] order).
fn plain_serialize(n: u8, vals: &[&str]) -> String {
    match n {
        4 => four_serialize([vals[0], vals[1], vals[2], vals[3]]),
        2 if vals[0] == vals[1] => vals[0].to_string(),
        2 => format!("{} {}", vals[0], vals[1]),
        _ => vals.join(" "),
    }
}

#[cfg(test)]
mod shorthand_table_serialize_tests {
    use super::*;

    /// The rows whose serialization is a hand-written grammar arm in [`serialize_shorthand`].
    const GRAMMAR: [&str; 11] = [
        "border", "border-image", "border-top", "border-right", "border-bottom", "border-left", "font-synthesis", "flex",
        "outline", "background", "text-decoration",
    ];

    fn get(css: &str, sh: &str) -> String {
        Block::parse(css).get(sh)
    }

    #[test]
    fn shorthand_table_serialize_plain_rows_are_table_rows() {
        for (i, (sh, n)) in PLAIN_N.iter().enumerate() {
            assert!(PLAIN_N[..i].iter().all(|(s, _)| s != sh), "{sh} is one PLAIN_N row");
            assert!(*n == 2 || *n == 4, "{sh}: n is 2 or 4");
            assert_eq!(longhands(sh).map(|ls| ls.len()), Some(*n as usize), "{sh} has {n} longhands");
        }
    }

    #[test]
    fn shorthand_table_serialize_every_row_has_a_road() {
        for (sh, ls) in SHORTHANDS {
            let plain = PLAIN_N.iter().any(|(s, _)| s == sh);
            let grammar = GRAMMAR.contains(sh);
            assert!(plain != grammar, "{sh} is in exactly one of PLAIN_N / GRAMMAR");
            if (ls.len() == 2 || ls.len() == 4) && !grammar {
                assert!(plain, "{sh}: a 2/4-longhand row with no grammar arm is PLAIN_N");
            }
        }
    }

    #[test]
    fn shorthand_table_serialize_margin() {
        assert_eq!(get("margin: 1px 2px 3px 4px", "margin"), "1px 2px 3px 4px");
        assert_eq!(get("margin: 1px 2px 1px 2px", "margin"), "1px 2px");
        assert_eq!(get("margin: 1px 2px 3px", "margin"), "1px 2px 3px");
        assert_eq!(get("margin: 3px 3px 3px 3px", "margin"), "3px");
    }

    #[test]
    fn shorthand_table_serialize_gap() {
        assert_eq!(get("gap: 5px 5px", "gap"), "5px");
        assert_eq!(get("gap: 5px 10px", "gap"), "5px 10px");
    }

    #[test]
    fn shorthand_table_serialize_overflow() {
        assert_eq!(get("overflow: hidden hidden", "overflow"), "hidden");
        assert_eq!(get("overflow: hidden auto", "overflow"), "hidden auto");
    }

    #[test]
    fn shorthand_table_serialize_border_radius() {
        assert_eq!(get("border-radius: 4px", "border-radius"), "4px");
        let css = "border-top-left-radius: 1px; border-top-right-radius: 2px; border-bottom-right-radius: 1px; border-bottom-left-radius: 2px";
        assert_eq!(get(css, "border-radius"), "1px 2px");
    }

    #[test]
    fn shorthand_table_serialize_grammar_unmoved() {
        assert_eq!(get("border: 1px solid red", "border"), "1px solid red");
        assert_eq!(get("outline: red solid 1px", "outline"), "1px solid red");
        assert_eq!(get("flex: 1 2 10px", "flex"), "1 2 10px");
        assert_eq!(get("background: red", "background"), "red");
    }

    #[test]
    fn shorthand_table_serialize_missing_longhand() {
        assert_eq!(get("margin-top: 1px; margin-right: 1px; margin-bottom: 1px", "margin"), "");
        assert_eq!(get("margin-top: 1px; margin-right: 1px; margin-bottom: 1px; margin-left: 1px !important", "margin"), "");
        assert_eq!(get("gap: 5px; column-gap: 6px !important", "gap"), "");
    }
}

// ---- AETHERCSSOMSHORTHANDTABLEEXPAND (LEDGER SR1083): the plain n-value expansion through PLAIN_N (named tail block) ----

/// AETHERCSSOMSHORTHANDTABLEEXPAND (SR1083): a [`PLAIN_N`] shorthand's n (SR1078's serialize lookup as a fn).
fn plain_n(sh: &str) -> Option<u8> {
    PLAIN_N.iter().find(|(s, _)| *s == sh).map(|&(_, n)| n)
}

/// The plain n-value expansion of a [`PLAIN_N`] shorthand: every token through the shorthand's own validator `one`
/// (any refusal refuses the declaration), 1-4 values through [`four`] (n = 4) or the 1-2 collapse (n = 2), zipped
/// with its [`SHORTHANDS`] longhands.
fn plain_expand(prop: &str, n: u8, toks: &[CV], one: impl Fn(&CV) -> Option<String>) -> Result<Vec<(String, String)>, ()> {
    let vals: Vec<String> = split_values(toks).iter().map(|c| one(c)).collect::<Option<Vec<String>>>().ok_or(())?;
    let vals: Vec<String> = match (n, vals.len()) {
        (4, _) => four(&vals).ok_or(())?.to_vec(),
        (2, 1) => vec![vals[0].clone(), vals[0].clone()],
        (2, 2) => vals,
        _ => return Err(()),
    };
    Ok(longhands(prop).ok_or(())?.into_iter().zip(vals).collect())
}

#[cfg(test)]
mod shorthand_table_expand_tests {
    use super::*;

    /// Four distinct valid tokens of a [`PLAIN_N`] shorthand (the first n are used).
    fn sample(sh: &str) -> [&'static str; 4] {
        match sh {
            "border-style" => ["solid", "dotted", "dashed", "double"],
            "border-color" => ["red", "lime", "blue", "yellow"],
            "gap" => ["5px", "10px", "", ""],
            "overflow" => ["hidden", "auto", "", ""],
            "overscroll-behavior" => ["contain", "none", "", ""], // AETHERINPUTKEYPATH (SR1296)
            "place-content" | "place-items" | "place-self" => ["center", "start", "", ""],
            _ => ["1px", "2px", "3px", "4px"],
        }
    }

    fn values(sh: &str, k: usize) -> String {
        sample(sh)[..k].join(" ")
    }

    fn expand_str(prop: &str, value: &str) -> Result<Vec<(String, String)>, ()> {
        expand(prop, &css_core::parser::parse_component_values(value))
    }

    fn pairs(prop: &str, value: &str) -> Vec<(String, String)> {
        expand_str(prop, value).unwrap_or_else(|_| panic!("{prop}: {value} expands"))
    }

    fn get(p: &[(String, String)], name: &str) -> String {
        p.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_default()
    }

    #[test]
    fn shorthand_table_expand_every_row_one_and_n() {
        for &(sh, n) in PLAIN_N {
            let n = n as usize;
            let want = longhands(sh).unwrap();
            let one = pairs(sh, sample(sh)[0]);
            assert_eq!(one.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>(), want, "{sh}: one value names");
            assert!(one.iter().all(|(_, v)| *v == one[0].1), "{sh}: one value is every longhand");
            let all = pairs(sh, &values(sh, n));
            assert_eq!(all.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>(), want, "{sh}: n values names");
            for (i, (_, v)) in all.iter().enumerate() {
                assert!(all[..i].iter().all(|(_, w)| w != v), "{sh}: n values are distinct");
            }
            assert_eq!(all.len(), n, "{sh}: n longhands");
        }
    }

    #[test]
    fn shorthand_table_expand_margin_two() {
        let p = pairs("margin", "1px 2px");
        assert_eq!((get(&p, "margin-top"), get(&p, "margin-bottom")), ("1px".to_string(), "1px".to_string()));
        assert_eq!((get(&p, "margin-left"), get(&p, "margin-right")), ("2px".to_string(), "2px".to_string()));
    }

    #[test]
    fn shorthand_table_expand_border_style_two() {
        let p = pairs("border-style", "solid none");
        let got: Vec<&str> = p.iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(got, ["solid", "none", "solid", "none"]);
    }

    #[test]
    fn shorthand_table_expand_border_color_three() {
        let p = pairs("border-color", "red lime blue");
        assert_eq!(p.len(), 4);
        assert_eq!(get(&p, "border-left-color"), get(&p, "border-right-color"));
        assert_ne!(get(&p, "border-top-color"), get(&p, "border-bottom-color"));
        assert_ne!(get(&p, "border-top-color"), get(&p, "border-right-color"));
    }

    #[test]
    fn shorthand_table_expand_gap_overflow_two() {
        let p = pairs("gap", "5px 10px");
        assert_eq!((get(&p, "row-gap"), get(&p, "column-gap")), ("5px".to_string(), "10px".to_string()));
        let p = pairs("overflow", "hidden auto");
        assert_eq!((get(&p, "overflow-x"), get(&p, "overflow-y")), ("hidden".to_string(), "auto".to_string()));
    }

    #[test]
    fn shorthand_table_expand_border_radius_four() {
        let p = pairs("border-radius", "1px 2px 3px 4px");
        let got: Vec<(&str, &str)> = p.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
        assert_eq!(
            got,
            [
                ("border-top-left-radius", "1px"),
                ("border-top-right-radius", "2px"),
                ("border-bottom-right-radius", "3px"),
                ("border-bottom-left-radius", "4px"),
            ]
        );
    }

    #[test]
    fn shorthand_table_expand_bad_token_refuses() {
        for &(sh, n) in PLAIN_N {
            let n = n as usize;
            for bad in 0..n {
                let mut toks: Vec<&str> = sample(sh)[..n].to_vec();
                toks[bad] = "7";
                let value = toks.join(" ");
                let mut b = Block::parse("color: red");
                let before = b.serialize();
                assert!(!b.set(sh, &css_core::parser::parse_component_values(&value), false), "{sh}: {value} refused");
                assert_eq!(b.serialize(), before, "{sh}: {value} leaves the block unchanged");
            }
        }
    }

    #[test]
    fn shorthand_table_expand_too_many_refused() {
        for &(sh, n) in PLAIN_N {
            let s = sample(sh);
            let value = if n == 4 { format!("{} {}", s.join(" "), s[0]) } else { format!("{} {} {}", s[0], s[1], s[0]) };
            assert!(expand_str(sh, &value).is_err(), "{sh}: {value} refused");
        }
    }

    #[test]
    fn shorthand_table_expand_round_trip() {
        for &(sh, n) in PLAIN_N {
            let value = values(sh, n as usize);
            let first = pairs(sh, &value);
            let mut b = Block::default();
            assert!(b.set(sh, &css_core::parser::parse_component_values(&value), false), "{sh}: {value} sets");
            let s = b.get(sh);
            assert_eq!(pairs(sh, &s), first, "{sh}: {value} -> {s} -> expand is identity");
        }
    }

    #[test]
    fn shorthand_table_expand_radius_slash() {
        let p = pairs("border-radius", "1px / 2px"); // SR1186: the `/` form expands to four two-component corners (was opaque)
        let want: Vec<(String, String)> = ["border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius"].iter().map(|l| (l.to_string(), "1px 2px".to_string())).collect();
        assert_eq!(p, want);
    }
}

// ---- AETHERCSSOMPLACEEXPAND (LEDGER SR1087): place-* as PLAIN_N n = 2 rows (named tail block) ----

/// AETHERCSSOMPLACEEXPAND (SR1087): css-align-3 §6.4 / §7.4 / §8.3's two-longhand shorthands (align-* then justify-*),
/// the [`SHORTHANDS`] rows past SR786's capture; each is a [`PLAIN_N`] n = 2 row expanded through [`alignment_expand`] (SR1102).
#[cfg(test)]
const PLACE_SHORTHANDS: [&str; 3] = ["place-content", "place-items", "place-self"];

#[cfg(test)]
mod cssom_place_tests {
    use super::*;

    fn cv(value: &str) -> Vec<CV> {
        css_core::parser::parse_component_values(value)
    }

    #[test]
    fn cssom_place_items_one_value_sets_both() {
        let b = Block::parse("place-items: center");
        assert_eq!(b.get("align-items"), "center");
        assert_eq!(b.get("justify-items"), "center");
        assert_eq!(b.get("place-items"), "center");
    }

    #[test]
    fn cssom_place_content_two_values() {
        let b = Block::parse("place-content: start end");
        assert_eq!(b.get("align-content"), "start");
        assert_eq!(b.get("justify-content"), "end");
        assert_eq!(b.get("place-content"), "start end");
    }

    #[test]
    fn cssom_place_self_two_values() {
        let b = Block::parse("place-self: center start");
        assert_eq!((b.get("align-self"), b.get("justify-self")), ("center".to_string(), "start".to_string()));
        assert_eq!(b.get("place-self"), "center start");
    }

    #[test]
    fn cssom_place_camel_case_setter_expands() {
        assert_eq!(prop_from_attr("placeSelf"), "place-self");
        assert_eq!(prop_from_attr("placeItems"), "place-items");
        assert_eq!(prop_from_attr("placeContent"), "place-content");
        let mut b = Block::default();
        assert!(b.set(&prop_from_attr("placeSelf"), &cv("auto"), false));
        assert_eq!((b.get("align-self"), b.get("justify-self")), ("auto".to_string(), "auto".to_string()));
        assert_eq!(b.get("place-self"), "auto");
    }

    #[test]
    fn cssom_place_remove_removes_both() {
        let mut b = Block::parse("place-content: center; color: red");
        assert!(b.remove("place-content"));
        assert_eq!(b.get("align-content"), "");
        assert_eq!(b.get("justify-content"), "");
        assert_eq!(b.serialize(), "color: red;");
    }

    #[test]
    fn cssom_place_three_values_refused() {
        let mut b = Block::parse("color: red");
        let before = b.serialize();
        assert!(!b.set("place-items", &cv("center start end"), false));
        assert_eq!(b.serialize(), before);
    }

    /// AETHERCSSOMALIGNWORDSONE (SR1102) flipped this pin: place-* and the align-* longhands validate through layout_core's
    /// alignment grammar ([`alignment_expand`]), so an unknown identifier is REFUSED (it was stored to both longhands).
    #[test]
    fn cssom_place_ident_only_validator() {
        let b = Block::parse("place-items: bogus");
        assert_eq!((b.get("align-items"), b.get("justify-items")), (String::new(), String::new()), "SR1102: refused (was stored)");
        let mut b = Block::default();
        assert!(!b.set("place-items", &cv("10px"), false));
        assert!(!b.set("place-self", &cv("center 7"), false));
        assert_eq!(b.serialize(), "");
    }

    #[test]
    fn cssom_place_css_wide_and_case() {
        let b = Block::parse("place-items: inherit");
        assert_eq!((b.get("align-items"), b.get("justify-items")), ("inherit".to_string(), "inherit".to_string()));
        assert_eq!(b.get("place-items"), "inherit");
        assert_eq!(Block::parse("place-self: CENTER Start").get("place-self"), "center start");
    }

    #[test]
    fn cssom_place_css_text_round_trip() {
        assert_eq!(Block::parse("align-items: center; justify-items: center").serialize(), "place-items: center;");
        assert_eq!(Block::parse("place-self: auto start").serialize(), "place-self: auto start;");
        assert_eq!(Block::parse("align-items: center").serialize(), "align-items: center;");
        assert_eq!(Block::parse("place-content: center; justify-content: end").serialize(), "place-content: center end;");
    }

    #[test]
    fn cssom_place_table_pins() {
        assert_eq!(SHORTHANDS.len(), 24); // AETHERINPUTKEYPATH (SR1296): + overscroll-behavior
        assert_eq!(PLAIN_N.len(), 13);
        for (sh, a, j) in [
            ("place-content", "align-content", "justify-content"),
            ("place-items", "align-items", "justify-items"),
            ("place-self", "align-self", "justify-self"),
        ] {
            assert!(PLACE_SHORTHANDS.contains(&sh));
            assert_eq!(plain_n(sh), Some(2), "{sh}");
            assert_eq!(longhands(sh), Some(vec![a.to_string(), j.to_string()]), "{sh}");
            assert_eq!(shorthands_of(a), vec![sh]);
            assert_eq!(shorthands_of(j), vec![sh]);
        }
    }
}

// ---- AETHERCSSOMBOUNDINGSTICKY (LEDGER SR1144): a stuck sticky box's CSSOM rects read at its held place (named tail block) ----

/// AETHERCSSOMBOUNDINGSTICKY (SR1144): the sticky root that moves box `t` (border-box origin (`x`, `y`) in document space,
/// before any fixed origin), and the root's parent document origin (`placed_origin`'s `abs`): a fixed box drops the hold
/// (the painter places it against the viewport); otherwise the parent's hold is inherited (the painter places
/// descendants from the parent's placed origin); otherwise a sticky box outside any pinned subtree starts one. SR1173: the
/// record names `t` ITSELF (the box whose `layout_core::scroll::sticky_shift` moves it, every nested hold included).
/// Records `t`'s hold in `hold_of` for its children (the walk pops a parent before its children).
#[allow(clippy::too_many_arguments)]
fn sticky_hold(
    tree: &crate::layout::LayoutTree,
    t: taffy::NodeId,
    x: f32,
    y: f32,
    l: &taffy::Layout,
    pin: (bool, bool),
    fixed: bool,
    hold_of: &mut HashMap<taffy::NodeId, (taffy::NodeId, (f32, f32))>,
) -> Option<(taffy::NodeId, (f32, f32))> {
    if fixed {
        return None;
    }
    let inherited = tree.taffy.parent(t).and_then(|p| hold_of.get(&p).copied());
    let sticky = pin == (false, false) && tree.paint_map.get(&t).and_then(|p| p.position_kind) == Some(4);
    let hold = (inherited.is_some() || sticky).then_some((t, (x - l.location.x, y - l.location.y))); // AETHERCSSOMBOUNDINGSTICKYNESTED (SR1173): the box itself, not the outermost root
    if let Some(h) = hold {
        hold_of.insert(t, h);
    }
    hold
}

/// AETHERCSSOMBOUNDINGSTICKY (SR1144): element `id`'s flow origin (`x`, `y`) shifted by its box's sticky hold for the
/// current `scroll` — AETHERCSSOMBOUNDINGSTICKYNESTED (SR1173): layout_core's ONE rule, `scroll::sticky_shift` (painted −
/// flow for the whole ancestor chain, every nested sticky hold included) at the painter's truncated scroll and viewport
/// size, over the flush tree carrying the live panel offsets ([`flushed_live_scroll`]). Unchanged outside every sticky subtree.
fn sticky_held_at(f: &Flushed, id: NodeId, x: f32, y: f32, scroll: (f64, f64)) -> (f32, f32) {
    let Some(&(t, _)) = f.held.get(&id) else { return (x, y) };
    let (vw, vh) = page(|p| p.viewport);
    let (dx, dy) = layout_core::scroll::sticky_shift(&f.tree, t, (scroll.0 as i32 as f32, scroll.1 as i32 as f32), (vw as f32, vh as f32));
    (x + dx, y + dy)
}

// ---- AETHERCSSOMALIGNWORDSONE (LEDGER SR1102): place-* and the six align longhands through layout_core's alignment grammar (named tail block) ----

/// AETHERCSSOMALIGNWORDSONE (SR1102): a place-* shorthand or an align- / justify- content / items / self longhand.
/// Idents only (lowercased), grouped into alignment values through `layout_core::css::alignment_words` (`safe center` /
/// `first baseline` is ONE value), 1..=n groups for its n longhands (a shorthand's one value fills both halves), each
/// (longhand, value) through `layout_core::css::alignment_valid`; any refusal refuses the declaration.
fn alignment_expand(prop: &str, toks: &[CV]) -> Result<Vec<(String, String)>, ()> {
    let words: Vec<String> = split_values(toks).iter().map(|c| ident_of(c).map(|i| i.to_ascii_lowercase())).collect::<Option<Vec<String>>>().ok_or(())?;
    let mut groups: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let pair = words.get(i + 1).map(|b| format!("{} {}", words[i], b)).filter(|p| layout_core::css::alignment_words(p).is_some());
        i += if pair.is_some() { 2 } else { 1 };
        groups.push(pair.unwrap_or_else(|| words[i - 1].clone()));
    }
    let ls = longhands(prop).unwrap_or_else(|| vec![prop.to_string()]);
    if groups.is_empty() || groups.len() > ls.len() {
        return Err(());
    }
    let out: Vec<(String, String)> = ls.into_iter().enumerate().map(|(k, l)| (l, groups[k.min(groups.len() - 1)].clone())).collect();
    if out.iter().all(|(l, v)| layout_core::css::alignment_valid(l, v)) { Ok(out) } else { Err(()) }
}

#[cfg(test)]
mod cssom_align_words_one_tests {
    use super::*;

    fn cv(value: &str) -> Vec<CV> {
        css_core::parser::parse_component_values(value)
    }

    fn pair(b: &Block, a: &str, j: &str) -> (String, String) {
        (b.get(a), b.get(j))
    }

    #[test]
    fn cssom_align_words_one_place_items_safe_center() {
        let b = Block::parse("place-items: safe center");
        assert_eq!(pair(&b, "align-items", "justify-items"), ("safe center".to_string(), "safe center".to_string()), "one group, both halves (was safe / center)");
        assert_eq!(b.get("place-items"), "safe center");
    }

    #[test]
    fn cssom_align_words_one_place_content_two_groups() {
        let b = Block::parse("place-content: first baseline space-between");
        assert_eq!(pair(&b, "align-content", "justify-content"), ("first baseline".to_string(), "space-between".to_string()));
        assert_eq!(b.get("place-content"), "first baseline space-between");
        let b = Block::parse("place-content: unsafe end safe start");
        assert_eq!(pair(&b, "align-content", "justify-content"), ("unsafe end".to_string(), "safe start".to_string()));
    }

    #[test]
    fn cssom_align_words_one_place_self_unchanged() {
        let b = Block::parse("place-self: center start");
        assert_eq!(pair(&b, "align-self", "justify-self"), ("center".to_string(), "start".to_string()));
        assert_eq!(b.get("place-self"), "center start");
    }

    #[test]
    fn cssom_align_words_one_bogus_refused() {
        let mut b = Block::parse("color: red");
        for (p, v) in [("place-items", "bogus"), ("align-items", "bogus"), ("align-items", "space-between"), ("align-items", "auto"), ("justify-content", "first baseline"), ("align-self", "left"), ("align-content", "safe"), ("place-items", "safe safe center")] {
            assert!(!b.set(p, &cv(v), false), "{p}: {v} refused (armed: it was stored)");
        }
        assert_eq!(b.serialize(), "color: red;");
    }

    #[test]
    fn cssom_align_words_one_longhands_stored() {
        let mut b = Block::default();
        for (p, v) in [("align-items", "safe center"), ("justify-content", "space-evenly"), ("justify-self", "LEFT"), ("align-self", "last baseline"), ("justify-items", "self-end")] {
            assert!(b.set(p, &cv(v), false), "{p}: {v} stored");
            assert_eq!(b.get(p), v.to_ascii_lowercase(), "{p}: {v} is one value");
        }
    }

    #[test]
    fn cssom_align_words_one_three_groups_refused() {
        let mut b = Block::default();
        for v in ["safe center start end", "center start end", "first baseline center end"] {
            assert!(!b.set("place-items", &cv(v), false), "{v}: three groups refused");
        }
        assert!(!b.set("align-items", &cv("center start"), false), "a longhand takes one group");
        assert_eq!(b.serialize(), "");
    }

    #[test]
    fn cssom_align_words_one_round_trip_collapses() {
        assert_eq!(Block::parse("align-items: safe center; justify-items: safe center").serialize(), "place-items: safe center;");
        assert_eq!(Block::parse("align-content: first baseline; justify-content: space-between").serialize(), "place-content: first baseline space-between;");
        assert_eq!(Block::parse("align-items: safe center; justify-items: center").get("place-items"), "safe center center");
        assert_eq!(Block::parse("place-items: safe center center").get("justify-items"), "center");
    }

    /// The pin: every word each layout_core arm maps (the justify-content arm, apply_align_content, self_alignment), and
    /// its safe / first-baseline forms, is valid for that property; every value alignment_valid takes, alignment_words takes.
    #[test]
    fn cssom_align_words_one_superset_of_layout_arms() {
        use layout_core::css::{alignment_valid, alignment_words};
        let jc: &[&str] = &["center", "flex-end", "end", "flex-start", "start", "normal", "space-between", "space-around", "space-evenly", "safe center", "unsafe end"];
        let ac: &[&str] = &["normal", "flex-start", "start", "flex-end", "end", "center", "stretch", "space-between", "space-around", "space-evenly", "safe center", "first baseline"];
        let items: &[&str] = &["center", "flex-end", "end", "flex-start", "start", "baseline", "stretch", "normal", "first baseline", "last baseline", "safe center"];
        for (props, words) in [(&["justify-content"][..], jc), (&["align-content"][..], ac), (&["align-items", "justify-items", "align-self", "justify-self"][..], items)] {
            for p in props {
                for w in words {
                    assert!(alignment_valid(p, w), "{p}: {w} (the layout arm maps it)");
                }
            }
        }
        for p in ["align-self", "justify-self"] {
            assert!(alignment_valid(p, "auto"), "{p}: auto");
        }
        let probe = ["bogus", "safe", "left", "right", "self-start", "safe left", "auto", "safe stretch", "safe space-between", "baseline first", "center start", "a b c"];
        for p in ["align-content", "justify-content", "align-items", "justify-items", "align-self", "justify-self"] {
            for w in jc.iter().chain(ac).chain(items).chain(probe.iter()) {
                assert!(!alignment_valid(p, w) || alignment_words(w).is_some(), "{p}: {w} valid only through alignment_words");
            }
            assert!(!alignment_valid(p, "bogus"), "{p}: bogus refused");
        }
    }
}

// ---- AETHERCSSOMOFFSETTOPSTICKY (LEDGER SR1149): offsetTop / offsetLeft read a stuck sticky box at its held place (named tail block) ----

/// AETHERCSSOMOFFSETTOPSTICKY (SR1149): element `el`'s first border-box rect in document space with its origin through
/// SR1144's ONE read-time hold ([`sticky_held_at`] at the page's scroll: document space, before any scroll subtraction),
/// so `box_metric`'s offsetTop / offsetLeft read a stuck sticky box (and its subtree) where it is painted, as
/// getBoundingClientRect does. Width and height are untouched (a hold moves, it does not resize). Read for both the
/// element and its offsetParent: inside the parent's own stuck subtree both shift equally and the difference holds.
fn offset_held_first(f: &Flushed, el: usize) -> Option<(f32, f32, f32, f32)> {
    let (x, y, w, h) = f.boxes.get(&NodeId(el)).and_then(|v| offset_fragments(v))?; // AETHERTEXTINDENTFIRSTLINE (SR1282): was v.first(); an inline's offset size is its fragments' union
    let (x, y) = sticky_held_at(f, NodeId(el), x, y, page(|p| p.scroll));
    Some((x, y, w, h))
}

// ---- AETHERCSSOMSHORTHANDTABLEINITIAL (LEDGER SR1086): a shorthand's initial derived from its longhands' initials (named tail block) ----

/// AETHERCSSOMSHORTHANDTABLEINITIAL (SR1086): a [`SHORTHANDS`] row's initial value, DERIVED: a [`Block`] of the row's
/// longhands each at its own [`initial_value`], serialized by [`serialize_shorthand`] — so a shorthand's initial and
/// its longhands' rows cannot disagree. None for a name that is not a row, for a row with a longhand that has no
/// initial row (its value is the report's or has no static form), and for a row whose grammar does not serialize at
/// initial (owed AETHER-CSSOM-INITIAL-GRAMMAR-ROWS). Built on SR1092's [`shorthand_from`].
fn shorthand_initial(sh: &str) -> Option<String> {
    shorthand_from(sh, |l| initial_value(l).to_string())
}

/// The initial value of `prop` as getComputedStyle serializes it: a shorthand's derived through
/// [`shorthand_initial`], else the longhand's [`initial_value`] row ("" for a property with neither).
fn initial_of(prop: &str) -> String {
    shorthand_initial(prop).unwrap_or_else(|| initial_value(prop).to_string())
}

#[cfg(test)]
mod shorthand_table_initial_tests {
    use super::*;

    /// The rows whose longhands have no static initial row (colours resolve currentcolor per element; border-image-*
    /// and most background-* have no `initial_value` row), so they read "" (owed AETHER-CSSOM-INITIAL-GRAMMAR-ROWS).
    const NOT_DERIVED: [&str; 10] =
        ["border", "border-image", "border-color", "border-top", "border-right", "border-bottom", "border-left", "outline", "background", "text-decoration"];

    #[test]
    fn shorthand_table_initial_rows_derive() {
        for (sh, _) in SHORTHANDS {
            let got = shorthand_initial(sh);
            if NOT_DERIVED.contains(sh) {
                assert_eq!(got, None, "{sh}: a named non-deriving row");
            } else {
                assert!(got.as_deref().is_some_and(|v| !v.is_empty()), "{sh}: derives a non-empty initial, got {got:?}");
            }
        }
        for sh in NOT_DERIVED {
            assert!(SHORTHANDS.iter().any(|(s, _)| *s == sh), "{sh} is a SHORTHANDS row");
        }
    }

    /// SR1092: no shorthand row is kept — `overflow` reads `visible` through `computed_value`'s fallback composing its two
    /// longhands (`shorthand_computed`), so the exception SR1086 kept is gone.
    #[test]
    fn shorthand_table_initial_no_shorthand_in_initial_value() {
        for (sh, _) in SHORTHANDS {
            assert_eq!(initial_value(sh), "", "{sh}: no hand-written shorthand row in initial_value");
        }
    }

    #[test]
    fn shorthand_table_initial_byte_identity() {
        // The two literals initial_value carried before SR1086.
        assert_eq!(initial_of("font-synthesis"), "weight style small-caps");
        assert_eq!(initial_of("overflow"), "visible");
    }

    #[test]
    fn shorthand_table_initial_pins() {
        for (prop, want) in [
            ("gap", "normal"),
            ("margin", "0px"),
            ("padding", "0px"),
            ("overflow", "visible"),
            ("border-radius", "0px"),
            ("inset", "auto"),
            ("flex", "0 1 auto"),
            ("border-width", "0px"),
            ("border-style", "none"),
            ("opacity", "1"),
            ("overflow-x", "visible"),
            ("bogus", ""),
        ] {
            assert_eq!(initial_of(prop), want, "{prop}: initial");
        }
    }

    /// getComputedStyle through `cascaded_value`'s `initial` closure: a declared CSS-wide `initial` on a shorthand reads
    /// the derived initial. SR1092: an undeclared shorthand composes from its longhands' computed values at
    /// `computed_value`'s fallback (`shorthand_computed`), so #a's undeclared gap reads `normal` (was "").
    #[test]
    fn shorthand_table_initial_computed_gap() {
        let html = r#"<!doctype html><html><body><div id="a"></div><div id="g" style="gap: initial"></div><div id="r" style="border-radius: initial"></div></body></html>"#;
        let mut engine = crate::AetherEngine::new();
        engine.handle_event(crate::api::events::Event::Resize(400, 300));
        engine.load_html("https://example.com/", html, true);
        engine.render_frame();
        for (id, prop, want) in [("g", "gap", "normal"), ("r", "border-radius", "0px"), ("a", "gap", "normal")] {
            let got = engine
                .js_engine
                .as_mut()
                .unwrap()
                .eval_string(&format!("getComputedStyle(document.getElementById('{id}')).getPropertyValue('{prop}')"))
                .unwrap();
            assert_eq!(got, want, "#{id}: computed {prop}");
        }
    }
}

// ---- AETHERCSSOMWHITESPACELONGHANDSACCESSOR (LEDGER SR1109): css-text-4's white-space longhands as CSSStyleDeclaration accessors (named tail block) ----

/// AETHERCSSOMWHITESPACELONGHANDSACCESSOR (SR1109): `white-space-collapse`, `text-wrap-mode` and `text-wrap` are PROPERTIES
/// names, so `install`'s table loop gives them camelCase and dashed accessors through `prop_from_attr` (no accessor code).
#[cfg(test)]
mod white_space_longhands_accessor_tests {
    use super::*;

    const NAMES: [(&str, &str); 3] =
        [("white-space-collapse", "whiteSpaceCollapse"), ("text-wrap-mode", "textWrapMode"), ("text-wrap", "textWrap")];

    /// PROPERTIES stays strictly sorted (and so free of duplicates): every insert lands in place.
    #[test]
    fn cssom_white_space_longhands_accessor_properties_sorted() {
        assert!(PROPERTIES.windows(2).all(|w| w[0] < w[1]), "PROPERTIES is strictly sorted");
    }

    /// Each name is a PROPERTIES entry whose camelCase accessor maps back to it.
    #[test]
    fn cssom_white_space_longhands_accessor_names_round_trip() {
        for (dashed, cc) in NAMES {
            assert!(PROPERTIES.contains(&dashed), "{dashed} in PROPERTIES");
            assert_eq!(camel(dashed), cc, "camel({dashed})");
            assert_eq!(prop_from_attr(cc), dashed, "prop_from_attr({cc})");
        }
    }

    /// None is a SHORTHANDS row or a longhand of one (the white-space / text-wrap rows are owed).
    #[test]
    fn cssom_white_space_longhands_accessor_no_shorthand() {
        for (dashed, _) in NAMES {
            assert!(shorthands_of(dashed).is_empty(), "shorthands_of({dashed})");
            assert!(longhands(dashed).is_none(), "longhands({dashed})");
        }
    }

    /// The declaration block stores and serializes the longhand as written.
    #[test]
    fn cssom_white_space_longhands_accessor_block_serializes() {
        let mut b = Block::parse("");
        assert!(b.set("white-space-collapse", &css_core::parser::parse_component_values("preserve"), false));
        assert_eq!(b.get("white-space-collapse"), "preserve");
        assert_eq!(b.serialize(), "white-space-collapse: preserve;");
    }
}

// ---- AETHERCSSOMSHORTHANDCOMPUTED (LEDGER SR1092): a shorthand's computed value from its longhands' computed values (named tail block) ----

/// AETHERCSSOMSHORTHANDCOMPUTED (SR1092): the ONE shorthand builder — a [`Block`] of the [`SHORTHANDS`] row's longhands
/// each at `value_of(longhand)`, serialized by [`serialize_shorthand`]. None for a name that is not a row, for a row with
/// a longhand whose value is "" (SR1086's None-on-empty rule), and for a row whose grammar does not serialize those
/// values. [`shorthand_initial`] passes [`initial_value`], [`shorthand_computed`] passes [`computed_value`].
fn shorthand_from(sh: &str, value_of: impl Fn(&str) -> String) -> Option<String> {
    let mut b = Block::default();
    for name in longhands(sh)? {
        let value = value_of(name.as_str());
        if value.is_empty() {
            return None;
        }
        b.decls.push(Decl { name, value, important: false });
    }
    serialize_shorthand(&b, sh).map(|x| x.0)
}

/// AETHERCSSOMSHORTHANDCOMPUTED (SR1092): a shorthand's computed value is the serialization of its longhands' computed
/// values (each through [`computed_value`]: report column, cascaded, inherited or initial on its own) — the SR764
/// `font_synthesis_computed` road generalised. `computed_value` takes it at its fallback, so an undeclared or partly
/// declared shorthand (`margin-top: 5px` alone) composes (`5px 0px 0px`) and a fully declared one keeps its cascaded
/// read. None where a longhand has no computed value or the grammar does not serialize (border with no colour row;
/// owed AETHER-CSSOM-BORDER-COMPUTED).
fn shorthand_computed(el: usize, sh: &str) -> Option<String> {
    if sh == "outline" { return outline_computed(el); } if matches!(sh, "border" | "border-top" | "border-right" | "border-bottom" | "border-left") { return border_computed(el, sh); } if sh == "text-decoration" { if let Some(v) = text_decoration_computed(el) { return Some(v); } } shorthand_from(sh, |l| computed_value(el, l)) // SR1113 (fold compose): the covered road reaches Chromium's composer first
}

#[cfg(test)]
mod shorthand_computed_tests {
    use super::*;

    /// The derived initials SR1086 pinned, through the shared builder (byte-identical after the refactor).
    #[test]
    fn shorthand_computed_initial_unchanged() {
        for (prop, want) in [
            ("font-synthesis", "weight style small-caps"),
            ("overflow", "visible"),
            ("gap", "normal"),
            ("margin", "0px"),
            ("place-items", "normal"),
            ("border", ""),
        ] {
            assert_eq!(initial_of(prop), want, "{prop}: initial");
        }
        assert_eq!(initial_value("overflow"), "", "SR1092: the overflow exception is gone from initial_value");
    }

    #[test]
    fn shorthand_computed_reads() {
        let html = r#"<!doctype html><html><body><div id="a"></div><div id="m" style="margin-top:5px"></div><div id="o" style="overflow-x:hidden"></div><div id="f" style="margin: 1em"></div><div id="p" style="align-items:center; justify-items:center"></div><div id="s" style="font-synthesis-weight:none"></div></body></html>"#;
        let mut engine = crate::AetherEngine::new();
        engine.handle_event(crate::api::events::Event::Resize(400, 300));
        engine.load_html("https://example.com/", html, true);
        engine.render_frame();
        let mut read = |target: &str, prop: &str| {
            engine
                .js_engine
                .as_mut()
                .unwrap()
                .eval_string(&format!("getComputedStyle({target}).getPropertyValue('{prop}')"))
                .unwrap()
        };
        let by_id = |id: &str| format!("document.getElementById('{id}')");
        for (id, prop, want) in [
            ("m", "margin", "5px 0px 0px"),
            ("a", "margin", "0px"),
            ("a", "padding", "0px"),
            ("a", "gap", "normal"),
            ("a", "overflow", "visible"),
            ("a", "border-radius", "0px"),
            ("a", "inset", "auto"),
            ("a", "flex", "0 1 auto"),
            ("a", "border-width", "0px"),
            ("a", "border-style", "none"),
            // Owed AETHER-CSSOM-BORDER-COMPUTED / AETHER-CSSOM-INITIAL-GRAMMAR-ROWS: border / outline / background still
            // have a longhand with no computed row, so they read "".
            ("a", "border", "0px none rgb(0, 0, 0)"), // SR1125: the four sides' columns, all parts kept (Chromium's computed border)
            ("a", "border-color", "rgb(0, 0, 0)"), // SR1104: the four colour longhands are report columns, so border-color composes
            ("a", "outline", "rgb(0, 0, 0) none 0px"), // SR1124: the three outline longhands are report columns; Chromium's computed form
            ("a", "background", ""),
            ("o", "overflow", "hidden auto"), // AETHERLAYOUTREMAINDERS (SR1299): the computed pair (Chromium 158: hidden auto)
            // SR1100: a fully declared box shorthand composes from its report columns before the cascaded road (Chromium's resolved px).
            ("f", "margin", "16px"),
            ("p", "place-items", "center"),
            ("s", "font-synthesis", "style small-caps"),
        ] {
            assert_eq!(read(&by_id(id), prop), want, "#{id}: computed {prop}");
        }
        // AETHERCSSOMBOXSIDECOLUMNS (SR1096): every margin side has a report column, so the UA body margin composes as
        // Chromium reads it (it read `8px 0px 0px` while only margin-top had a column).
        assert_eq!(read("document.body", "margin"), "8px", "body: computed margin");
    }
}

// ---- AETHERCSSOMSHORTHANDCOMPUTEDBEFORECASCADE (LEDGER SR1100): box shorthands compose from their report columns before the cascaded road (named tail block) ----

/// AETHERCSSOMSHORTHANDCOMPUTEDBEFORECASCADE (SR1100): a [`SHORTHANDS`] row whose longhands are ALL report columns
/// (margin / padding / border-width since SR1096) — [`computed_value`] composes it through [`shorthand_computed`] before
/// the cascaded road, so `margin: 1em` reads the resolved `16px`; every other row keeps SR1092's fallback position.
fn report_covered(sh: &str) -> bool {
    let n = if sh == "border" { 12 } else { usize::MAX }; // SR1125 (fold compose): `border` counts its first 12 longhands (the border-image tail has no column and Chromium's computed border ignores it)
    longhands(sh).is_some_and(|ls| ls.iter().take(n).all(|l| crate::css::REPORT_PROPS.contains(&l.as_str())))
}

#[cfg(test)]
mod shorthand_computed_before_cascade_tests {
    use super::*;

    /// The structural pin: exactly the three box shorthands are covered by report columns.
    #[test]
    fn shorthand_computed_before_cascade_covered_rows() {
        let covered: Vec<&str> = SHORTHANDS.iter().map(|(s, _)| *s).filter(|s| report_covered(s)).collect();
        assert_eq!(covered, vec!["border", "border-width", "border-style", "border-color", "border-top", "border-right", "border-bottom", "border-left", "margin", "padding", "inset", "gap", "outline", "text-decoration"]); // SR1181: gap (row-gap / column-gap columns); SR1113: text-decoration; SR1127: inset; // SR1124: outline too; SR1103 / SR1104 (fold compose): the side style and colour columns cover the three four-value rows and the four side rows
        for sh in ["background", "overflow", "font-synthesis", "not-a-shorthand"] { // SR1181: gap covered
            assert!(!report_covered(sh), "{sh}: not covered");
        }
    }

    #[test]
    fn shorthand_computed_before_cascade_reads() {
        let html = r#"<!doctype html><html><body><div id="m" style="margin: 1em"></div><div id="p" style="padding: 1em 2em"></div><div id="b" style="border-width: 0.125em; border-style: solid"></div><div id="t" style="margin-top: 5px"></div><div id="g" style="display: flex; gap: 1em"></div><div id="s" style="border-style: solid none"></div></body></html>"#;
        let mut engine = crate::AetherEngine::new();
        engine.handle_event(crate::api::events::Event::Resize(400, 300));
        engine.load_html("https://example.com/", html, true);
        engine.render_frame();
        let mut read = |target: &str, prop: &str| {
            engine
                .js_engine
                .as_mut()
                .unwrap()
                .eval_string(&format!("getComputedStyle({target}).getPropertyValue('{prop}')"))
                .unwrap()
        };
        let by_id = |id: &str| format!("document.getElementById('{id}')");
        for (id, prop, want) in [
            // Armed: these read the declared text (`1em`, `1em 2em`, `0.125em`) while the composition sat at the fallback.
            ("m", "margin", "16px"),
            ("p", "padding", "16px 32px"),
            ("b", "border-width", "2px"),
            // Unchanged: a partly declared box shorthand composed before as well.
            ("t", "margin", "5px 0px 0px"),
            // Armed by SR1181 (AETHER-CSSOM-GAP-COLUMNS: row-gap / column-gap columns): gap read `1em` while it was not covered; no per-side style column
            // (owed AETHER-CSSOM-BORDER-SIDE-STYLE-COLUMNS): the cascaded text stands.
            ("g", "gap", "16px"), // SR1181
            ("s", "border-style", "none"), // SR1103 (fold compose): covered now; no border width, so every side computes none
        ] {
            assert_eq!(read(&by_id(id), prop), want, "#{id}: computed {prop}");
        }
        assert_eq!(read("document.body", "margin"), "8px", "body: computed margin");
    }
}

// ---- AETHERCSSOMNESTEDSCROLLERRECTS (LEDGER SR1154): CSSOM rects inside a scrolled panel read where the painter places them (named tail block) ----

/// AETHERCSSOMNESTEDSCROLLERRECTS (SR1154): box `t`'s own scroll-container chain (the scroller ELEMENTS whose content shift
/// moves it, outermost first: its taffy parent's kids chain, as the painter adds `content_shift` to every child of a scroll
/// container), and records `t`'s kids chain in `chain_of` (its own plus itself when `t` is a scroll container, by
/// layout_core's `is_scroll_container`, the predicate `content_shift` gates on). A fixed box (`fixed`: in `fixed_at`)
/// starts empty: the painter places it against the viewport, ignoring the ancestors' shifts (a one-axis inset keeps the
/// other axis's shift: owed AETHER-CSSOM-NESTED-SCROLLER-FIXED-AXIS). The walk pops a parent before its children.
fn scroller_chain(tree: &crate::layout::LayoutTree, t: taffy::NodeId, fixed: bool, chain_of: &mut HashMap<taffy::NodeId, Vec<NodeId>>) -> Vec<NodeId> {
    let own: Vec<NodeId> = if fixed { Vec::new() } else { tree.taffy.parent(t).and_then(|p| chain_of.get(&p).cloned()).unwrap_or_default() };
    let mut kids = own.clone();
    if layout_core::scroll::is_scroll_container(tree, t) {
        if let Some(n) = tree.node_map.get(&t).filter(|n| n.is_element()) {
            kids.push(n.id());
        }
    }
    if !kids.is_empty() {
        chain_of.insert(t, kids);
    }
    own
}

/// AETHERCSSOMNESTEDSCROLLERRECTS (SR1154): element `id`'s document-space origin (`x`, `y`) minus the CURRENT offset of every
/// scroll container in its chain — read live from the page's scroll record (`layout::element_scroll_offset`, the
/// scrollTop getter's road, refreshed by `remember_scroll` after a wheel, a thumb drag or a script scroll's frame), since
/// this cache is keyed by DOM version and a panel scroll does not bump it. Unchanged outside every scroll container.
fn scroller_shifted(f: &Flushed, id: NodeId, (x, y): (f32, f32)) -> (f32, f32) {
    let Some(chain) = f.scrolled.get(&id) else { return (x, y) };
    chain.iter().map(|s| crate::layout::element_scroll_offset(*s)).fold((x, y), |(x, y), (ox, oy)| (x - ox, y - oy))
}

/// AETHERCSSOMNESTEDSCROLLERRECTS (SR1154): AETHER-CSSOM-HIT-SCROLLER-CLIP for the chain case — the viewport point (`x`, `y`)
/// lies inside the padding box of every scroll container in element `id`'s chain (each scroller's first rect through the
/// same [`client_rect`], minus its borders), so a row scrolled out of its panel is not hit where its shifted rect lands
/// outside the panel. True for an element in no scroll container (overflow-visible content is untouched).
fn inside_scrollers(f: &Flushed, id: NodeId, x: f64, y: f64, scroll: (f64, f64)) -> bool {
    f.scrolled.get(&id).is_none_or(|chain| {
        chain.iter().all(|&s| {
            let Some(r) = f.boxes.get(&s).and_then(|v| v.first().copied()) else { return true };
            let (bx, by, bw, bh) = client_rect(f, s, r, scroll);
            let b = f.tree.node_map.iter().find(|(_, n)| n.id() == s).and_then(|(t, _)| f.tree.taffy.layout(*t).ok()).map(|l| (l.border.left, l.border.top, l.border.right, l.border.bottom)).unwrap_or_default();
            x >= bx + b.0 as f64 && x < bx + bw - b.2 as f64 && y >= by + b.1 as f64 && y < by + bh - b.3 as f64
        })
    })
}

// ---- AETHERCSSOMOUTLINECOLUMNS (LEDGER SR1124): the computed `outline` in Chromium's form (named tail block) ----

/// AETHERCSSOMOUTLINECOLUMNS (SR1124): getComputedStyle's `outline` is its three longhands' computed values in the
/// [`SHORTHANDS`] row's order (color style width), every one written (Chromium: `rgb(0, 0, 0) none 0px` unset), never
/// [`serialize_shorthand`]'s declared-block grammar, which drops medium / none / currentcolor and puts the width first.
fn outline_computed(el: usize) -> Option<String> {
    Some(longhands("outline")?.iter().map(|l| computed_value(el, l)).collect::<Vec<_>>().join(" "))
}

// ---- AETHERCSSOMTEXTDECORATIONSHORTHANDCOMPUTED (LEDGER SR1113): the text-decoration row's expand, specified serialization and computed composition (named tail block) ----

/// AETHERCSSOMTEXTDECORATIONSHORTHANDCOMPUTED (SR1113): css-text-decor-3 §2.4 `text-decoration = <line> || <style> || <color> ||
/// <thickness>` into its four [`SHORTHANDS`] longhands; an omitted part takes its initial (none, solid, currentcolor, auto).
fn text_decoration_expand(v: &[CV]) -> Result<Vec<(String, String)>, ()> {
    let (mut line, mut st, mut c, mut th): (Vec<String>, Option<String>, Option<String>, Option<String>) = (Vec::new(), None, None, None);
    let parts = split_values(v);
    for cv in &parts {
        let id = ident_of(cv).map(|i| i.to_ascii_lowercase());
        let l = id.as_deref().unwrap_or("");
        let thick = if matches!(l, "auto" | "from-font") { Some(l.to_string()) } else if id.is_none() { normalize_length_token("text-decoration-thickness", cv) } else { None };
        let color = normalize_color(std::slice::from_ref(cv));
        if matches!(l, "underline" | "overline" | "line-through" | "blink" | "none") && !line.iter().any(|x| x == l) { line.push(l.to_string()); } else if matches!(l, "solid" | "double" | "dotted" | "dashed" | "wavy") && st.is_none() { st = Some(l.to_string()); } else if thick.is_some() && th.is_none() { th = thick; } else if color.is_some() && c.is_none() { c = color; } else { return Err(()); }
    }
    if parts.is_empty() || (line.len() > 1 && line.iter().any(|x| x == "none")) { return Err(()); }
    let line = if line.is_empty() { "none".to_string() } else { line.join(" ") };
    Ok(vec![("text-decoration-line".into(), line), ("text-decoration-style".into(), st.unwrap_or_else(|| "solid".into())), ("text-decoration-color".into(), c.unwrap_or_else(|| "currentcolor".into())), ("text-decoration-thickness".into(), th.unwrap_or_else(|| "auto".into()))])
}

/// AETHERCSSOMTEXTDECORATIONSHORTHANDCOMPUTED (SR1113): the specified serialization (CSSOM: initial-valued components omitted,
/// the line always written): `underline red`, `none`, `underline wavy red 3px`.
fn text_decoration_serialize(v: &[&str]) -> String {
    let mut parts = vec![v[0]];
    parts.extend([(v[1], "solid"), (v[2], "currentcolor"), (v[3], "auto")].into_iter().filter(|&(x, i)| x != i).map(|(x, _)| x));
    parts.join(" ")
}

/// AETHERCSSOMTEXTDECORATIONSHORTHANDCOMPUTED (SR1113): getComputedStyle's textDecoration as Chromium reads it — the four
/// longhands' report columns, `<line> <style> <color>` always and the thickness only when not `auto` (`none solid rgb(0, 0, 0)`).
fn text_decoration_computed(el: usize) -> Option<String> {
    let v: Vec<String> = longhands("text-decoration")?.iter().map(|l| computed_value(el, l)).collect();
    if v.iter().any(|x| x.is_empty()) { return None; }
    Some(if v[3] == "auto" { v[..3].join(" ") } else { v.join(" ") })
}

#[cfg(test)]
mod text_decoration_shorthand_tests {
    use super::*;

    fn ex(v: &str) -> Result<Vec<(String, String)>, ()> {
        expand("text-decoration", &css_core::parser::parse_component_values(v))
    }

    fn four(l: &str, s: &str, c: &str, t: &str) -> Result<Vec<(String, String)>, ()> {
        Ok(["text-decoration-line", "text-decoration-style", "text-decoration-color", "text-decoration-thickness"]
            .into_iter()
            .zip([l, s, c, t])
            .map(|(p, v)| (p.to_string(), v.to_string()))
            .collect())
    }

    /// Each part lands on its longhand in any order; omitted parts take their initials.
    #[test]
    fn cssom_text_decoration_shorthand_expands() {
        assert_eq!(ex("underline red"), four("underline", "solid", "red", "auto"));
        assert_eq!(ex("underline overline wavy 2px blue"), four("underline overline", "wavy", "blue", "2px"));
        assert_eq!(ex("from-font dotted"), four("none", "dotted", "currentcolor", "from-font"));
        assert_eq!(ex("none"), four("none", "solid", "currentcolor", "auto"));
        assert_eq!(ex("inherit"), four("inherit", "inherit", "inherit", "inherit"));
    }

    #[test]
    fn cssom_text_decoration_shorthand_rejects() {
        for v in ["underline underline", "none underline", "red blue", "wavy dotted", "bogus", "1px 2px"] {
            assert_eq!(ex(v), Err(()), "{v}");
        }
        assert_eq!(Block::parse("text-decoration: underline underline").serialize(), "");
    }

    /// The specified serialization omits initial parts; cssText recomposes the shorthand; a later longhand joins it.
    #[test]
    fn cssom_text_decoration_shorthand_serializes() {
        let b = Block::parse("text-decoration: underline red");
        assert_eq!((b.get("text-decoration"), b.get("text-decoration-line"), b.get("text-decoration-color")), ("underline red".to_string(), "underline".to_string(), "red".to_string()));
        assert_eq!(b.serialize(), "text-decoration: underline red;");
        assert_eq!(Block::parse("text-decoration: none").get("text-decoration"), "none");
        assert_eq!(Block::parse("text-decoration: underline wavy red; text-decoration-thickness: 3px").get("text-decoration"), "underline wavy red 3px");
        assert_eq!(Block::parse("text-decoration: underline; text-decoration-color: red").get("text-decoration"), "underline red");
    }

    #[test]
    fn cssom_text_decoration_shorthand_table() {
        for l in ["text-decoration-line", "text-decoration-style", "text-decoration-color", "text-decoration-thickness"] {
            assert_eq!(shorthands_of(l), vec!["text-decoration"], "{l}");
        }
        assert!(PROPERTIES.contains(&"text-underline-position"));
        assert_eq!(camel("text-underline-position"), "textUnderlinePosition");
        assert_eq!(prop_from_attr("textUnderlinePosition"), "text-underline-position");
        assert!(PROPERTIES.windows(2).all(|w| w[0] < w[1]), "PROPERTIES stays sorted");
    }
}

// ---- AETHERCSSOMREPORTSHORTHANDCOMPUTED (LEDGER SR1125): a shorthand whose longhands are all report columns composes from the columns before the cascaded read (named tail block) ----

/// AETHERCSSOMREPORTSHORTHANDCOMPUTED (SR1125): Chromium's computed form of a component shorthand keeps every part
/// (`0px none rgb(0, 0, 0)`, row order); `border` is border-top's value when the four sides agree, else "".
fn border_computed(el: usize, sh: &str) -> Option<String> {
    let rows: Vec<&str> = if sh == "border" { vec!["border-top", "border-right", "border-bottom", "border-left"] } else { vec![sh] };
    let sides: Vec<Vec<String>> = rows.iter().map(|r| longhands(r).unwrap_or_default().iter().map(|l| computed_value(el, l)).collect()).collect();
    if sides.iter().flatten().any(|v| v.is_empty()) { return None; }
    Some(if sides.iter().all(|s| *s == sides[0]) { sides[0].join(" ") } else { String::new() })
}

#[cfg(test)]
mod report_shorthand_computed_tests {
    use super::*;

    /// The rows whose longhands are all report columns on this tree (45 columns), and rows that are not.
    #[test]
    fn cssom_report_shorthand_computed_covered_rows() {
        for sh in [
            "margin", "padding", "border-width", "border-style", "border-color", "border-top", "border-right", "border-bottom",
            "border-left", "text-decoration", "border",
        ] {
            assert!(report_covered(sh), "{sh}: covered");
        }
        for sh in ["background", "border-image", "place-items", "margin-top", "bogus"] { // SR1127 made inset covered (fold compose)
            assert!(!report_covered(sh), "{sh}: not covered");
        }
        assert!(longhands("border").unwrap()[12..].iter().all(|l| !crate::css::REPORT_PROPS.contains(&l.as_str())));
    }

    /// A declared `margin: 1em` reads the columns' px (before SR1125: the cascaded `1em`).
    #[test]
    fn cssom_report_shorthand_computed_declared() {
        let html = r#"<!doctype html><html><body><div id="f" style="margin: 1em"></div></body></html>"#;
        let mut engine = crate::AetherEngine::new();
        engine.handle_event(crate::api::events::Event::Resize(400, 300));
        engine.load_html("https://example.com/", html, true);
        engine.render_frame();
        let v = engine.js_engine.as_mut().unwrap().eval_string("getComputedStyle(document.getElementById('f')).margin").unwrap();
        assert_eq!(v, "16px");
    }
}


// ---- AETHERCSSOMBORDERRADIUSSLASH (LEDGER SR1186): elliptical corner radii through CSSOM (named tail block) ----

/// AETHERCSSOMBORDERRADIUSSLASH (SR1186): css-backgrounds-3 §5.1 `border-*-radius = <length-percentage>{1,2}` — a corner
/// longhand's value is its horizontal radius then its vertical one, stored (and serialized, cssom-1) as `h` when the two are
/// equal and `h v` when they differ. None refuses the declaration.
fn radius_corner(prop: &str, v: &[CV]) -> Option<String> {
    let vals: Vec<String> = split_values(v).iter().map(|c| normalize_length_token(prop, c)).collect::<Option<Vec<String>>>()?;
    match vals.as_slice() {
        [h] => Some(h.clone()),
        [h, w] if h == w => Some(h.clone()),
        [h, w] => Some(format!("{h} {w}")),
        _ => None,
    }
}

/// AETHERCSSOMBORDERRADIUSSLASH (SR1186): `border-radius: h{1,4} / v{1,4}` — split at its ONE top-level `/` (a math
/// function's `/` is nested in its arguments), each side through [`plain_expand`] (the SR1083 1-4 expansion and per-token
/// validation), zipped corner-wise into the [`radius_corner`] form. Two slashes, or an empty side, refuse the declaration.
fn radius_expand(prop: &str, tv: &[CV]) -> Result<Vec<(String, String)>, ()> {
    let mut sides = tv.split(|c| matches!(c, CV::Token(Token::Delim('/'))));
    let (Some(h), Some(v), None) = (sides.next(), sides.next(), sides.next()) else { return Err(()) };
    let one = |c: &CV| normalize_length_token("border-top-left-radius", c);
    let (h, v) = (plain_expand(prop, 4, h, one)?, plain_expand(prop, 4, v, one)?);
    Ok(h.into_iter().zip(v).map(|((name, a), (_, b))| (name, if a == b { a } else { format!("{a} {b}") })).collect())
}

/// AETHERCSSOMBORDERRADIUSSLASH (SR1186): the `border-radius` row's serialization from its four corner values (each `h` or
/// `h v`, split at paren-depth-0 whitespace by layout_core's [`layout_core::css::split_top_level`] so a `calc()` stays one
/// radius): the horizontal list and the vertical list each in [`four_serialize`]'s shortest form, the `/ v` part omitted
/// when every corner is circular (Chromium's form). None (the shorthand reads "") for a corner of more than two parts.
fn radius_serialize(vals: &[&str]) -> Option<String> {
    let (mut h, mut v) = (Vec::new(), Vec::new());
    for c in vals {
        match layout_core::css::split_top_level(c).as_slice() {
            [a] => { h.push(*a); v.push(*a); }
            [a, b] => { h.push(*a); v.push(*b); }
            _ => return None,
        }
    }
    if h.len() != 4 {
        return None;
    }
    let hs = four_serialize([h[0], h[1], h[2], h[3]]);
    Some(if h == v { hs } else { format!("{hs} / {}", four_serialize([v[0], v[1], v[2], v[3]])) })
}

#[cfg(test)]
mod border_radius_slash_tests {
    use super::*;

    const CORNERS: [&str; 4] = ["border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius"];

    #[test]
    fn border_radius_slash_round_trips() {
        let b = Block::parse("border-radius: 50px / 10px");
        assert_eq!(b.get("border-radius"), "50px / 10px");
        for l in CORNERS {
            assert_eq!(b.get(l), "50px 10px", "{l}");
        }
        assert_eq!(b.serialize(), "border-radius: 50px / 10px;");
        assert_eq!(Block::parse(&b.serialize()).serialize(), "border-radius: 50px / 10px;", "cssText re-parses to itself");
    }

    #[test]
    fn border_radius_slash_lists() {
        let b = Block::parse("border-radius: 10px 20px / 5px");
        assert_eq!([b.get(CORNERS[0]), b.get(CORNERS[1]), b.get(CORNERS[2]), b.get(CORNERS[3])], ["10px 5px", "20px 5px", "10px 5px", "20px 5px"]);
        assert_eq!(b.get("border-radius"), "10px 20px / 5px");
        assert_eq!(Block::parse("border-radius: 1px 2px 3px 4px / 5px 6px 7px 8px").get("border-radius"), "1px 2px 3px 4px / 5px 6px 7px 8px");
        let p = Block::parse("border-radius: 50% / 10%");
        assert_eq!((p.get("border-radius"), p.get(CORNERS[0])), ("50% / 10%".to_string(), "50% 10%".to_string()));
        let c = Block::parse("border-radius: calc(20px / 2) 4px / 2px");
        assert_eq!(c.get(CORNERS[0]), "calc(20px / 2) 2px", "a math function's `/` is not the axis slash");
        assert_eq!(c.get("border-radius"), "calc(20px / 2) 4px / 2px");
    }

    #[test]
    fn border_radius_slash_equal_axes_collapse() {
        let b = Block::parse("border-radius: 10px / 10px");
        assert_eq!((b.get("border-radius"), b.get(CORNERS[0]), b.serialize()), ("10px".to_string(), "10px".to_string(), "border-radius: 10px;".to_string()));
        assert_eq!(Block::parse("border-top-left-radius: 7px 7px").get(CORNERS[0]), "7px");
        assert_eq!(Block::parse("border-radius: 10px").serialize(), "border-radius: 10px;", "the non-slash form is unchanged");
        assert_eq!(Block::parse("border-radius: 1px 2px").serialize(), "border-radius: 1px 2px;");
    }

    #[test]
    fn border_radius_slash_corner_longhand() {
        let b = Block::parse("border-top-left-radius: 10px 20px");
        assert_eq!(b.get(CORNERS[0]), "10px 20px");
        assert_eq!(b.get("border-radius"), "", "three corners are undeclared");
        assert_eq!(b.serialize(), "border-top-left-radius: 10px 20px;");
        for bad in ["1px 2px 3px", "red", "1px / 2px"] {
            assert_eq!(Block::parse(&format!("border-top-left-radius: {bad}")).get(CORNERS[0]), "", "{bad} is refused");
        }
    }

    #[test]
    fn border_radius_slash_longhand_after_shorthand_and_remove() {
        let mut b = Block::parse("border-radius: 50px / 10px; border-top-right-radius: 5px");
        assert_eq!(b.get(CORNERS[1]), "5px");
        assert_eq!(b.get("border-radius"), "50px 5px 50px 50px / 10px 5px 10px 10px");
        assert!(b.remove("border-bottom-left-radius"));
        assert_eq!(b.get("border-radius"), "");
        assert_eq!(b.serialize(), "border-top-left-radius: 50px 10px; border-top-right-radius: 5px; border-bottom-right-radius: 50px 10px;");
    }

    #[test]
    fn border_radius_slash_refused() {
        for v in ["1px / 2px / 3px", "/ 2px", "1px /", "1px 2px 3px 4px 5px / 1px", "red / 1px"] {
            let mut b = Block::default();
            assert!(!b.set("border-radius", &css_core::parser::parse_component_values(v), false), "{v} is refused");
            assert!(b.decls.is_empty(), "{v} stores nothing");
        }
    }

    fn engine_with(html: &str) -> crate::AetherEngine {
        let mut engine = crate::AetherEngine::new();
        engine.handle_event(crate::api::events::Event::Resize(400, 300));
        engine.load_html("https://example.com/", html, true);
        engine.render_frame();
        engine
    }

    fn eval(engine: &mut crate::AetherEngine, js: &str) -> String {
        engine.js_engine.as_mut().unwrap().eval_string(js).unwrap()
    }

    #[test]
    fn border_radius_slash_style_and_computed() {
        let mut e = engine_with(r#"<!doctype html><html><body><div id="a" style="border-radius: 50px / 10px"></div><div id="c" style="border-top-left-radius: 10px 20px"></div></body></html>"#);
        for (js, want) in [
            ("document.getElementById('a').style.borderRadius", "50px / 10px"),
            ("document.getElementById('a').style.borderTopLeftRadius", "50px 10px"),
            ("getComputedStyle(document.getElementById('a')).borderRadius", "50px / 10px"),
            ("getComputedStyle(document.getElementById('a')).borderTopLeftRadius", "50px 10px"),
            ("document.getElementById('a').style.cssText", "border-radius: 50px / 10px;"),
            ("document.getElementById('c').style.borderTopLeftRadius", "10px 20px"),
            ("document.getElementById('c').style.borderRadius", ""),
            ("getComputedStyle(document.getElementById('c')).borderTopLeftRadius", "10px 20px"),
            ("getComputedStyle(document.getElementById('c')).borderRadius", "10px 0px 0px / 20px 0px 0px"),
        ] {
            assert_eq!(eval(&mut e, js), want, "{js}");
        }
        eval(&mut e, "document.getElementById('a').style.borderRadius = '1px 2px / 3px'");
        assert_eq!(eval(&mut e, "document.getElementById('a').style.borderTopRightRadius"), "2px 3px");
        assert_eq!(eval(&mut e, "document.getElementById('a').getAttribute('style')"), "border-radius: 1px 2px / 3px;");
    }

    /// The surface's (b, g, r) at (x, y).
    fn px(e: &crate::AetherEngine, x: usize, y: usize) -> (u8, u8, u8) {
        let i = (y * e.width as usize + x) * 4;
        let s = e.surface();
        (s[i], s[i + 1], s[i + 2])
    }

    const LIME: (u8, u8, u8) = (0, 255, 0);

    /// Seat condition (MEASURE SR1186): a script style write re-serializes the attribute layout reads, now as corner longhands
    /// recomposed into `border-radius: 50px / 10px` — layout still takes the 50px horizontal radius (and since SR1195
    /// the 10px vertical one: the corner paints as a 50x10 ellipse), before and after the write.
    #[test]
    fn border_radius_slash_script_write_keeps_paint() {
        let mut e = engine_with(r#"<!doctype html><html><head><style>body{margin:0}</style></head><body><div id="a" style="width:200px;height:100px;background:#00ff00;border-radius: 50px / 10px"></div></body></html>"#);
        let check = |e: &crate::AetherEngine, when: &str| {
            assert_ne!(px(e, 2, 2), LIME, "{when}: the corner is rounded");
            assert_eq!(px(e, 20, 5), LIME, "{when}: inside the 50x10 ellipse"); // SR1195: the painter paints elliptical corners
            assert_eq!(px(e, 100, 2), LIME, "{when}: the top edge's middle");
            assert_eq!(px(e, 100, 50), LIME, "{when}: the centre");
        };
        check(&e, "before the write");
        eval(&mut e, "document.getElementById('a').style.color = 'red'");
        assert!(eval(&mut e, "document.getElementById('a').getAttribute('style')").contains("border-radius: 50px / 10px;"));
        e.render_frame();
        check(&e, "after style.color");
        assert_eq!(layout_radius("a"), Some([50.0; 4]), "layout_core takes the horizontal radii from the recomposed shorthand");
        eval(&mut e, "document.getElementById('a').style.width = '201px'");
        e.render_frame();
        check(&e, "after a relayout write");
    }

    /// Seat condition (MEASURE SR1186): a lone two-component corner set from script reaches layout_core's corner arm, which
    /// takes its first (horizontal) component: the layout's paint style holds 10px, and a page loaded with the attribute the
    /// write left paints that corner round by 10px.
    #[test]
    fn border_radius_slash_script_corner_paints() {
        let page = |style: &str| format!(r#"<!doctype html><html><head><style>body{{margin:0}}</style></head><body><div id="c" style="{style}"></div><div id="d" style="width:100px;height:100px;background:#00ff00"></div></body></html>"#);
        let mut e = engine_with(&page("width:100px;height:100px;background:#00ff00"));
        assert_eq!(px(&e, 1, 1), LIME, "square before the write");
        eval(&mut e, "document.getElementById('c').style.borderTopLeftRadius = '10px 20px'");
        eval(&mut e, "document.getElementById('d').style.borderTopLeftRadius = '10px'");
        let attr = eval(&mut e, "document.getElementById('c').getAttribute('style')");
        assert!(attr.contains("border-top-left-radius: 10px 20px;"), "{attr}");
        assert_eq!(layout_radius("c"), Some([10.0, 0.0, 0.0, 0.0]), "layout_core takes the horizontal radius");
        assert_eq!(layout_radius("d"), Some([10.0, 0.0, 0.0, 0.0]));
        e.render_frame();
        let f = engine_with(&page(&attr));
        assert_ne!(px(&f, 1, 1), LIME, "the top-left corner is rounded");
        assert_eq!(px(&f, 11, 1), LIME, "by 10px (a 20px radius would leave (11,1) outside)");
        assert_eq!(px(&f, 98, 1), LIME, "the top-right corner stays square");
    }

    /// The paint-style corner radii layout_core gave the element with id `elem_id` (a fresh layout of the current DOM).
    fn layout_radius(elem_id: &str) -> Option<[f32; 4]> {
        with_layout(|f| {
            let (t, _) = f.tree.node_map.iter().find(|(_, n)| n.is_element() && attr_value(n.id().0, "id").as_deref() == Some(elem_id))?;
            f.tree.paint_map.get(t)?.radius
        })
    }
}

// ---- AETHERCSSOMWIDTHHEIGHTUSED (LEDGER SR1194): getComputedStyle width / height read the used size behind box_used (named tail block) ----

/// AETHERCSSOMWIDTHHEIGHTUSED (SR1194): cssom-1 §9: width / height are resolved-value-is-used-value properties. Blink's
/// WidthOrHeightShouldReturnUsedValue decides when: the element has a box that is block-level (SR1187's
/// [`crate::css::box_used`]) or atomic inline-level (`layout_core::inline::is_atomic`, its own display not `none` and its
/// nearest block-level taffy ancestor passing `box_used`); then UsedBoxSize: `box-sizing: border-box` reads the border-box
/// size, `content-box` the content box (taffy's `Layout.size` minus border, padding and scrollbar on the axis). `None`
/// (a non-replaced inline, an element without a box) falls back to the computed value in [`computed_value`]. An atomic
/// inline under a `display: none` INLINE ancestor reads its (0) used size: the edge is owed in the SR1194 row.
fn size_used(f: &Flushed, el: usize, width: bool) -> Option<f32> {
    let tree = &f.tree;
    let (&t, _) = tree.node_map.iter().find(|(_, n)| n.is_element() && n.id() == NodeId(el))?;
    let atomic = || {
        layout_core::inline::is_atomic(tree, t)
            && tree.taffy.style(t).is_ok_and(|s| s.display != taffy::style::Display::None)
            && std::iter::successors(tree.taffy.parent(t), |&a| tree.taffy.parent(a)).find(|&a| layout_core::is_block_level(tree, a)).is_some_and(|a| crate::css::box_used(tree, a))
    };
    if !(crate::css::box_used(tree, t) || atomic()) {
        return None;
    }
    let (l, st) = (tree.taffy.layout(t).ok()?, tree.taffy.style(t).ok()?);
    let border_box = st.box_sizing == taffy::style::BoxSizing::BorderBox;
    let v = if width {
        l.size.width - if border_box { 0.0 } else { l.border.left + l.border.right + l.padding.left + l.padding.right + l.scrollbar_size.width }
    } else {
        l.size.height - if border_box { 0.0 } else { l.border.top + l.border.bottom + l.padding.top + l.padding.bottom + l.scrollbar_size.height }
    };
    Some(v.max(0.0))
}
// ---- AETHERCSSOMSCROLLINTOVIEWSTICKY (LEDGER SR1169): scrollIntoView aligns the FLOW rect, with scroll-margin and scroll-padding (named tail block) ----

/// AETHERCSSOMSCROLLINTOVIEWSTICKY (SR1169): element `el`'s bounding rect at its FLOW place (css-position-3 §3.4: an
/// operation targeting the scroll position of a sticky box, or of one of its descendants, sees the box at its non-offset
/// position; Blink's `AbsoluteBoundingBoxRectForScrollIntoView` maps with `kIgnoreStickyOffset`) — [`bounding`] minus
/// SR1144's hold shift ([`sticky_held_at`] of the origin: one sticky root per element, so exact for every fragment; zero
/// outside every sticky subtree) — and its `scroll-margin` and `scroll-padding` in px [top, right, bottom, left], the
/// same `PaintStyle` fields `layout_core::scroll::snap_areas` reads (zero when unset). getBoundingClientRect stays held.
fn into_view_box(el: usize) -> ((f64, f64, f64, f64), [f64; 4], [f64; 4]) {
    let (x, y, w, h) = bounding(el);
    let scroll = page(|p| p.scroll);
    with_layout(|f| {
        let (hx, hy) = sticky_held_at(f, NodeId(el), 0.0, 0.0, scroll);
        let p = f.tree.node_map.iter().find(|(_, n)| n.id() == NodeId(el)).and_then(|(t, _)| f.tree.paint_map.get(t));
        let px = |a: Option<[f32; 4]>| a.map_or([0.0; 4], |a| a.map(|v| v as f64));
        ((x - hx as f64, y - hy as f64, w, h), px(p.and_then(|p| p.scroll_margin)), px(p.and_then(|p| p.scroll_padding)))
    })
}

// ---- AETHERCSSOMSCROLLINTOVIEWNESTED (LEDGER SR1175): scrollIntoView runs inner to outer, each step seeing the previous one's landing (named tail block) ----

/// AETHERCSSOMSCROLLINTOVIEWNESTED (SR1175): cssom-view "scroll an element into view" runs inner to outer with each step
/// seeing the result of the previous: the delta scroll container `c` WILL apply (from `cur`, its offset now) when its
/// queued request `want` lands in `layout::scroll_frame` — `layout_core::scroll::scroll_target`'s answer on the flushed
/// tree, the same clamp to the scroll range and snap `scroll_frame` applies — so every outer scroller and the page align
/// the element where the panel will leave it. (0, 0) for a box the flushed tree lacks or an axis left alone.
fn into_view_shift(c: usize, cur: (f32, f32), want: (Option<f32>, Option<f32>)) -> (f64, f64) {
    let to = with_layout(|f| {
        let tid = f.tree.node_map.iter().find(|(_, n)| n.id() == NodeId(c)).map(|(t, _)| *t)?;
        Some(layout_core::scroll::scroll_target(&f.tree, tid, want.0.unwrap_or(cur.0), want.1.unwrap_or(cur.1)))
    });
    let d = |w: Option<f32>, t: f32, o: f32| if w.is_some() { (t - o) as f64 } else { 0.0 };
    to.map_or((0.0, 0.0), |(tx, ty)| (d(want.0, tx, cur.0), d(want.1, ty, cur.1)))
}

// ---- AETHERWINDOWSCROLLAPPLY (LEDGER SR1177): a script scroll of the viewport is requested and served by the mirror until the frame applies it (named tail block) ----

/// CSSOM View §4 / §7: a script scrolls the viewport to `x` / `y` (None: that axis stays), or by them when `by`. The base is
/// the request not yet applied, else the mirror; a non-finite value is 0; each axis clamps to [0, document extent -
/// viewport] (`scroll_into_view`'s clamp). The mirror takes the target at once (a `scrollY` read in the same task sees
/// it) and `layout::request_page_scroll` hands it to `AetherEngine::tick`, which applies it through the wheel's Scroll arm.
pub(crate) fn page_scroll_to(x: Option<f64>, y: Option<f64>, by: bool) {
    let (cx, cy) = crate::layout::pending_page_scroll().unwrap_or_else(|| page(|p| p.scroll));
    let fin = |v: f64| if v.is_finite() { v } else { 0.0 };
    let (nx, ny) = if by { (cx + x.map_or(0.0, fin), cy + y.map_or(0.0, fin)) } else { (x.map_or(cx, fin), y.map_or(cy, fin)) };
    let (vw, vh) = page(|p| p.viewport);
    let (dw, dh) = document_extent();
    let (tx, ty) = (nx.clamp(0.0, (dw - vw as f64).max(0.0)), ny.clamp(0.0, (dh - vh as f64).max(0.0)));
    page(|p| p.scroll = (tx, ty));
    crate::layout::request_page_scroll(tx, ty);
}

/// The main document's document element: its `scrollTop` / `scrollLeft` / `scrollTo` are the viewport's (CSSOM View §7,
/// no-quirks; body in quirks mode is owed AETHER-SCROLL-ROOT-QUIRKS).
fn is_page_root(el: usize) -> bool {
    dom::document_element_of(dom::main_doc()) == Some(el)
}

// ---- AETHERCSSOMBOUNDINGSTICKYNESTED (LEDGER SR1173): a nested stuck sticky box read through layout_core's one hold rule (named tail block) ----

/// AETHERCSSOMBOUNDINGSTICKYNESTED (SR1173): the flush tree's scroll map refreshed from the page's live scroll record
/// (`layout::element_scroll_offset`, the painter's clamped offsets, SR1154's live source) on EVERY read, since this cache is
/// keyed by DOM version and a panel wheel does not bump it — so [`sticky_held_at`]'s `sticky_shift` sees each scrolled
/// panel's port and flow place as the painter does. Only when the page has a sticky subtree (`held` non-empty); no other
/// reader of the flush tree reads its scroll map (the rects' own panel shift stays SR1154's read-time `scrolled` chain,
/// and `sticky_shift` is a difference of two origins that both carry it, so nothing is shifted twice).
fn flushed_live_scroll(f: &mut Flushed) {
    if f.held.is_empty() {
        return;
    }
    let live: Vec<(taffy::NodeId, (f32, f32))> = f.tree.node_map.iter().map(|(t, n)| (*t, crate::layout::element_scroll_offset(n.id()))).filter(|(_, o)| *o != (0.0, 0.0)).collect();
    f.tree.scroll.clear();
    for (t, o) in live {
        f.tree.scroll.insert(t, o);
    }
}

// ---- AETHERJSREALMSTORESREST (LEDGER SR1214): the cascaded-declarations and flushed-layout caches follow the engine running script (named tail block) ----
pub(super) fn realm_swap(r: &mut super::Realm) { super::swap_ref(&FLUSHED, &mut r.flushed); super::swap_ref(&CASCADED, &mut r.cascaded); }

// ---- AETHERCSSOMMINMAXUSED (LEDGER SR1227): getComputedStyle min-* / max-* read the computed value (named tail block) ----

/// AETHERCSSOMMINMAXUSED (SR1227): the computed `min-width` / `max-width` / `min-height` / `max-height` from cascaded value
/// `v` (CSSOM §9 resolved value = computed for these): an absolute, font-relative or viewport length and a math function
/// with no percentage are px through layout_core's own `css::parse_px` (`eval_length` for the math), at the element's
/// font and the root's, as [`crate::css`]'s `inset_font_rel` builds its context (ex / ch at fs/2); a percentage, a
/// percentage-bearing math function and a keyword (`none`, `auto`, `min-content` ...) parse_px cannot resolve stay as written.
fn minmax_computed(el: usize, v: &str) -> String {
    if v.contains('%') {
        return v.to_string();
    }
    let fs = |e: usize| computed_value(e, "font-size").trim_end_matches("px").parse::<f32>().unwrap_or(16.0);
    let root = with_doc(|d| d.document_element().map(|r| r.0));
    let (f, rf) = (fs(el), root.map_or(16.0, fs));
    let cx = layout_core::css::ParseCx { viewport: crate::css::parse_cx().viewport, font: (f, rf, f * 0.5, f * 0.5), container: (None, None), ..layout_core::css::ParseCx::default() }; // AETHERTEXTINDENTFIRSTLINE (SR1282): the default lh basis
    layout_core::css::parse_px(v, &cx).map_or_else(|| v.to_string(), |px| format!("{}px", trim_num(px as f64)))
}

// ---- AETHERSTYLEELEMENTSCRIPTINSERTED (LEDGER SR1240): the one style-element collector and the style dirty flag (named tail block) ----

thread_local! {
    /// AETHERSTYLEELEMENTSCRIPTINSERTED (SR1240): the documents (`layout::doc_key`) whose style elements a script changed since
    /// their sheets were last collected (engine-isolated like css/mod.rs `note_change`), and the re-collects relayout ran.
    static STYLE_DIRTY: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    static RECOLLECTS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// AETHERSTYLEELEMENTSCRIPTINSERTED (SR1240): THE collector of a document's style-element sheet texts in tree order, read by the
/// load path, relayout's re-collect and the CSSOM road: every `style` element (any namespace, as the load path's type selector
/// matched; HTML §4.2.6) whose `type` is empty or `text/css`, its text inside `@media <list> { }` when its `media` is not empty
/// or `all` (as stylesheets.rs `sheetText` wraps a constructed sheet); AETHERDEBT SR93: a `<style>` CSP refuses
/// (style-src-elem, nonce / hash) is left out, checked after the arena borrow ends.
pub(crate) fn style_element_sheets(root: &crate::dom::NodeRef) -> Vec<String> {
    let styles: Vec<(usize, String, Option<String>)> = root.with_doc(style_elements_under); // AETHERSHADOWRENDER (SR1262): the element walk, shared with the shadow collector (tail block)
    crate::css::note_style_order(root, styles // AETHERSHEETTREEORDER (SR1247): the FINAL list's element ids (after the overlay) recorded for the tree-order merge
        .into_iter()
        .filter(|(el, text, _)| crate::security::style_element_allowed(*el, text))
        .filter_map(style_om_overlay(root)) // AETHERDOCUMENTSTYLESHEETS (SR1243): a CSSOM-mutated (or disabled) element sheet (tail block)
        .map(|(el, text, media)| (el, match media {
            Some(m) => format!("@media {m} {{\n{text}\n}}"),
            None => text,
        }))
        .collect::<Vec<(usize, String)>>())
}

fn is_style_el(d: &html_core::Document, id: NodeId) -> bool {
    d.element(id).is_some_and(|e| e.local == "style")
}

/// `id` or an element under it is a `style` element.
fn holds_style_el(d: &html_core::Document, id: NodeId) -> bool {
    is_style_el(d, id) || d.descendants(id).any(|i| is_style_el(d, i))
}

fn style_doc_key() -> Option<usize> {
    page(|p| p.doc.clone()).as_ref().and_then(crate::layout::doc_key)
}

fn mark_style_dirty() {
    let Some(k) = style_doc_key() else { return };
    STYLE_DIRTY.with(|s| {
        let mut s = s.borrow_mut();
        if !s.contains(&k) {
            s.push(k);
        }
    });
}

/// AETHERSTYLEELEMENTSCRIPTINSERTED (SR1240): js/dom.rs `restyle_root`, on every recorded change: a text change whose parent is a
/// `style`, an attribute change on a `style` (both O(1)), a child-list change of a `style`, or added nodes holding one (one
/// pass over the added subtrees) mark the page's style sheets stale.
pub(crate) fn style_change(change: &crate::css::Change) {
    use crate::css::Change;
    let hit = with_doc(|d| match change {
        Change::Text { node } => d.parent(NodeId(*node)).is_some_and(|p| is_style_el(d, p)),
        Change::Attribute { el, .. } => is_style_el(d, NodeId(*el)),
        Change::Children { parent, added } => is_style_el(d, NodeId(*parent)) || added.iter().any(|&n| holds_style_el(d, NodeId(n))),
    });
    if hit {
        mark_style_dirty();
    }
}

/// AETHERSTYLEELEMENTSCRIPTINSERTED (SR1240): js/dom.rs `detach_node` (every removal and move): a node leaving a `style`, or a
/// subtree holding one, marks the page's style sheets stale (a removal's `Change` does not name the removed node).
pub(crate) fn style_detaching(node: usize) {
    if with_doc(|d| d.parent(NodeId(node)).is_some_and(|p| is_style_el(d, p)) || holds_style_el(d, NodeId(node))) {
        mark_style_dirty();
    }
}

/// AETHERSTYLEELEMENTSCRIPTINSERTED (SR1240): relayout: true (and cleared) when this page's style elements changed since the last
/// collection; counts a re-collect.
pub(crate) fn take_style_dirty() -> bool {
    let taken = take_style_dirty_quiet();
    if taken {
        RECOLLECTS.with(|c| c.set(c.get() + 1));
    }
    taken
}

/// AETHERSTYLEELEMENTSCRIPTINSERTED (SR1240): the load path: its collection already saw every parse-time change.
pub(crate) fn take_style_dirty_quiet() -> bool {
    let Some(k) = style_doc_key() else { return false };
    STYLE_DIRTY.with(|s| {
        let mut s = s.borrow_mut();
        let had = s.contains(&k);
        s.retain(|&x| x != k);
        had
    })
}

/// AETHERSTYLEELEMENTSCRIPTINSERTED (SR1240): the re-collects relayout ran on this thread (tests).
#[cfg(test)]
pub(crate) fn style_recollects() -> u64 {
    RECOLLECTS.with(|c| c.get())
}

// ---- AETHERDOCUMENTSTYLESHEETS (LEDGER SR1243): CSSOM-mutated style-element sheets in the one collector (named tail block) ----

/// AETHERDOCUMENTSTYLESHEETS (SR1243): a style element's sheet as CSSOM changed it: its document (`layout::doc_key`), the
/// element, the (text, media) the sheet was created from (the collector applies it only while they still hold: a text or
/// media change recreates the sheet, HTML §4.2.6), and its top-level rule texts (empty: disabled, or every rule deleted).
struct StyleOm {
    doc: usize,
    el: usize,
    src: (String, Option<String>),
    rules: Vec<String>,
}

thread_local! {
    static STYLE_OM: std::cell::RefCell<Vec<StyleOm>> = const { std::cell::RefCell::new(Vec::new()) };
    static STYLE_OM_RULES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// AETHERDOCUMENTSTYLESHEETS (SR1243): style element `id`'s (text, media) as the collector reads them: `media` trimmed, None
/// when empty or `all`.
fn style_source(d: &html_core::Document, id: NodeId) -> (String, Option<String>) {
    let media = d.element(id).and_then(|e| e.attr("media")).map(|m| m.trim().to_string()).filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("all"));
    (d.text_content(id), media)
}

/// AETHERDOCUMENTSTYLESHEETS (SR1243): stylesheets.rs `__css_owned`: ONE op on element `el`'s published sheet in the page's
/// document — "all" (the rule texts, the source taken now), "ins" / "set" (one rule text at `index`), "del", "clear" — then
/// SR1240's dirty flag: the next relayout re-collects once however many ops a task sent.
pub(crate) fn style_om_publish(el: usize, op: &str, index: usize, texts: Vec<String>) {
    let Some(doc) = style_doc_key() else { return };
    STYLE_OM_RULES.with(|c| c.set(c.get() + texts.len() as u64));
    let src = (op == "all").then(|| crate::css::link_source(el).unwrap_or_else(|| with_doc(|d| style_source(d, NodeId(el))))); // AETHERLINKSHEET (SR1254): a link owner's source is its applied text
    STYLE_OM.with(|m| {
        let mut m = m.borrow_mut();
        let at = m.iter().position(|o| o.doc == doc && o.el == el);
        match (op, at, src) {
            ("all", at, Some(src)) => {
                let o = StyleOm { doc, el, src, rules: texts };
                match at {
                    Some(i) => m[i] = o,
                    None => m.push(o),
                }
            }
            ("clear", Some(i), _) => {
                m.swap_remove(i);
            }
            (_, Some(i), _) => {
                let rules = &mut m[i].rules;
                let text = texts.into_iter().next().unwrap_or_default();
                match op {
                    "ins" if index <= rules.len() => rules.insert(index, text),
                    "del" if index < rules.len() => {
                        rules.remove(index);
                    }
                    "set" if index < rules.len() => rules[index] = text,
                    _ => {}
                }
            }
            _ => {}
        }
    });
    mark_style_dirty();
}

/// AETHERDOCUMENTSTYLESHEETS (SR1243): the collector's overlay for `root`'s document: each element's published rules joined
/// ONCE per collection; an element whose (text, media) still match its sheet's source paints the sheet (nothing when empty).
pub(crate) fn style_om_overlay(root: &crate::dom::NodeRef) -> impl FnMut((usize, String, Option<String>)) -> Option<(usize, String, Option<String>)> {
    let doc = crate::layout::doc_key(root);
    let mine: Vec<(usize, (String, Option<String>), String)> =
        STYLE_OM.with(|m| m.borrow().iter().filter(|o| Some(o.doc) == doc).map(|o| (o.el, o.src.clone(), o.rules.join("\n"))).collect());
    move |(el, text, media)| match mine.iter().find(|(e, (t, m), _)| *e == el && *t == text && *m == media) {
        Some((_, _, sheet)) if sheet.is_empty() => None,
        Some((_, _, sheet)) => Some((el, sheet.clone(), media)),
        None => Some((el, text, media)),
    }
}

/// AETHERDOCUMENTSTYLESHEETS (SR1243): the rule texts `__css_owned` received on this thread (each one a rule the prelude
/// serialised for an op; tests).
#[cfg(test)]
pub(crate) fn style_om_rules() -> u64 {
    STYLE_OM_RULES.with(|c| c.get())
}

// ---- AETHERAUDITJSSMALLFIXES (LEDGER SR1263): an element scroller reads back the position a script asked for in the same task (named tail block) ----

/// AETHERAUDITJSSMALLFIXES (SR1263): `el`'s scroll offset as script sees it: a queued instant request (`scrollTop =`, `scrollTo`,
/// `scrollBy`) clamped and snapped by the frame's own `scroll_target` over the last layout, as browsers answer after a
/// forced layout; with no request, or a smooth one, the frame's offset (mid-flight, the animated value). The apply, the
/// paint and the `scroll` event stay on the frame.
fn element_scroll_now(el: usize) -> (f32, f32) {
    let cur = crate::layout::element_scroll_offset(NodeId(el));
    let Some((x, y, b)) = crate::layout::pending_element_scroll(NodeId(el)) else { return cur };
    with_layout(|f| {
        let Some(tid) = f.tree.node_map.iter().find(|(_, n)| n.id() == NodeId(el) && n.is_element()).map(|(t, _)| *t) else { return cur };
        let smooth = match b {
            crate::layout::ScrollBehavior::Smooth => true,
            crate::layout::ScrollBehavior::Instant => false,
            crate::layout::ScrollBehavior::Auto => layout_core::scroll::smooth_behavior(&f.tree, tid),
        };
        if smooth { cur } else { layout_core::scroll::scroll_target(&f.tree, tid, x.unwrap_or(cur.0), y.unwrap_or(cur.1)) }
    })
}

// ---- AETHERSHADOWRENDER (LEDGER SR1262): a shadow root's style elements (named tail block) ----

/// AETHERSHADOWRENDER (SR1262): the `style` elements (type absent, empty or text/css) under `r` in tree order, each with its
/// (text, media) — [`style_element_sheets`]' walk (moved here verbatim), which [`shadow_style_sheets`] shares.
fn style_elements_under(d: &html_core::Document, r: NodeId) -> Vec<(usize, String, Option<String>)> {
    d.descendants(r)
        .filter_map(|i| d.element(i).filter(|e| e.local == "style").map(|e| (i, e)))
        .filter(|(_, e)| e.attr("type").is_none_or(|t| t.is_empty() || t.eq_ignore_ascii_case("text/css")))
        .map(|(i, _)| { let (t, m) = style_source(d, i); (i.0, t, m) }) // AETHERDOCUMENTSTYLESHEETS (SR1243): one source of (text, media) (tail block)
        .collect()
}

/// AETHERSHADOWRENDER (SR1262): the sheets of shadow root `root`'s `style` elements in tree order (CSS Scoping §3: they apply
/// to that shadow tree only), through the document collector's walk and CSP gate; the document's tree-order record is not
/// touched and no CSSOM overlay applies (owed AETHER-SHADOW-STYLESHEETS).
pub(crate) fn shadow_style_sheets(d: &html_core::Document, root: NodeId) -> Vec<String> {
    style_elements_under(d, root)
        .into_iter()
        .filter(|(el, text, _)| crate::security::style_element_allowed(*el, text))
        .map(|(_, text, media)| match media {
            Some(m) => format!("@media {m} {{\n{text}\n}}"),
            None => text,
        })
        .collect()
}

// ---- AETHERHITRECTTRANSFORM (LEDGER SR1266): transformed rects, the computed matrix and the ONE hit predicate (named tail block) ----

/// AETHERHITRECTTRANSFORM (SR1266): every element's taffy node in the flush tree (built once per flush).
fn element_tids(tree: &crate::layout::LayoutTree) -> HashMap<NodeId, taffy::NodeId> {
    tree.node_map.iter().filter(|(_, n)| n.is_element()).map(|(t, n)| (n.id(), *t)).collect()
}

/// AETHERHITRECTTRANSFORM (SR1266): whether any box of the flush tree carries a transform (or an individual transform
/// property); with none, and no animation running, every rect takes the identity fast path ([`rect_transformed`]).
fn any_transform(tree: &crate::layout::LayoutTree) -> bool {
    tree.paint_map.values().any(|p| p.transform.is_some() || p.tf_translate.is_some() || p.tf_rotate.is_some() || p.tf_scale.is_some())
}

/// AETHERHITRECTTRANSFORM (SR1266): THE hit predicate of real pointer input (`hit_test_at`'s `hit_ok`) and of
/// `elementFromPoint`: true when `el` is no hit target — computed `pointer-events: none` (it inherits: an `auto` child of
/// a `none` parent is a target) or `visibility: hidden` / `collapse` from the cascade (the nearest declared value of `el`
/// and its ancestors: a `visible` child of a hidden parent is a target). Never `paint.hidden`, which `opacity: 0` also sets:
/// an `opacity: 0` box IS a target. Asked only for a box the point is inside; cost: two walks of `el`'s ancestors up to
/// the nearest declaration (cached cascade lookups).
pub(crate) fn hit_excluded(el: usize) -> bool {
    if page(|p| p.doc.is_none()) || !dom::is_connected(el) {
        return false;
    }
    if computed_value(el, "pointer-events") == "none" {
        return true;
    }
    let mut cur = Some(el);
    while let Some(e) = cur {
        match cascaded_declared(e, "visibility").as_deref() {
            Some("hidden" | "collapse") => return true,
            Some("visible" | "initial" | "unset" | "revert" | "revert-layer") => return false,
            _ => cur = with_doc(|d| d.parent_element(NodeId(e)).map(|p| p.0)),
        }
    }
    false
}

/// AETHERHITRECTTRANSFORM (SR1266): element `el`'s (taffy node `t`) transform in border-box-local px through the painter's
/// ONE builder (`PaintStyle::transform_matrix`): its `transform` list is the value a running animation or transition
/// applies now (`anim::commit_values`), else the cascaded value (the flush tree may hold a value sampled mid-flight),
/// parsed by the cascade's own `parse_transform_list`. `list_only` (getComputedStyle): the list's matrix alone, without
/// translate / rotate / scale and transform-origin. Some(identity) for a non-empty identity list; None = none.
fn live_matrix(f: &Flushed, el: usize, t: taffy::NodeId, list_only: bool) -> Option<[f32; 6]> {
    let (p, l) = (f.tree.paint_map.get(&t)?, f.tree.taffy.layout(t).ok()?);
    let ids = crate::css::anim::with_timeline(|tl| tl.animation_ids(Some(&NodeId(el))));
    let live = ids.into_iter().filter_map(|id| crate::css::anim::commit_values(id, NodeId(el)).into_iter().find(|(k, _)| k == "transform")).last().map(|(_, v)| v);
    let list = live.or_else(|| cascaded_value(el, "transform")).and_then(|v| layout_core::css::parse_transform_list(&v, &crate::css::parse_cx()));
    if list.is_none() && !list_only {
        return p.transform_matrix(l.size.width, l.size.height);
    }
    let mut p = p.clone();
    if let Some(list) = list {
        p.transform = Some(list);
    }
    if list_only {
        (p.tf_translate, p.tf_rotate, p.tf_scale, p.transform_origin) = (None, None, None, Some([[0.0, 0.0], [0.0, 0.0]]));
    }
    let any = p.transform.as_ref().is_some_and(|v| !v.is_empty()) || p.tf_translate.is_some() || p.tf_rotate.is_some() || p.tf_scale.is_some();
    p.transform_matrix(l.size.width, l.size.height).or(any.then_some(layout_core::paint::IDENTITY))
}

/// AETHERHITRECTTRANSFORM (SR1266): document rect `r` of element `id` mapped through its own and every ancestor's transform
/// (T(o)·M·T(-o) about each box's document origin, composed up the taffy parent chain) as the axis-aligned bounding box
/// of its four corners (CSSOM View §6 getBoundingClientRect). Identity fast path: no box transformed and no animation
/// running, or the composition is the identity — `r` unchanged.
fn rect_transformed(f: &Flushed, id: NodeId, r: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
    use layout_core::paint::{mat_apply, mat_mul, IDENTITY};
    if !f.any_tf && !crate::css::anim::with_timeline(|t| t.active()) {
        return r;
    }
    let (mut m, mut t) = (IDENTITY, f.tids.get(&id).copied());
    while let Some(n) = t {
        if let Some(e) = f.tree.node_map.get(&n).filter(|n| n.is_element()).map(|n| n.id()) {
            if let (Some(xf), Some(b)) = (live_matrix(f, e.0, n, false), f.boxes.get(&e).and_then(|v| v.first())) {
                m = mat_mul(mat_mul(mat_mul([1.0, 0.0, 0.0, 1.0, b.0, b.1], xf), [1.0, 0.0, 0.0, 1.0, -b.0, -b.1]), m);
            }
        }
        t = f.tree.taffy.parent(n);
    }
    if m == IDENTITY {
        return r;
    }
    let pts = [(r.0, r.1), (r.0 + r.2, r.1), (r.0, r.1 + r.3), (r.0 + r.2, r.1 + r.3)].map(|(x, y)| mat_apply(m, x, y));
    let (x0, y0) = pts.iter().fold((f32::INFINITY, f32::INFINITY), |a, p| (a.0.min(p.0), a.1.min(p.1)));
    let (x1, y1) = pts.iter().fold((f32::NEG_INFINITY, f32::NEG_INFINITY), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    (x0, y0, x1 - x0, y1 - y0)
}

/// AETHERHITRECTTRANSFORM (SR1266): getComputedStyle's `transform` (css-transforms-1 §7.1 resolved value): `matrix(a, b, c,
/// d, e, f)` of the list now (a running transition's current value too), each at 6 decimals, or `none`; None (the
/// cascaded road) for an element without a box. `element.style.transform` keeps the cascaded text.
fn transform_computed(el: usize) -> Option<String> {
    with_layout(|f| {
        let t = *f.tids.get(&NodeId(el))?;
        let num = |v: &f32| format!("{}", (*v as f64 * 1e6).round() / 1e6 + 0.0);
        Some(live_matrix(f, el, t, true).map_or_else(|| "none".to_string(), |m| format!("matrix({})", m.iter().map(num).collect::<Vec<_>>().join(", "))))
    })
}

// ---- AETHERSVGINLINEPAINT (LEDGER SR1287): the svg painter's reads of the page cascade, and the gate that skips them (named tail block) ----

/// AETHERSVGINLINEPAINT (SR1287): `prop`'s cascaded author value on `node` ([`cascaded_declared`]: every author sheet and the
/// style attribute, shorthands expanded); None when `node` is not in the page's document.
pub(crate) fn svg_cascaded(node: &crate::dom::NodeRef, prop: &str) -> Option<String> {
    page(|p| p.doc.as_ref().is_some_and(|d| d.same_document(node))).then(|| cascaded_declared(node.id().0, prop)).flatten()
}

thread_local! {
    /// SR1287: ((DOM version, CSSOM rule edits), whether any page sheet sets an SVG-only presentation property).
    static SVG_SHEET_GATE: std::cell::Cell<Option<((u64, u64), bool)>> = const { std::cell::Cell::new(None) };
}

/// AETHERSVGINLINEPAINT (SR1287): whether any page sheet (`current_sheets`) declares an SVG-only presentation property
/// (`fill*`, `stroke*`, `stop-*`, `clip-rule`), computed once per (DOM version, CSSOM rule edits) by a text scan. False (the
/// common icon page: attributes + currentColor) lets the painter skip every cascade read.
pub(crate) fn svg_page_css() -> bool {
    let key = svg_css_key();
    if !page(|p| p.doc.is_some()) {
        return false;
    }
    if let Some((_, g)) = SVG_SHEET_GATE.with(|c| c.get()).filter(|e| e.0 == key) {
        return g;
    }
    let g = current_sheets().iter().any(|s| svg_sheet_sets(&s.to_ascii_lowercase()));
    SVG_SHEET_GATE.with(|c| c.set(Some((key, g))));
    g
}

/// SR1287: a property name `fill*` / `stroke*` / `stop-*` / `clip-rule` at a token start followed (after `[a-z-]*` and
/// blanks) by `:` in the lower-cased sheet text `s`. Over-matching only costs the cascade read.
pub(crate) fn svg_sheet_sets(s: &str) -> bool {
    let b = s.as_bytes();
    ["fill", "stroke", "stop-", "clip-rule"].iter().any(|w| {
        s.match_indices(w).any(|(i, _)| {
            if i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'-') {
                return false;
            }
            let mut j = i + w.len();
            while j < b.len() && (b[j].is_ascii_lowercase() || b[j] == b'-') { j += 1; }
            while j < b.len() && b[j].is_ascii_whitespace() { j += 1; }
            j < b.len() && b[j] == b':'
        })
    })
}

/// SR1287: what the page's styling of an svg can change with: (DOM version, CSSOM rule edits) — the painter's memo key part.
pub(crate) fn svg_css_key() -> (u64, u64) {
    (page(|p| p.version), STYLE_OM_RULES.with(|c| c.get()))
}

// ---- AETHERSVGDOMGEOMETRY (LEDGER SR1297): an svg's content box for its geometry, SVG presentation attributes in the cascade, the transform of an unboxed svg element (named tail block) ----

thread_local! {
    /// SR1297: ((DOM version, CSSOM rule edits), whether any page sheet names `transform`).
    static SVG_TF_GATE: std::cell::Cell<Option<((u64, u64), bool)>> = const { std::cell::Cell::new(None) };
    /// SR1297: outer svg -> the fingerprint of its hovered descendants at its last paint (`render::svg_live_key`).
    static SVG_HOVER: std::cell::RefCell<HashMap<usize, u64>> = std::cell::RefCell::new(HashMap::new());
}

/// AETHERSVGDOMGEOMETRY (SR1297): element `el`'s content box in client coordinates (its border box through [`bounding`],
/// less the taffy border and padding): the origin and size an inline svg's geometry is laid in. None without a box.
pub(crate) fn svg_content_box(el: usize) -> Option<(f64, f64, f64, f64)> {
    let (p, b) = with_layout(|f| f.tids.get(&NodeId(el)).and_then(|t| f.tree.taffy.layout(*t).ok()).map(|l| (l.padding, l.border)))?;
    let (x, y, w, h) = bounding(el);
    let (l, t) = ((p.left + b.left) as f64, (p.top + b.top) as f64);
    Some((x + l, y + t, w - l - (p.right + b.right) as f64, h - t - (p.bottom + b.bottom) as f64))
}

/// AETHERSVGDOMGEOMETRY (SR1297): whether `n` is in the page's document (the painter asks before reading the page's timeline).
pub(crate) fn svg_in_page(n: &crate::dom::NodeRef) -> bool {
    page(|p| p.doc.as_ref().is_some_and(|d| d.same_document(n)))
}

/// AETHERSVGDOMGEOMETRY (SR1297): SVG 2 §6.6, a presentation attribute on an SVG element is an author declaration of zero
/// specificity placed before every other: [`cascaded_value`] asks it only when no sheet or style attribute declares `prop`.
fn svg_presentation(el: usize, prop: &str) -> Option<String> {
    const PRES: [&str; 14] = [
        "fill", "stroke", "stroke-width", "opacity", "fill-opacity", "stroke-opacity", "stroke-dasharray", "stroke-dashoffset", "stroke-linecap", "stroke-linejoin", "fill-rule", "visibility", "display", "pointer-events",
    ];
    if !PRES.contains(&prop) {
        return None;
    }
    with_doc(|d| d.element(NodeId(el)).filter(|e| e.ns == html_core::Namespace::Svg).and_then(|e| e.attr(prop)).map(|v| v.trim().to_string()))
}

/// AETHERSVGDOMGEOMETRY (SR1297): an SVG paint value as Chromium's getComputedStyle serializes it: `fill` / `stroke` colours as
/// `rgb()`, a unitless `stroke-width` / `stroke-dashoffset` in px, `stroke-dasharray` as `Npx, Npx`; the rest unchanged.
fn svg_computed(prop: &str, v: String) -> String {
    let px = |t: &str| t.parse::<f64>().map(|n| format!("{}px", trim_num(n))).unwrap_or_else(|_| t.to_string());
    match prop {
        "fill" | "stroke" => css_core::color::parse_color(&css_core::parser::parse_component_values(&v)).map(|c| color_string(&c)).unwrap_or(v),
        "stroke-width" | "stroke-dashoffset" => px(v.trim()),
        "stroke-dasharray" if v.trim() != "none" => v.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).map(px).collect::<Vec<_>>().join(", "),
        _ => v,
    }
}

/// SR1297: whether `el`'s `transform` / `transform-origin` cascade is worth reading: a page sheet (once per [`svg_css_key`]) or
/// `el`'s style attribute names `transform`.
fn svg_tf_css(el: usize) -> bool {
    let key = svg_css_key();
    let g = match SVG_TF_GATE.with(|c| c.get()).filter(|e| e.0 == key) {
        Some((_, g)) => g,
        None => {
            let g = current_sheets().iter().any(|s| s.contains("transform"));
            SVG_TF_GATE.with(|c| c.set(Some((key, g))));
            g
        }
    };
    g || with_doc(|d| d.element(NodeId(el)).and_then(|e| e.attr("style")).is_some_and(|v| v.contains("transform")))
}

/// AETHERSVGDOMGEOMETRY (SR1297): SVG element `el`'s CSS transform list as a matrix (origin 0 0): the list a running animation
/// applies (`Timeline::effect_values` over `anim::base_value`, `commit_values`'s road without its CSS-text round trip, which
/// keeps 3 decimals), else its cascaded `transform` parsed by `parse_transform_list`; built by `PaintStyle::transform_matrix`.
/// None when neither sets one.
fn svg_tf_list(el: usize) -> Option<[f32; 6]> {
    let (now, cx) = (crate::css::anim::now_ms(), crate::css::parse_cx());
    let base = |q: &str| crate::css::anim::base_value(NodeId(el), q);
    let live = crate::css::anim::with_timeline(|t| {
        let ops = |id| t.effect_values::<crate::layout::AetherHost>(id, now, &base, &cx)?.into_iter().find_map(|(k, v)| match v {
            layout_core::anim::AnimValue::Transform(ops) if k == "transform" => Some(ops),
            _ => None,
        });
        t.animation_ids(Some(&NodeId(el))).into_iter().filter_map(ops).last()
    });
    let ops = match live {
        Some(ops) => ops,
        None => layout_core::css::parse_transform_list(&svg_tf_css(el).then(|| cascaded_declared(el, "transform")).flatten()?, &cx)?,
    };
    let mut p = crate::layout::PaintStyle::default();
    p.transform = Some(ops);
    p.transform_origin = Some([[0.0, 0.0], [0.0, 0.0]]);
    Some(p.transform_matrix(0.0, 0.0).unwrap_or(layout_core::paint::IDENTITY))
}

/// AETHERSVGDOMGEOMETRY (SR1297): getComputedStyle's `transform` of an unboxed SVG element (a shape inside an inline svg):
/// [`svg_tf_list`] serialized as [`transform_computed`] serializes a box's.
fn svg_transform_computed(el: usize) -> Option<String> {
    if !with_doc(|d| d.element(NodeId(el)).is_some_and(|e| e.ns == html_core::Namespace::Svg)) {
        return None;
    }
    let num = |v: &f32| format!("{}", (*v as f64 * 1e6).round() / 1e6 + 0.0);
    Some(format!("matrix({})", svg_tf_list(el)?.iter().map(num).collect::<Vec<_>>().join(", ")))
}

/// AETHERSVGDOMGEOMETRY (SR1297): the matrix the painter writes for SVG element `el`: [`svg_tf_list`] about its
/// `transform-origin` under SVG's initial `transform-box: view-box` (keywords, percentages and lengths of the outer svg's
/// viewBox size, else its content box; Chromium 158: `center` on a 200px svg is `100px 100px`).
pub(crate) fn svg_anim_matrix(el: usize) -> Option<[f32; 6]> {
    let [a, b, c, d, e, f] = svg_tf_list(el)?;
    let Some(v) = svg_tf_css(el).then(|| cascaded_declared(el, "transform-origin")).flatten() else { return Some([a, b, c, d, e, f]) };
    let svg = crate::render::svg_outer(&dom::node_ref(el));
    let vb: Vec<f32> = svg.as_ref().and_then(|s| s.as_element()?.attributes.borrow().get("viewBox").map(str::to_string)).map(|v| v.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|t| t.parse().ok()).collect()).unwrap_or_default();
    let full = if vb.len() == 4 { (vb[2], vb[3]) } else { svg.and_then(|s| svg_content_box(s.id().0)).map_or((0.0, 0.0), |r| (r.2 as f32, r.3 as f32)) };
    let mut t: Vec<&str> = v.split_whitespace().collect();
    if matches!(t.first(), Some(&("top" | "bottom"))) {
        t.insert(0, "center");
    }
    let at = |i: usize, full: f32| match t.get(i).copied().unwrap_or("center") {
        "left" | "top" => 0.0,
        "center" => full / 2.0,
        "right" | "bottom" => full,
        s => s.strip_suffix('%').and_then(|n| n.parse::<f32>().ok()).map(|p| p * full / 100.0).unwrap_or_else(|| s.trim_end_matches("px").parse().unwrap_or(0.0)),
    };
    let (ox, oy) = (at(0, full.0), at(1, full.1));
    Some([a, b, c, d, e + ox - (a * ox + c * oy), f + oy - (b * ox + d * oy)])
}

/// AETHERSVGDOMGEOMETRY (SR1297): a `:hover` rule on a shape: when outer svg `svg`'s hovered descendants (fingerprint `k`)
/// changed since its last paint, the per-DOM-version cascade cache ([`cascaded_declared`], which matches `:hover` against the
/// engine's hover chain) is dropped so the painter reads the hovered values.
pub(crate) fn svg_hover_sync(svg: usize, k: u64) {
    if SVG_HOVER.with(|m| m.borrow_mut().insert(svg, k).is_some_and(|o| o != k)) {
        CASCADED.with(|c| *c.borrow_mut() = None);
    }
}

// ---- AETHERLAYOUTREMAINDERS (LEDGER SR1299): the computed overflow pair, aspect-ratio serialisation, the scroll write on a non-scroll container (named tail block) ----

/// AETHERLAYOUTREMAINDERS (SR1299): the computed (overflow-x, overflow-y) from the cascaded pair, css-overflow-3 §3.1 as Chromium
/// 158 computes it: a `visible` axis beside a `hidden` / `scroll` / `auto` one becomes `auto`; `clip` stays `clip`.
fn overflow_pair(el: usize) -> (String, String) {
    let side = |p: &str| cascaded_value(el, p).map(|v| v.to_ascii_lowercase()).unwrap_or_else(|| "visible".into());
    let (x, y) = (side("overflow-x"), side("overflow-y"));
    let scrolls = |v: &str| matches!(v, "hidden" | "scroll" | "auto" | "overlay");
    let fix = |v: &str, o: &str| if v == "visible" && scrolls(o) { "auto".to_string() } else { v.to_string() };
    (fix(&x, &y), fix(&y, &x))
}

/// AETHERLAYOUTREMAINDERS (SR1299): `computed_value` for overflow-x / overflow-y / overflow (the pair; the shorthand is `x`, or
/// `x y` when they differ: Chromium 158 `hidden auto`) and aspect-ratio (`<a> / <b>` with `b` 1 when omitted, `auto ` kept in
/// front: Chromium 158 `16 / 9`, `auto 2 / 1`, `2 / 1`); None for every other property.
fn overflow_aspect_computed(el: usize, prop: &str) -> Option<String> {
    match prop {
        "overflow-x" => Some(overflow_pair(el).0),
        "overflow-y" => Some(overflow_pair(el).1),
        "overflow" => {
            let (x, y) = overflow_pair(el);
            Some(if x == y { x } else { format!("{x} {y}") })
        }
        "aspect-ratio" => {
            let v = cascaded_value(el, prop)?.to_ascii_lowercase();
            let auto = v.split_whitespace().any(|t| t == "auto");
            let nums: Vec<f64> = v.replace('/', " ").split_whitespace().filter(|t| *t != "auto").map(|t| t.parse::<f64>()).collect::<Result<_, _>>().ok()?;
            let (a, b) = match nums.as_slice() {
                [] => return Some(v),
                [a] => (*a, 1.0),
                [a, b] => (*a, *b),
                _ => return None,
            };
            Some(format!("{}{} / {}", if auto { "auto " } else { "" }, trim_num(a), trim_num(b)))
        }
        _ => None,
    }
}

/// AETHERLAYOUTREMAINDERS (SR1299): CSSOM View §7: a scrollTop / scrollLeft write on an element that is no scroll container
/// does nothing (Chromium 158: an `overflow: clip` or `visible` box reads back 0). The pair is visible / clip on both axes;
/// form controls keep the write (their UA overflow, which the author cascade does not hold: a textarea scrolls).
fn no_scroll_container(el: usize) -> bool {
    let (x, y) = overflow_pair(el);
    let still = |v: &str| matches!(v, "visible" | "clip");
    still(&x) && still(&y) && !with_doc(|d| ["textarea", "select", "input", "iframe"].iter().any(|t| dom::is_html_tag(d, el, t)))
}

// ---- AETHERCSSOMSCROLLEXTENT (LEDGER SR1275): scrollWidth / scrollHeight read layout_core's one scroll extent (named tail block) ----

/// AETHERCSSOMSCROLLEXTENT (SR1275): CSSOM View §6 — element `el`'s scrolling area (w, h) from its padding-box origin:
/// `layout_core::scroll::scroll_size`, THE extent the scroller clamp (`max_scroll`) reads, on the element's own box, for
/// every `overflow` value (a `visible` box is measured as if it scrolled): its descendants' boxes and end margins, text and
/// line boxes, abspos boxes whose containing block chain reaches it, plus the end padding, never below the client size.
/// Memoized per flush in [`Flushed`] by box (the extent reads layout only, never the scroll offsets). None for an inline
/// box or an element with no box: the caller keeps its value.
fn scroll_extent_of(el: usize) -> Option<(f32, f32)> {
    if computed_value(el, "display") == "inline" {
        return None;
    }
    with_layout(|f| {
        let t = f.tree.node_map.iter().find(|(_, n)| n.id() == NodeId(el)).map(|(t, _)| *t)?;
        f.tree.taffy.layout(t).ok()?;
        Some(*f.extent.borrow_mut().entry(t).or_insert_with(|| layout_core::scroll::scroll_size(&f.tree, t)))
    })
}

// ---- AETHERTEXTINDENTFIRSTLINE (LEDGER SR1282): an inline's offset box spans its line fragments (named tail block) ----

/// AETHERTEXTINDENTFIRSTLINE (SR1282): CSSOM View §7 for an element's border-box fragments `v` (document space):
/// offsetLeft / offsetTop from the FIRST fragment's top-left, offsetWidth / offsetHeight from the bounding box of all of
/// them (Chromium: a link wrapped over two lines is as wide as its lines' union and two lines tall). With several
/// fragments the empty ones are left out, as [`bounding`] does. One fragment (a block) answers itself.
fn offset_fragments(v: &[(f32, f32, f32, f32)]) -> Option<(f32, f32, f32, f32)> {
    let &(x, y, w, h) = v.first()?;
    let live: Vec<_> = v.iter().filter(|r| v.len() == 1 || r.2 > 0.0 || r.3 > 0.0).collect();
    if live.len() < 2 {
        return Some((x, y, w, h));
    }
    let x0 = live.iter().map(|r| r.0).fold(f32::INFINITY, f32::min);
    let y0 = live.iter().map(|r| r.1).fold(f32::INFINITY, f32::min);
    let x1 = live.iter().map(|r| r.0 + r.2).fold(f32::NEG_INFINITY, f32::max);
    let y1 = live.iter().map(|r| r.1 + r.3).fold(f32::NEG_INFINITY, f32::max);
    Some((x, y, x1 - x0, y1 - y0))
}

// ---- AETHERRANGERECTSCARETPOINT (LEDGER SR1284): Range rects and caret-from-point on the painter's range plan and painted text boxes; computed font-stretch (named tail block) ----

/// AETHERRANGERECTSCARETPOINT (SR1284): an element's bounding client rect (the union of its client rects).
fn bounding(el: usize) -> (f64, f64, f64, f64) {
    union_of(client_rects(el))
}

/// AETHERRANGERECTSCARETPOINT (SR1284): a DOMRectList of `rects` (an Array whose prototype is DOMRectList.prototype).
pub(super) fn rect_list(vm: &mut Vm, rects: Vec<(f64, f64, f64, f64)>) -> Value {
    let vals: Vec<Value> = rects.into_iter().map(|r| rect_obj(vm, r, false)).collect();
    let arr = vm.new_array(vals);
    let p = iface("DOMRectList").unwrap().proto;
    vm.heap.get_mut(arr).proto = Some(p);
    Value::Object(arr)
}

pub(super) fn rect_value(vm: &mut Vm, r: (f64, f64, f64, f64)) -> Value {
    rect_obj(vm, r, false)
}

/// AETHERRANGERECTSCARETPOINT (SR1284): one text fragment of the script-side layout ([`with_layout`]) where it shows NOW,
/// in viewport px: the painted box (x, line top / bottom, font) of the same fragment when the last frame painted it
/// (render::TextBox, the record press_at's hit reads), else the layout's own fragment box (`adv` None: an unpainted or
/// stale frame — a span inside it is interpolated by character, AETHER-RANGE-RECTS-UNPAINTED owes glyph precision).
struct Placed {
    ifc: taffy::NodeId,
    frag: usize,
    node: taffy::NodeId,
    dom: usize,
    x: f32,
    w: f32,
    top: f32,
    bottom: f32,
    adv: Option<crate::fonts::lines::Advancer>,
}

/// Every text fragment of `f`'s tree, placed (built once per call): per DOM Text node, the k-th painted box (by fragment
/// index) pairs with the k-th fragment of that node in this tree when their widths agree within 0.5px.
fn placed(f: &Flushed, scroll: (f64, f64)) -> Vec<Placed> {
    let mut painted: HashMap<usize, Vec<crate::render::TextBox>> = HashMap::new();
    for b in crate::render::text_boxes() {
        painted.entry(b.dom).or_default().push(b);
    }
    for v in painted.values_mut() {
        v.sort_by_key(|b| b.frag);
    }
    let mut seen: HashMap<usize, usize> = HashMap::new();
    let (sx, sy) = (scroll.0 as f32, scroll.1 as f32);
    layout_core::hit::text_boxes(&f.tree)
        .into_iter()
        .map(|c| {
            let dom = f.tree.node_map.get(&c.node).map_or(usize::MAX, |n| n.id().0);
            let k = seen.entry(dom).or_insert(0);
            *k += 1;
            let p = painted.get(&dom).and_then(|v| v.get(*k - 1)).filter(|b| (b.w - c.w).abs() < 0.5);
            match p {
                Some(b) => {
                    let (dx, dy) = (b.scroll.0 as f32 - sx, b.scroll.1 as f32 - sy);
                    Placed { ifc: c.ifc, frag: c.frag, node: c.node, dom, x: b.x + dx, w: c.w, top: b.top + dy, bottom: b.bottom + dy, adv: Some(b.adv) }
                }
                None => Placed { ifc: c.ifc, frag: c.frag, node: c.node, dom, x: c.x - sx, w: c.w, top: c.top - sy, bottom: c.bottom - sy, adv: None },
            }
        })
        .collect()
}

/// The pen-relative x extent of bytes [s, e) of placed fragment `p` (text `text`): the painter's span, else by character.
fn span_in(p: &Placed, text: &str, s: usize, e: usize) -> (f32, f32) {
    match &p.adv {
        Some(a) => crate::selection::frag_span(a, text, s, e),
        None => {
            let n = text.chars().count().max(1) as f32;
            let at = |b: usize| p.w * text[..b.min(text.len())].chars().count() as f32 / n;
            (at(s), at(e))
        }
    }
}

/// AETHERRANGERECTSCARETPOINT (SR1284): CSSOM View §6.4 (Range getClientRects): the client rects of the Text parts of the range (start, end) —
/// one per selected fragment part, through the painter's own range plan (`selection::plan_range`); a range collapsed in
/// a Text node gives one zero-width rect at its caret, the line box tall (what Chromium answers: caret-anchored popups).
pub(super) fn range_text_rects(s: (usize, u32), e: (usize, u32)) -> Vec<(f64, f64, f64, f64)> {
    use crate::layout::inline::Frag;
    let collapsed = s == e;
    let (mut a, mut b) = (crate::selection::Point { node: s.0, offset: s.1 }, crate::selection::Point { node: e.0, offset: e.1 });
    let mut at_end = false;
    if collapsed {
        let len = with_doc(|d| matches!(d.data(NodeId(s.0)), html_core::NodeData::Text(_)).then(|| crate::selection::node_length(d, s.0))).unwrap_or(0);
        if len == 0 {
            return Vec::new();
        }
        if s.1 < len { b.offset = s.1 + 1 } else { a.offset = len - 1; at_end = true; }
    }
    let sel = crate::selection::Selection { anchor: a, focus: b };
    let scroll = page(|p| p.scroll);
    with_layout(|f| {
        let mut plans: HashMap<taffy::NodeId, HashMap<usize, crate::selection::FragSel>> = HashMap::new();
        let mut out = Vec::new();
        for p in placed(f, scroll) {
            let plan = plans.entry(p.ifc).or_insert_with(|| crate::selection::plan_range(&f.tree, p.ifc, sel));
            let Some(fs) = plan.get(&p.frag).filter(|fs| fs.end > fs.start) else { continue };
            let Some(Frag::Text { text, .. }) = f.tree.inline.get(&p.ifc).and_then(|il| il.frags.get(p.frag)) else { continue };
            let (x0, x1) = span_in(&p, text, fs.start, fs.end);
            let (x0, x1) = if collapsed { let c = if at_end { x1 } else { x0 }; (c, c) } else { (x0, x1) };
            out.push(((p.x + x0) as f64, p.top as f64, (x1 - x0) as f64, (p.bottom - p.top) as f64));
            if collapsed {
                break;
            }
        }
        out
    })
}

/// AETHERRANGERECTSCARETPOINT (SR1284): CSSOM View §6.1 caretPositionFromPoint's (node, offset) at viewport (x, y):
/// None outside the viewport or over no box ([`hit_test`], its pointer-events / visibility filter); a text control's
/// host element and 0 (Chromium's answer for the shadow-included case; AETHER-CARET-FROM-POINT-SHADOW owed); over an
/// img its parent and the img's index (+1 past its middle); else the ONE text hit press_at places a caret with
/// (`layout_core::hit::hit`, through `selection::caret_x` on painted boxes, by character on unpainted ones) over the
/// placed fragments whose parent element is not excluded; no text at all: (that element, 0).
pub(super) fn caret_at(x: f64, y: f64) -> Option<(usize, u32)> {
    let el = *hit_test(x, y).first()?;
    let tag = with_doc(|d| dom::local_name_in(d, el));
    if matches!(tag.as_str(), "input" | "textarea") {
        return Some((el, 0));
    }
    if tag == "img" {
        let past = client_rects(el).first().is_some_and(|r| x > r.0 + r.2 / 2.0);
        return dom::parent_of(el).map(|p| (p, super::range::index_of(el) + past as u32));
    }
    let scroll = page(|p| p.scroll);
    let boxes = with_layout(|f| placed(f, scroll));
    let mut excluded: HashMap<usize, bool> = HashMap::new();
    for p in &boxes {
        if let Some(par) = dom::parent_of(p.dom) {
            excluded.entry(par).or_insert_with(|| computed_value(par, "pointer-events") == "none" || computed_value(par, "visibility") == "hidden");
        }
    }
    let keep: Vec<&Placed> = boxes.iter().filter(|p| !dom::parent_of(p.dom).is_some_and(|par| excluded.get(&par) == Some(&true))).collect();
    let hit = with_layout(|f| {
        let core: Vec<layout_core::hit::TextBox> = keep.iter().map(|p| layout_core::hit::TextBox { ifc: p.ifc, frag: p.frag, node: p.node, x: p.x, w: p.w, top: p.top, bottom: p.bottom }).collect();
        let caret = |i: usize, text: &str, b: usize| span_in(keep[i], text, b, b).0;
        layout_core::hit::hit(&f.tree, &core, |_| (x as f32, y as f32), caret, |n| n.id().0).map(|h| (h.point.node, h.point.offset))
    });
    Some(hit.unwrap_or((el, 0)))
}

/// The natives' entry: the point arguments (elementFromPoint's checks) and the page's own document, then [`caret_at`].
pub(super) fn caret_hit(vm: &mut Vm, ctx: &CallCtx, what: &str) -> JsResult<Option<(usize, u32)>> {
    let (x, y) = point_args(vm, ctx, what)?;
    Ok(if this_main_doc(vm, ctx) { caret_at(x, y) } else { None })
}

/// AETHERRANGERECTSCARETPOINT (SR1284): css-fonts-4 §2.3: computed `font-stretch` is a percentage (Chromium: condensed
/// "75%", semi-condensed "87.5%"); a declared percentage passes through.
fn font_stretch_computed(el: usize) -> String {
    let v = cascaded_value(el, "font-stretch").unwrap_or_default();
    let v = v.trim();
    if v.ends_with('%') && layout_core::css::parse_font_stretch(v).is_some() {
        return v.to_string();
    }
    match layout_core::css::parse_font_stretch(v).unwrap_or(100) {
        63 => "62.5%".into(),
        88 => "87.5%".into(),
        113 => "112.5%".into(),
        p => format!("{p}%"),
    }
}
