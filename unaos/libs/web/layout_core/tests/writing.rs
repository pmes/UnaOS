//! AETHERSTYLE3 (SR103): writing modes. A `vertical-rl` paragraph 100px tall breaks its 8px-a-character words
//! along its 100px inline (vertical) size — two 20px lines, so the box is 40px wide and 100px tall; a
//! `vertical-rl` block container stacks its two paragraphs right to left, each filling its 60px inline size;
//! logical properties map through the element's own writing mode; `to_physical` turns staging pixels
//! clockwise (rl) and flips lines back left to right (lr).
mod common;
use common::*;
use layout_core::writing;

#[test]
fn vertical_lines_boxes_and_logical_mapping() {
    let doc = page(vec![
        el("div", &[("id", "v"), ("style", "writing-mode: vertical-rl; height: 100px; font-size: 16px; line-height: 20px")], vec![text("abc abc abc abc")]),
        el(
            "div",
            &[("id", "vb"), ("style", "writing-mode: vertical-rl; height: 60px; font-size: 16px; line-height: 20px")],
            vec![
                el("p", &[("id", "p1"), ("style", "margin: 0")], vec![text("ab")]),
                el("p", &[("id", "p2"), ("style", "margin: 0")], vec![text("cd")]),
            ],
        ),
        el("div", &[("id", "m"), ("style", "writing-mode: vertical-lr; margin-block-start: 7px; inline-size: 50px; block-size: 30px")], vec![]),
    ]);
    let tree = lay(&doc, 800.0, 600.0);
    let v = doc.by_id("v");
    let (_, _, w, h) = box_of(&tree, &v);
    assert_eq!((w, h), (40.0, 100.0), "block extent across, inline size down");
    let il = &tree.inline[&id_of(&tree, &v)];
    assert_eq!(il.vertical, writing::VERTICAL_RL);
    assert_eq!(il.lines.len(), 2);
    assert_eq!(il.inline_extent, 100.0);

    let (vx, _, vw, vh) = box_of(&tree, &doc.by_id("vb"));
    assert_eq!((vw, vh), (40.0, 60.0), "an orthogonal flow is as wide as its content");
    let (x1, _, w1, h1) = box_of(&tree, &doc.by_id("p1"));
    let (x2, _, w2, h2) = box_of(&tree, &doc.by_id("p2"));
    assert_eq!((w1, h1, w2, h2), (20.0, 60.0, 20.0, 60.0), "each fills the 60px inline size");
    assert_eq!((x1 - vx, x2 - vx), (20.0, 0.0), "vertical-rl: the first block at the right");

    // vertical-lr: margin-block-start is the left margin, inline-size the height, block-size the width
    let m = id_of(&tree, &doc.by_id("m"));
    let ml = tree.taffy.layout(m).unwrap();
    assert_eq!((ml.margin.left, ml.size.width, ml.size.height), (7.0, 30.0, 50.0));

    // staging -> physical: rl turns clockwise; lr flips each line back left to right
    let none = |_: i32| None;
    assert_eq!(writing::to_physical(writing::VERTICAL_RL, 5, 0, 40, 100, &none), (39, 5));
    let lines = |y: i32| if y < 20 { Some((0, 20)) } else { Some((20, 20)) };
    assert_eq!(writing::to_physical(writing::VERTICAL_LR, 5, 0, 40, 100, &lines), (19, 5));
    assert_eq!(writing::to_physical(writing::VERTICAL_LR, 5, 19, 40, 100, &lines), (0, 5));
    assert_eq!(writing::to_physical(writing::SIDEWAYS_LR, 0, 3, 40, 100, &none), (3, 99));
    assert_eq!(writing::logical_sides(writing::VERTICAL_RL, false), ("top", "bottom", "right", "left"));
}

// ---- AETHERCSSOMUNICODEBIDI (LEDGER SR1008): css-writing-modes-4 §2.2 the unicode-bidi arm (named tail block) ----

/// AETHERCSSOMUNICODEBIDI (SR1008): `unicode-bidi` declared in order on one rule, its `PaintStyle::unicode_bidi` code.
fn unicode_bidi_after(decls: &[&str]) -> Option<u8> {
    let cx = layout_core::css::ParseCx::new(600.0, 400.0);
    let mut s = layout_core::css::SpecifiedStyle::<TH>::default();
    for v in decls {
        layout_core::css::apply_declaration("unicode-bidi", v, &mut s, &cx);
    }
    s.paint.unicode_bidi
}

/// AETHERCSSOMUNICODEBIDI (SR1008): the six keywords, ASCII-case-insensitive, and nothing written without a declaration.
#[test]
fn unicode_bidi_keywords() {
    assert_eq!(unicode_bidi_after(&[]), None, "undeclared: the tag road decides");
    for (v, want) in [
        ("normal", 0), ("embed", 1), ("isolate", 2), ("bidi-override", 3), ("isolate-override", 4), ("plaintext", 5),
        ("BIDI-OVERRIDE", 3), ("Isolate-Override", 4), (" plaintext ", 5),
    ] {
        assert_eq!(unicode_bidi_after(&[v]), Some(want), "unicode-bidi: {v:?}");
        assert_eq!(layout_core::css::unicode_bidi_code(v), Some(want), "unicode_bidi_code({v:?})");
    }
}

/// AETHERCSSOMUNICODEBIDI (SR1008): not inherited, so `initial` / `unset` are normal and beat an earlier bidi-override;
/// `revert` and garbage keep the earlier value (SR1189: `inherit` clears it for the explicit-inherit bit).
#[test]
fn unicode_bidi_initial_unset_and_invalid() {
    assert_eq!(unicode_bidi_after(&["bidi-override", "initial"]), Some(0));
    assert_eq!(unicode_bidi_after(&["bidi-override", "UNSET"]), Some(0));
    assert_eq!(unicode_bidi_after(&["isolate", "inherit"]), None); // SR1189: inherit writes its explicit-inherit bit and clears the earlier value (resolved against the parent at tree build)
    assert_eq!(unicode_bidi_after(&["isolate", "revert"]), Some(2));
    assert_eq!(unicode_bidi_after(&["embed", "sideways"]), Some(1));
    assert_eq!(unicode_bidi_after(&["garbage"]), None);
}

/// AETHERCSSOMUNICODEBIDI (SR1008): `merge_paint` carries the field: a later rule's value wins, an undeclared one keeps it.
#[test]
fn unicode_bidi_merges() {
    let cx = layout_core::css::ParseCx::new(600.0, 400.0);
    let mut a = layout_core::css::SpecifiedStyle::<TH>::default();
    layout_core::css::apply_declaration("unicode-bidi", "isolate-override", &mut a, &cx);
    let mut b = layout_core::css::SpecifiedStyle::<TH>::default();
    layout_core::css::apply_declaration("direction", "rtl", &mut b, &cx);
    let mut dst = layout_core::css::SpecifiedStyle::<TH>::default();
    layout_core::css::merge_paint(&mut dst.paint, &a.paint);
    layout_core::css::merge_paint(&mut dst.paint, &b.paint);
    assert_eq!(dst.paint.unicode_bidi, Some(4), "an undeclared later rule keeps it");
    let mut c = layout_core::css::SpecifiedStyle::<TH>::default();
    layout_core::css::apply_declaration("unicode-bidi", "normal", &mut c, &cx);
    layout_core::css::merge_paint(&mut dst.paint, &c.paint);
    assert_eq!(dst.paint.unicode_bidi, Some(0), "a later normal wins");
}

// ---- AETHERLOGICALDIRATTR (LEDGER SR1172): css-logical-1 §2 the inline-axis logical sides against the used direction (named tail block) ----

/// AETHERLOGICALDIRATTR (SR1172): the laid-out (left, right) of `which` (0 padding, 1 margin, 2 border) of `#id`.
fn ldir_sides(tree: &Tree, doc: &N, id: &str, which: u8) -> (f32, f32) {
    let l = tree.taffy.layout(id_of(tree, &doc.by_id(id))).unwrap();
    let r = match which {
        0 => l.padding,
        1 => l.margin,
        _ => l.border,
    };
    (r.left, r.right)
}

/// AETHERLOGICALDIRATTR (SR1172): `<div dir=rtl style="padding-inline-start: 20px; width: 100px">` pads the RIGHT
/// (before SR1172 the left: the parse read only a declared `direction`).
#[test]
fn logical_dir_attr_padding_inline_start() {
    let doc = page(vec![el("div", &[("id", "a"), ("dir", "rtl"), ("style", "padding-inline-start: 20px; width: 100px")], vec![text("x")])]);
    let tree = lay(&doc, 800.0, 600.0);
    assert_eq!(ldir_sides(&tree, &doc, "a", 0), (0.0, 20.0));
    assert_eq!(box_of(&tree, &doc.by_id("a")).2, 120.0);
}

/// AETHERLOGICALDIRATTR (SR1172): an inherited rtl (the `dir` on an ancestor) puts margin-inline-start on the right.
#[test]
fn logical_dir_attr_inherited_margin() {
    let doc = page(vec![el("div", &[("dir", "rtl")], vec![el("div", &[("id", "m"), ("style", "margin-inline-start: 30px")], vec![text("x")])])]);
    let tree = lay(&doc, 800.0, 600.0);
    assert_eq!(ldir_sides(&tree, &doc, "m", 1), (0.0, 30.0));
}

/// AETHERLOGICALDIRATTR (SR1172): `direction: rtl` declared before the logical property on the element: today's road
/// (the right side) unchanged; padding-block-start stays the top in rtl (horizontal-tb).
#[test]
fn logical_dir_attr_declared_direction_and_block_pin() {
    let doc = page(vec![
        el("div", &[("id", "d"), ("style", "direction: rtl; padding-inline-start: 20px; width: 100px")], vec![text("x")]),
        el("div", &[("id", "b"), ("dir", "rtl"), ("style", "padding-block-start: 9px")], vec![text("x")]),
    ]);
    let tree = lay(&doc, 800.0, 600.0);
    assert_eq!(ldir_sides(&tree, &doc, "d", 0), (0.0, 20.0));
    let l = tree.taffy.layout(id_of(&tree, &doc.by_id("b"))).unwrap();
    assert_eq!((l.padding.top, l.padding.left, l.padding.right), (9.0, 0.0, 0.0));
}

/// AETHERLOGICALDIRATTR (SR1172): ltr: a logical side and its physical twin fold the same taffy style and paint, for
/// padding, margin and border (byte-identical to before SR1172).
#[test]
fn logical_dir_attr_ltr_byte_identical() {
    for (logical, physical) in [
        ("padding-inline-start: 20px", "padding-left: 20px"),
        ("margin-inline-end: 7px", "margin-right: 7px"),
        ("border-inline-start: 5px solid red", "border-left: 5px solid red"),
    ] {
        let doc = page(vec![el("div", &[("id", "l"), ("style", logical)], vec![text("x")]), el("div", &[("id", "p"), ("style", physical)], vec![text("x")])]);
        let tree = lay(&doc, 800.0, 600.0);
        let (l, p) = (id_of(&tree, &doc.by_id("l")), id_of(&tree, &doc.by_id("p")));
        assert_eq!(tree.taffy.style(l).unwrap(), tree.taffy.style(p).unwrap(), "{logical}");
        let (lp, pp) = (tree.paint_map.get(&l).unwrap(), tree.paint_map.get(&p).unwrap());
        assert_eq!((lp.border, lp.border_width, lp.border_style), (pp.border, pp.border_width, pp.border_style), "{logical}");
        assert_eq!(tree.taffy.layout(l).unwrap().size, tree.taffy.layout(p).unwrap().size, "{logical}");
    }
}

/// AETHERLOGICALDIRATTR (SR1172): inset-inline-start on an abspos child of an rtl box is the right inset.
#[test]
fn logical_dir_attr_inset_abspos() {
    let doc = page(vec![el(
        "div",
        &[("id", "cb"), ("dir", "rtl"), ("style", "position: relative; width: 200px; height: 100px")],
        vec![el("div", &[("id", "ab"), ("style", "position: absolute; inset-inline-start: 10px; top: 0; width: 50px; height: 20px")], vec![])],
    )]);
    let tree = lay(&doc, 800.0, 600.0);
    assert_eq!(box_of(&tree, &doc.by_id("ab")).0 - box_of(&tree, &doc.by_id("cb")).0, 140.0);
}

/// AETHERLOGICALDIRATTR (SR1172): `border-inline-start: 5px solid red` in rtl is the right border (layout and paint).
#[test]
fn logical_dir_attr_border_inline_start() {
    let doc = page(vec![el("div", &[("id", "b"), ("dir", "rtl"), ("style", "border-inline-start: 5px solid red; width: 100px")], vec![text("x")])]);
    let tree = lay(&doc, 800.0, 600.0);
    assert_eq!(ldir_sides(&tree, &doc, "b", 2), (0.0, 5.0));
    let sides = tree.paint_map.get(&id_of(&tree, &doc.by_id("b"))).unwrap().border.unwrap();
    assert_eq!((sides[1].map(|s| s.0), sides[3]), (Some(5.0), None));
}

/// AETHERLOGICALDIRATTR (SR1172): css-logical-1 §4 — on the same physical side the later of a logical and a physical
/// declaration wins, in one block and across rules.
#[test]
fn logical_dir_attr_cascade_order() {
    let doc = page(vec![el(
        "div",
        &[("dir", "rtl")],
        vec![
            el("div", &[("id", "lp"), ("style", "padding-inline-start: 20px; padding-right: 5px")], vec![text("x")]),
            el("div", &[("id", "pl"), ("style", "padding-right: 5px; padding-inline-start: 20px")], vec![text("x")]),
            el("div", &[("id", "ra"), ("class", "ra")], vec![text("x")]),
            el("div", &[("id", "rb"), ("class", "rb")], vec![text("x")]),
        ],
    )]);
    let sheet = css_core::stylesheet::parse_stylesheet(".ra { padding-inline-start: 20px } .ra { padding-right: 5px } .rb { padding-right: 5px } .rb { padding-inline-start: 20px }");
    let env = css_core::media::Environment::viewport(800.0, 600.0);
    let supports = |_: &css_core::parser::Declaration| true;
    let import = |_: &str| -> Option<&css_core::stylesheet::Stylesheet> { None };
    let cond = css_core::cascade::Conditions { env: &env, supports: &supports, import: &import };
    let mut rules = css_core::cascade::RuleSet::new();
    rules.add_sheet(&sheet, css_core::cascade::Origin::Author, &cond);
    let tree = lay_styled(&doc, &cascade_sheet(&doc, &rules, None, 800.0, 600.0), 800.0, 600.0);
    assert_eq!(ldir_sides(&tree, &doc, "lp", 0), (0.0, 5.0), "logical then physical: the physical wins");
    assert_eq!(ldir_sides(&tree, &doc, "pl", 0), (0.0, 20.0), "physical then logical: the logical wins");
    assert_eq!(ldir_sides(&tree, &doc, "ra", 0), (0.0, 5.0));
    assert_eq!(ldir_sides(&tree, &doc, "rb", 0), (0.0, 20.0));
}

/// AETHERLOGICALDIRATTR (SR1172): the resolver is idempotent: font_rel holds the physical rtl name after the first
/// prepass, and a second one (the in-place remeasure) writes nothing; the twin with `dir=ltr` keeps the left side.
#[test]
fn logical_dir_attr_idempotent_and_flip() {
    let doc = page(vec![
        el("div", &[("id", "r"), ("dir", "rtl"), ("style", "padding-inline-start: 1em; font-size: 10px")], vec![text("x")]),
        el("div", &[("id", "l"), ("dir", "ltr"), ("style", "padding-inline-start: 1em; font-size: 10px")], vec![text("x")]),
    ]);
    let mut tree = lay(&doc, 800.0, 600.0);
    let r = id_of(&tree, &doc.by_id("r"));
    assert_eq!(ldir_sides(&tree, &doc, "r", 0), (0.0, 10.0), "rtl, re-resolved at the element's own font");
    assert_eq!(ldir_sides(&tree, &doc, "l", 0), (10.0, 0.0), "ltr keeps the left");
    let fr = tree.paint_map.get(&r).unwrap().font_rel.clone();
    assert!(fr.as_ref().unwrap().iter().any(|(p, v)| p == "padding-right" && v == "1em") && !fr.as_ref().unwrap().iter().any(|(p, _)| p == "padding-inline-start"), "{fr:?}");
    let st = tree.taffy.style(r).unwrap().clone();
    layout_core::remeasure(&mut tree, &F);
    assert_eq!(tree.paint_map.get(&r).unwrap().font_rel, fr);
    assert_eq!(tree.taffy.style(r).unwrap(), &st);
    assert_eq!(ldir_sides(&tree, &doc, "r", 0), (0.0, 10.0));
}
