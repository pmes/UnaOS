// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10650-SR10653): the smallest pictures that ask for the most, one for each road the reading of the
//! crate found. Built here; no file is fetched.

pub fn svg(body: &str) -> Vec<u8> {
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 99 99' width='99' height='99'>{body}</svg>").into_bytes()
}

/// `levels` of `tag`, each holding ten of `each(level below)`; `leaf` is level 0.
fn tower(levels: usize, leaf: &str, open: impl Fn(usize) -> String, close: &str, each: impl Fn(usize) -> String) -> String {
    let mut s = String::from(leaf);
    for i in 1..=levels {
        s += &open(i);
        s += &each(i - 1).repeat(10);
        s += close;
    }
    s
}

pub fn b64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            (0..4).map(move |i| if i <= c.len() { T[(v >> (18 - 6 * i)) as usize & 63] as char } else { '=' })
        })
        .collect()
}

/// A filter of `prims` on a square.
fn filtered(prims: &str, on: &str) -> String {
    format!("<filter id='f' x='0' y='0' width='1' height='1'>{prims}</filter><rect width='99' height='99' fill='#fa08' {on} filter='url(#f)'/>")
}

/// (name, the picture). Every one is wrong at 48f9cd707 (a hang, an abort, a panic, or gigabytes).
pub fn cases() -> Vec<(&'static str, Vec<u8>)> {
    let sq = "<rect id='a0' width='99' height='99'/>";
    let mut v: Vec<(&'static str, Vec<u8>)> = Vec::new();
    // ---- what refers to something else
    v.push(("clip_of_clips", {
        let t = tower(9, "<clipPath id='a0'><rect width='99' height='99'/></clipPath>", |i| format!("<clipPath id='a{i}'>"), "</clipPath>", |i| format!("<rect width='99' height='99' clip-path='url(#a{i})'/>"));
        svg(&format!("{t}<rect width='99' height='99' clip-path='url(#a9)'/>"))
    }));
    v.push(("mask_of_masks", {
        let t = tower(9, "<mask id='a0'><rect width='99' height='99'/></mask>", |i| format!("<mask id='a{i}'>"), "</mask>", |i| format!("<rect width='99' height='99' mask='url(#a{i})'/>"));
        svg(&format!("{t}<rect width='99' height='99' mask='url(#a9)'/>"))
    }));
    v.push(("pattern_of_patterns", {
        let t = tower(9, "<linearGradient id='a0'><stop/></linearGradient>", |i| format!("<pattern id='a{i}' width='1' height='1'>"), "</pattern>", |i| format!("<rect width='99' height='99' fill='url(#a{i})'/>"));
        svg(&format!("{t}<rect width='99' height='99' fill='url(#a9)'/>"))
    }));
    v.push(("marker_of_markers", {
        let t = tower(9, "<marker id='a0'><rect width='9' height='9'/></marker>", |i| format!("<marker id='a{i}'>"), "</marker>", |i| format!("<path d='M0 0h1v1' marker-mid='url(#a{i})'/>"));
        svg(&format!("{t}<path d='M0 0h1v1' marker-mid='url(#a9)'/>"))
    }));
    v.push(("image_of_images", {
        let mut inner = String::from("<rect width='9' height='9'/>");
        for _ in 0..2 {
            let one = format!("<svg xmlns='http://www.w3.org/2000/svg' width='900' height='900'>{}</svg>", inner);
            inner = format!("<image id='i' width='900' height='900' href='data:image/svg+xml;base64,{}'/>", b64(one.as_bytes()));
            inner += &"<use href='#i'/>".repeat(400);
        }
        let mut s = svg(&inner);
        let at = String::from_utf8_lossy(&s).find("viewBox").unwrap();
        s.splice(at..at, "data-".bytes());
        s
    }));
    // Markup under a raster's name: each was a new picture with nothing counted against the one it is in.
    v.push(("svg_as_png_in_filter", {
        let uses = tower(8, sq, |i| format!("<g id='a{i}'>"), "</g>", |i| format!("<use href='#a{i}'/>"));
        let inner = svg(&format!("{uses}"));
        svg(&format!("<image width='99' height='99' href='data:image/png;base64,{}'/>", b64(&inner)))
    }));
    v.push(("feimage_of_feimages", {
        let t = tower(9, sq, |i| format!("<filter id='f{i}'>"), "<feImage/></filter>", |i| if i == 0 { "<feImage href='#a0'/>".into() } else { format!("<feImage href='#r{i}'/>") });
        let r: String = (1..=9).map(|i| format!("<rect id='r{i}' width='99' height='99' filter='url(#f{i})'/>")).collect();
        svg(&(t + &r))
    }));
    // ---- lines and paths
    v.push(("dashes_that_never_end", svg("<path d='M0 5H9e17' stroke='red' stroke-dasharray='1e-3'/>")));
    v.push(("dash_list_times_subpaths", svg(&format!("<path d='{}' stroke='red' stroke-dashoffset='99999' stroke-dasharray='{}'/>", "M0 0h1".repeat(100_000), "1 ".repeat(100_000)))));
    v.push(("curves_at_full_size", svg(&format!("<path d='M0 0q9e9 9e9 1 1{}' stroke='red' stroke-linejoin='round'/>", "t9 9".repeat(500_000)))));
    v.push(("round_joins", svg(&format!("<path d='M0 0{}' stroke='red' stroke-width='9e6' stroke-linejoin='round'/>", "l1 9 1-9".repeat(400_000)))));
    v.push(("zigzag", format!("<svg xmlns='http://www.w3.org/2000/svg' width='4000' height='4000'><path d='M0 0{}'/></svg>", "l9 4e3-9-4e3".repeat(400_000)).into_bytes()));
    v.push(("path_of_letters", svg(&format!("<path id='p' d='M0 0{}'/>{}", "h1".repeat(300_000), "<use href='#p'/>".repeat(3000)))));
    v.push(("markers_on_each_vertex", svg(&format!("<marker id='m'><rect width='1' height='1'/></marker><path marker-mid='url(#m)' d='M0 0{}'/>", "h.1".repeat(200_000)))));
    // ---- layers
    v.push(("layers_in_layers", {
        let s = format!("{}<rect width='9' height='9'/>{}", "<g opacity='.9'>".repeat(45), "</g>".repeat(45));
        let s = format!("<svg xmlns='http://www.w3.org/2000/svg' width='8000' height='2000'>{s}</svg>");
        s.into_bytes()
    }));
    v.push(("many_layers", format!("<svg xmlns='http://www.w3.org/2000/svg' width='4000' height='4000'>{}</svg>", "<g opacity='.9'><path/></g>".repeat(4000)).into_bytes()));
    v.push(("canvas_of_a_gigabyte", b"<svg xmlns='http://www.w3.org/2000/svg' width='16384' height='16384'/>".to_vec()));
    v.push(("pattern_tiles", svg(&format!("<pattern id='p' width='1' height='1' patternTransform='scale(999)'><rect width='99' height='99'/></pattern>{}", "<rect width='99' height='99' fill='url(#p)'/>".repeat(3000)))));
    // ---- filters
    v.push(("skewed_filter", svg(&filtered("<feOffset/>", "transform='matrix(1 1 1 1.0000001 0 0)'"))));
    v.push(("filter_results", {
        let s = filtered(&(0..3000).map(|i| format!("<feOffset result='r{i}'/>")).collect::<String>(), "");
        format!("<svg xmlns='http://www.w3.org/2000/svg' width='999' height='999'>{s}</svg>").into_bytes()
    }));
    v.push(("morphology", format!("<svg xmlns='http://www.w3.org/2000/svg' width='2000' height='2000'>{}</svg>", filtered(&"<feMorphology radius='1999' operator='dilate'/>".repeat(9), "transform='scale(20)'")).into_bytes()));
    v.push(("turbulence", format!("<svg xmlns='http://www.w3.org/2000/svg' width='3000' height='3000'>{}</svg>", filtered(&"<feTurbulence baseFrequency='.1' numOctaves='99'/>".repeat(9), "transform='scale(31)'")).into_bytes()));
    v.push(("kernel", {
        let k = format!("<feConvolveMatrix order='300' kernelMatrix='{}'/>", "1 ".repeat(90_000));
        format!("<svg xmlns='http://www.w3.org/2000/svg' width='900' height='900'>{}</svg>", filtered(&k, "transform='scale(9)'")).into_bytes()
    }));
    v.push(("stitch", svg(&filtered("<feTurbulence baseFrequency='9e30' numOctaves='32' stitchTiles='stitch'/>", ""))));
    v.push(("offset_past_the_integers", svg(&filtered("<feOffset dx='9e99' dy='-9e99'/><feDisplacementMap in2='SourceGraphic' scale='9e99'/>", ""))));
    v.push(("css_functions", format!("<svg xmlns='http://www.w3.org/2000/svg' width='2000' height='2000'><rect width='9' height='9' filter='{}'/></svg>", "blur(9px) ".repeat(3000)).into_bytes()));
    // ---- the document
    v.push(("selectors", {
        let deep = "<g>".repeat(200) + &"<g/>".repeat(200) + &"</g>".repeat(200);
        svg(&format!("<style>{} {{ fill: red }}</style>{deep}", "nope ".to_string() + &"g ".repeat(12)))
    }));
    v.push(("a_value_for_every_node", svg(&format!("<style>* {{ font-family: {} }}</style>{}", "x".repeat(200_000), "<a/>".repeat(50_000)))));
    v.push(("a_block_for_every_selector", svg(&format!("<style>{}g{{{}}}</style>", "g,".repeat(20_000), "a:b;".repeat(20_000)))));
    v.push(("rules_times_nodes", svg(&format!("<style>{}</style>{}", ".q{r:1}".repeat(60_000), "<a/>".repeat(100_000)))));
    v.push(("attributes", svg(&format!("<g {}/>", (0..250_000).map(|i| format!("a{i}='' ")).collect::<String>()))));
    v.push(("bindings", {
        let ns: String = (0..30_000).map(|i| format!("xmlns:a{i}='u' ")).collect();
        svg(&format!("<g {ns}>{}</g>", "<a/>".repeat(200_000)))
    }));
    v.push(("entities_declared", {
        // Six mebibytes of declarations and nothing else.
        let mut s = String::from("<!DOCTYPE svg [");
        for i in 0..340_000 {
            s += &format!("<!ENTITY {i:x} \"\">");
        }
        s += "]>";
        let mut s = s.into_bytes();
        s.extend(svg("<rect width='9' height='9'/>"));
        s
    }));
    v.push(("one_long_entity", {
        let mut s = format!("<!DOCTYPE svg [<!ENTITY e \"{}\">]>", "a".repeat(6 << 20)).into_bytes();
        s.extend(svg("<rect id='&e;' width='9' height='9'/>"));
        s
    }));
    v.push(("entities_of_entities", {
        let mut s = String::from("<!DOCTYPE svg [<!ENTITY a0 \"<g/>\">");
        for i in 1..8 {
            s += &format!("<!ENTITY a{i} \"{}\">", format!("&a{};", i - 1).repeat(10));
        }
        s += "]>";
        let mut s = s.into_bytes();
        s.extend(svg("&a7;"));
        s
    }));
    v.push(("undrawn_children", svg(&format!("<defs><g id='a' xmlns:x='u'>{}</g></defs>{}", "<x:b/>".repeat(60_000), "<use href='#a'/>".repeat(7_000)))));
    v.push(("undrawn_children_of_a_clip", svg(&format!("<clipPath id='a' xmlns:x='u'>{}</clipPath>{}", "<x:b/>".repeat(60_000), "<rect width='9' height='9' clip-path='url(#a)'/>".repeat(7_000)))));
    v.push(("languages", svg(&format!("<defs><g id='a' systemLanguage='{}'/></defs>{}", "x,".repeat(1_000_000), "<use href='#a'/>".repeat(20_000)))));
    v.push(("a_path_for_every_node", svg(&format!("<style>path{{d:M0 0h9{}}}</style>{}", " ".repeat(1) + &"h1".repeat(500_000), "<path/>".repeat(40_000)))));
    v.push(("references_without_end", {
        let mut s = format!("<!DOCTYPE svg [<!ENTITY e \"{}\">]>", "&#".repeat(2_000_000)).into_bytes();
        s.extend(svg("<rect width='9' height='9'/>"));
        s
    }));
    v.push(("paint_fallbacks", svg(&format!("<rect width='9' height='9' fill='{}red'/>", "url(#n) ".repeat(200_000)))));
    v.push(("gradient_stops", {
        let stops: String = (0..60_000).map(|i| format!("<stop offset='{}'/>", i as f64 / 6e4)).collect();
        format!("<svg xmlns='http://www.w3.org/2000/svg' width='2000' height='2000'><linearGradient id='g'>{stops}</linearGradient><rect width='2000' height='2000' fill='url(#g)'/></svg>").into_bytes()
    }));
    v.push(("transform_digits", svg(&format!("<rect id='r' width='9' height='9' style='transform:translate({})'/>{}", "9e307 ".repeat(200_000), "<use href='#r'/>".repeat(60)))));
    // ---- slices and sums
    v.push(("data_url_cut_in_a_letter", svg("<image href='data\u{e9}\u{e9}\u{e9}' width='9' height='9'/>")));
    v.push(("brackets_the_wrong_way", svg("<rect width='9' height='9' clip-path=')('/>")));
    v.push(("kernel_order_wraps", svg(&filtered("<feConvolveMatrix order='4294967296 4294967296' kernelMatrix=''/>", ""))));
    v.push(("image_point_past_the_integers", svg("<pattern id='p' width='1' height='1' patternTransform='scale(1e-20)'><rect width='9' height='9'/></pattern><rect width='99' height='99' fill='url(#p)'/>")));
    v
}
