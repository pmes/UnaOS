//! Aether's CSS: the cascade (css_core end to end) and the computed-value report. LAYOUTCORE (SR76,
//! AETHERMETAL M2): the taffy-style half — `SpecifiedStyle`, `apply_declaration`, the value parsers, the
//! paint merge — moved into `layout_core::css` (unaos/libs/web/layout_core), the ONE copy both rings parse
//! declarations with; the names below are that core under the host's hooks (`layout::AetherHost`) and the
//! host's parse context (the cascade's viewport, the initial 16px font basis).

use crate::layout::{AetherHost, LayoutTree};

pub(crate) mod anim; pub(crate) mod typed;
use taffy::prelude::*;
use taffy::style::{FlexDirection, LengthPercentage, LengthPercentageAuto};

pub(crate) use layout_core::css::{split_top_level, Content, ContentItem, ParseCx, Quotes};
#[allow(unused_imports)] // engine_tests
pub(crate) use layout_core::css::extract_css_url;
pub use layout_core::css::{is_neutral_keyword, parse_font_stretch, parse_font_weight};

/// The declarations a rule specified, folded for this host (`layout_core::css::SpecifiedStyle`).
pub(crate) type SpecifiedStyle = layout_core::css::SpecifiedStyle<AetherHost>;

/// The context the host parses declarations in: the viewport [`set_viewport`] recorded, the initial font
/// basis (em 16, rem 16, ex 8, ch 8) — `layout_core::remeasure` re-applies font-relative lengths itself.
pub(crate) fn parse_cx() -> ParseCx {
    ParseCx { viewport: VIEWPORT.with(|v| v.get()), ..ParseCx::default() }
}

/// One declaration, shared by the stylesheet cascade and inline styles (`layout_core::css::apply_declaration`).
pub(crate) fn apply_declaration(prop: &str, value: &str, style: &mut SpecifiedStyle) {
    layout_core::css::apply_declaration(prop, value, style, &parse_cx());
}

/// Truncates a value for a stable, bounded ledger key.
fn clip(v: &str) -> &str {
    layout_core::css::clip(v)
}

/// Parses a font-size string at the 16px UA base (`layout_core::css::parse_font_size`).
pub fn parse_font_size(value: &str) -> Option<f32> {
    layout_core::css::parse_font_size(value, &parse_cx())
}

/// Parses a length into pixels (`layout_core::css::parse_px`).
pub fn parse_px(value: &str) -> Option<f32> {
    layout_core::css::parse_px(value, &parse_cx())
}

/// Evaluates a CSS math expression into pixels (`layout_core::css::eval_length`).
pub fn eval_length(value: &str, reference: Option<f32>) -> Option<f32> {
    layout_core::css::eval_length(value, reference, &parse_cx())
}

/// The `flex` shorthand → (grow, shrink, basis) (`layout_core::css::parse_flex_shorthand`).
#[allow(dead_code)] // engine_tests
pub(crate) fn parse_flex_shorthand(value: &str) -> Option<(f32, f32, Dimension)> {
    layout_core::css::parse_flex_shorthand(value, &parse_cx())
}

/// Parses a CSS color from a string (`layout_core::css::parse_color_str`).
pub fn parse_color_str(value: &str) -> Option<(u8, u8, u8)> {
    layout_core::css::parse_color_str::<AetherHost>(value)
}

/// The document element's computed custom property `name`, for the layout builder's `style=""` pass
/// (`layout::AetherHost::custom_prop`).
pub(crate) fn custom_prop(name: &str) -> Option<String> {
    CUSTOM_PROPS.with(|m| m.borrow().get(name).cloned())
}

thread_local! {
    /// The document element's computed custom properties (css_core, set by
    /// `apply_stylesheets`), for the one path outside the cascade: the
    /// layout builder's build-time inline-style pass. The cascade itself
    /// substitutes `var()` per element against that element's own computed
    /// custom properties.
    static CUSTOM_PROPS: std::cell::RefCell<std::collections::HashMap<String, String>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}


// ---------------------------------------------------------------------
// The cascade (AETHERSTYLE, SR54): UnaOS's own css_core end to end.
//
// Parsing (CSS Syntax 3 + CSS Nesting), selector matching (Selectors 4 over html_core's arena through
// `dom::El`), `@media` (MQ4 against Aether's viewport), `@supports` (against `property_supported`),
// `@layer`, the cascade sort (origin, importance, style attribute, layers, specificity, order), the rule
// hash and per-element custom properties with `var()` substitution are css_core's. What stays Aether's is
// the computed-value step: every declaration that wins its place in the cascade order is handed, as CSS
// text, to `apply_declaration`, which folds it into the `SpecifiedStyle` that layout and paint consume.
// ---------------------------------------------------------------------

thread_local! {
    /// (style, re-layout) wall time of the last `apply_stylesheets`.
    static STYLE_TIMING: std::cell::Cell<(std::time::Duration, std::time::Duration)> =
        const { std::cell::Cell::new((std::time::Duration::ZERO, std::time::Duration::ZERO)) };
}

/// Wall time of the last `apply_stylesheets` call: (the cascade up to the folded box styles, the
/// re-layout that follows). Read by `tests/style_time.rs`.
pub fn last_style_timing() -> (std::time::Duration, std::time::Duration) {
    STYLE_TIMING.with(|t| t.get())
}

thread_local! {
    /// How focus last moved: `true` after a pointer interaction (a click that focused), `false` after
    /// the keyboard or script. The `:focus-visible` heuristic (`dom::select`) reads it (AETHERGEN, SR71).
    static POINTER_FOCUS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Records the modality of the interaction that moved focus (Selectors 4 §9.4 `:focus-visible`):
/// `true` for a mouse/touch focus, `false` for keyboard navigation. The engine calls this where it
/// moves focus; script focus leaves the last modality in place, as the HTML heuristic does.
pub fn note_focus_modality(pointer: bool) {
    POINTER_FOCUS.with(|p| p.set(pointer));
}

/// The modality [`note_focus_modality`] last recorded.
pub(crate) fn pointer_focus() -> bool {
    POINTER_FOCUS.with(|p| p.get())
}

/// What `@media` is evaluated against: Aether's viewport, a light colour scheme, no reduced motion, a
/// fine pointer that can hover, `screen`, scripting enabled (css_core's desktop defaults).
pub(crate) fn media_environment(vw: f32, vh: f32) -> css_core::media::Environment {
    css_core::media::Environment::viewport(vw.max(1.0) as f64, vh.max(1.0) as f64)
}

/// Ledgers what a sheet asks for that Aether does not do with it: rules that style a pseudo-element
/// Aether generates no box for (`pseudo-element-rule:<name>`; `::before`/`::after`/`::marker` are
/// generated since AETHERGEN, SR71) and at-rules css_core parses into data Aether does not consume.
fn ledger_rules(rules: &[css_core::stylesheet::CssRule]) {
    use css_core::selectors::PseudoElement as PE;
    use css_core::stylesheet::CssRule;
    for r in rules {
        match r {
            CssRule::Style(s) => {
                let mut seen: Vec<&str> = Vec::new();
                for sel in &s.selectors.0 {
                    let name = match &sel.pseudo_element {
                        None | Some(PE::Before | PE::After | PE::Marker) => continue,
                        Some(PE::FirstLine) => continue, // AETHERTEXTINDENTFIRSTLINE (SR1282): ::first-line is styled (its colour, PseudoStyles slot 5)
                        Some(PE::FirstLetter) => "first-letter",
                        Some(PE::Placeholder) => continue, // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): styled (the pseudo store slot 3, painted by render::placeholder_ink)
                        Some(PE::Selection) => continue, // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): styled (the pseudo store slot 4, painted by render::selection_ink)
                        // AETHERTOP (SR146): `::backdrop` is painted (`top_layer_backdrops`).
                        Some(PE::Backdrop) => continue,
                        Some(PE::FileSelectorButton) => "file-selector-button",
                        Some(PE::Slotted(_)) => "slotted",
                        Some(PE::Part(_)) => "part",
                        Some(PE::Highlight(_)) => "highlight",
                    };
                    if !seen.contains(&name) {
                        seen.push(name);
                        crate::ledger::record_css(&format!("pseudo-element-rule:{name}"));
                    }
                }
                ledger_rules(&s.children);
            }
            CssRule::Media(_, inner) | CssRule::Supports(_, inner) | CssRule::LayerBlock(_, inner) => ledger_rules(inner),
            CssRule::LayerStatement(_) => {}
            CssRule::Import(_) => {} // AETHERSTYLESHEETIMPORT (SR1244): applied through css_core's resolver (`import_sheets`); a failed fetch ledgers `stylesheet-fetch-failed:`, a cycle / too deep a chain `stylesheet-import-cycle:` / `stylesheet-import-depth:`
            CssRule::FontFace(_) => {}
            CssRule::Keyframes(_) => {} // AETHERSTYLE3 (SR103): run by `anim`
            CssRule::Container(_, inner) => ledger_rules(inner),
            CssRule::Other(a) => crate::ledger::record_css(&format!("at-rule:@{}", a.name.to_ascii_lowercase())),
        }
    }
}

/// A declaration's value as CSS text for the computed-value step.
fn value_text(v: &[css_core::CV]) -> String {
    css_core::serialize::to_css(css_core::parser::trim_ws(v))
}

pub fn apply_css(layout_tree: &mut LayoutTree, css: &str) {
    apply_stylesheets(layout_tree, std::slice::from_ref(&css.to_string()));
}

/// The cascaded style of every element of the document: for each element with a box, the
/// `SpecifiedStyle` its winning declarations fold into (`None` when no declaration applies).
///
/// Per element: css_core's `cascade` (rule-hash candidates, matching, the full Cascade 5 sort, the style
/// attribute) → its custom properties computed against the parent's (`compute_custom_properties`:
/// inheritance, cycles, guaranteed-invalid) → every other declaration, in cascade order, `var()`
/// substituted (`substitute_vars`; a failed substitution is invalid at computed-value time and dropped)
/// and handed to `apply_declaration`. Elements whose winning declarations are the same list (and use no
/// `var()`) share one folded style — the common case of every `<p>` or every `.reference` on a page.
fn cascade_document(
    doc: &html_core::Document,
    rules: &css_core::cascade::RuleSet<'_>,
    pseudo_rules: &[css_core::cascade::RuleSet<'_>; 6], // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): + ::placeholder, ::selection; AETHERTEXTINDENTFIRSTLINE (SR1282): + ::first-line
    boxed: &std::collections::HashSet<html_core::NodeId>,
    containers: Option<&ContainerSizes>,
    scope: Option<&Scope<'_>>,
    record: bool,
    scopes: &[ShadowScope<'_>], // AETHERSHADOWRENDER (SR1262): each shadow tree's rule sets (tail block)
) -> (
    std::collections::HashMap<html_core::NodeId, std::rc::Rc<SpecifiedStyle>>,
    std::collections::BTreeMap<String, Vec<css_core::CV>>,
    std::collections::HashMap<html_core::NodeId, PseudoStyles>,
    Option<std::collections::HashMap<html_core::NodeId, CachedEl>>,
) {
    use css_core::values::{compute_custom_properties, contains_var, substitute_vars};
    use std::collections::{BTreeMap, HashMap};
    use std::rc::Rc;
    type Customs = Rc<BTreeMap<String, Vec<css_core::CV>>>;
    let empty: Customs = Rc::new(BTreeMap::new());
    let mut customs: HashMap<html_core::NodeId, Customs> = HashMap::new();
    // each element's children's ancestor Bloom filter (css_core's quick reject)
    let mut child_filter: HashMap<html_core::NodeId, css_core::cascade::AncestorFilter> = HashMap::new();
    let mut shared: HashMap<Vec<usize>, Rc<SpecifiedStyle>> = HashMap::new();
    let mut out = HashMap::new();
    let mut pseudo_out: HashMap<html_core::NodeId, PseudoStyles> = HashMap::new();
    let mut pshared: HashMap<(usize, Vec<usize>), Rc<SpecifiedStyle>> = HashMap::new();
    let pseudo_kinds = [
        css_core::selectors::PseudoElement::Marker,
        css_core::selectors::PseudoElement::Before,
        css_core::selectors::PseudoElement::After, css_core::selectors::PseudoElement::Placeholder, css_core::selectors::PseudoElement::Selection, css_core::selectors::PseudoElement::FirstLine, // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269); AETHERTEXTINDENTFIRSTLINE (SR1282): slot 5
    ];
    let mut root_customs = BTreeMap::new();
    // AETHERSTYLE3C (SR122): each element's resolved declarations (name, value text), kept only when a
    // container rule's `style()` names a standard property.
    let want_decls = rules.entries.iter().any(|e| e.container.iter().any(|c| c.queries_standard_style()));
    let mut resolved: HashMap<html_core::NodeId, Vec<(String, String)>> = HashMap::new();
    // AETHERPAINTPERF (SR130): each element's cascade as the next scoped restyle reuses it; the elements under a
    // dirty root (preorder: a parent is decided before its children); the re-cascaded elements whose custom
    // properties moved (their children re-cascade too: `var()` reads them); how many elements were cascaded.
    let mut new_cache: Option<HashMap<html_core::NodeId, CachedEl>> = record.then(HashMap::new);
    let mut dirty_sub: std::collections::HashSet<html_core::NodeId> = std::collections::HashSet::new();
    let mut moved_customs: std::collections::HashSet<html_core::NodeId> = std::collections::HashSet::new();
    let mut n_cascaded: u64 = 0;
    for id in style_walk(doc) { // AETHERSHADOWRENDER (SR1262): shadow-including order when the document has shadow trees
        let Some(el) = doc.element(id) else { continue };
        let me_el = crate::dom::El::new(doc, id);
        let filter = doc.parent_element(id).and_then(|p| child_filter.get(&p)).copied().unwrap_or_default();
        if let Some(sc) = scope {
            let parent_el = doc.parent_element(id);
            let under = sc.subtree.contains(&id) || parent_el.is_some_and(|p| dirty_sub.contains(&p));
            if under {
                dirty_sub.insert(id);
            }
            let forced = parent_el.is_some_and(|p| moved_customs.contains(&p));
            let hit = (!under && !forced && !sc.self_only.contains(&id))
                .then(|| sc.cache.get(&id))
                .flatten()
                .filter(|c| c.boxed == boxed.contains(&id));
            if let Some(c) = hit {
                // No dirty root reaches it: its matches, its own declarations and its parent's custom properties
                // are what they were, so its last cascade is its cascade now.
                child_filter.insert(id, filter.with_element(&me_el));
                if doc.parent(id) == Some(html_core::Document::ROOT) {
                    root_customs = (*c.customs).clone();
                }
                if let Some(st) = &c.style {
                    out.insert(id, st.clone());
                }
                if let Some(ps) = &c.pseudo {
                    pseudo_out.insert(id, ps.clone());
                }
                customs.insert(id, c.customs.clone());
                if let Some(nc) = new_cache.as_mut() {
                    nc.insert(id, c.clone());
                }
                continue;
            }
        }
        n_cascaded += 1;
        let inline = el.attr("style").filter(|t| crate::security::csp::allow_style_attr(t)).map(css_core::stylesheet::parse_style_attribute).unwrap_or_default();
        // AETHERSTYLE3 (SR103): `@container` rules ask the element's query container (the nearest ancestor
        // container whose name matches, css-contain-3 §3.1) as the first layout sized it.
        // AETHERSTYLE3B (SR115): every element is a style container — a rule with only `style()` queries asks the
        // nearest (named) ancestor's computed custom properties, in the first round already; a rule with size
        // features needs a size container.
        // AETHERSTYLE3C (SR122): a rule with `scroll-state()` asks the nearest (named) scroll-state container; a
        // standard property in `style()` reads the container's resolved declaration (an inherited one from the
        // nearest ancestor that declares it).
        let query = |c: &css_core::container::ContainerRule| -> bool {
            let needs_size = c.needs_size();
            let needs_scroll = c.needs_scroll_state();
            let mut cur = doc.parent_element(id);
            while let Some(a) = cur {
                let sized = containers.and_then(|s| s.get(&a));
                let names = match sized {
                    Some(q) => q.names.clone(),
                    None => out.get(&a).and_then(|s: &std::rc::Rc<SpecifiedStyle>| s.paint.container_name.clone()).unwrap_or_default(),
                };
                let size_ok = !needs_size || sized.is_some_and(|q| q.size.width.is_some() || q.size.height.is_some());
                let scroll_ok = !needs_scroll || sized.is_some_and(|q| q.scroll.is_some());
                if size_ok && scroll_ok && c.names(&names) {
                    let props = customs.get(&a);
                    let lookup = |n: &str| -> Option<String> {
                        if n.starts_with("--") {
                            return props.and_then(|m| m.get(n)).map(|v| css_core::serialize::to_css(css_core::parser::trim_ws(v)));
                        }
                        let mut k = Some(a);
                        while let Some(e) = k {
                            if let Some(v) = resolved.get(&e).and_then(|d| d.iter().rev().find(|(p, _)| p == n)) {
                                return Some(v.1.clone());
                            }
                            if !css_core::container::inherited_property(n) {
                                return None;
                            }
                            k = doc.parent_element(e);
                        }
                        None
                    };
                    let size = sized.map(|q| &q.size).filter(|q| q.width.is_some() || q.height.is_some());
                    return c.evaluate_full(size, &lookup, sized.and_then(|q| q.scroll.as_ref())) == css_core::media::Tri::True;
                }
                cur = doc.parent_element(a);
            }
            false
        };
        let (applied, in_shadow) = scoped_cascade(scopes, doc, id, rules, &me_el, &inline, &filter, &query); // AETHERSHADOWRENDER (SR1262): a shadow element matches its tree's rules only; :host / ::slotted as the inner context
        let mut own_resolved: Option<Vec<(String, String)>> = want_decls
            .then(|| {
                applied
                    .iter()
                    .filter(|a| !a.declaration.name.starts_with("--"))
                    .map(|a| (a.declaration.name.to_ascii_lowercase(), css_core::serialize::to_css(css_core::parser::trim_ws(&a.declaration.value))))
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty());
        child_filter.insert(id, filter.with_element(&me_el));
        // custom properties: inherited from the parent element, overridden by this element's own
        let parent = style_parent(doc, id).and_then(|p| customs.get(&p)).cloned().unwrap_or_else(|| empty.clone()); // AETHERSHADOWRENDER (SR1262): the flat-tree parent
        let own: Vec<(String, Vec<css_core::CV>)> = applied
            .iter()
            .filter(|a| a.declaration.name.starts_with("--"))
            .map(|a| (a.declaration.name.clone(), a.declaration.value.clone()))
            .collect();
        let mine = if own.is_empty() { parent } else { Rc::new(compute_custom_properties(&own, &parent)) };
        if doc.parent(id) == Some(html_core::Document::ROOT) {
            root_customs = (*mine).clone();
        }
        if let Some(sc) = scope {
            let same = sc.cache.get(&id).is_some_and(|c| Rc::ptr_eq(&c.customs, &mine) || *c.customs == *mine);
            if !same {
                moved_customs.insert(id);
            }
        }
        if !boxed.contains(&id) {
            if let Some(r) = own_resolved.take() {
                resolved.insert(id, r);
            }
            if let Some(nc) = new_cache.as_mut() {
                nc.insert(id, CachedEl { boxed: false, style: None, pseudo: None, customs: mine.clone() });
            }
            customs.insert(id, mine);
            continue;
        }
        // AETHERGEN (SR71): the ::marker / ::before / ::after of this element, cascaded on their own
        // (css_core matches a pseudo-element selector against its originating element). A
        // pseudo-element's custom properties inherit from the originating element's.
        let mut ps: PseudoStyles = Default::default();
        for (k, prs) in pseudo_rules.iter().enumerate() {
            if prs.entries.is_empty() || in_shadow { // AETHERSHADOWRENDER (SR1262): the document's pseudo-element rules do not reach a shadow tree
                continue;
            }
            let applied = css_core::cascade::cascade_contained(prs, &me_el, &[], Some(&pseudo_kinds[k]), Some(&filter), Some(&query));
            if applied.is_empty() {
                continue;
            }
            // Shared like element styles: the same winning declarations, no var(), one folded style
            // (`*::before, *::after { box-sizing: border-box }` matches every element of a page).
            let pkey: Vec<usize> = applied.iter().map(|a| a.declaration as *const _ as usize).collect();
            let pshareable = !applied.iter().any(|a| a.declaration.name.starts_with("--") || contains_var(&a.declaration.value));
            if pshareable {
                if let Some(st) = pshared.get(&(k, pkey.clone())) {
                    ps[k] = Some(st.clone());
                    continue;
                }
            }
            let own: Vec<(String, Vec<css_core::CV>)> = applied
                .iter()
                .filter(|a| a.declaration.name.starts_with("--"))
                .map(|a| (a.declaration.name.clone(), a.declaration.value.clone()))
                .collect();
            let pc = if own.is_empty() { mine.clone() } else { Rc::new(compute_custom_properties(&own, &mine)) };
            let mut s = SpecifiedStyle::default();
            for a in applied.iter().filter(|a| !a.declaration.name.starts_with("--")) {
                let d = a.declaration;
                let name = d.name.to_ascii_lowercase();
                if contains_var(&d.value) {
                    match substitute_vars(&d.value, &|n| pc.get(n).cloned()) {
                        Ok(v) => apply_declaration(&name, &value_text(&v), &mut s),
                        Err(()) => crate::ledger::record_css(&format!("var-unresolved:{}", clip(&name))),
                    }
                } else {
                    apply_declaration(&name, &value_text(&d.value), &mut s);
                }
            }
            let s = Rc::new(s);
            if pshareable {
                pshared.insert((k, pkey), s.clone());
            }
            ps[k] = Some(s);
        }
        if ps.iter().any(Option::is_some) {
            pseudo_out.insert(id, ps);
        }
        let decls: Vec<&css_core::parser::Declaration> =
            applied.iter().map(|a| a.declaration).filter(|d| !d.name.starts_with("--")).collect();
        if decls.is_empty() {
            if let Some(r) = own_resolved.take() {
                resolved.insert(id, r);
            }
            if let Some(nc) = new_cache.as_mut() {
                nc.insert(id, CachedEl { boxed: true, style: None, pseudo: pseudo_out.get(&id).cloned(), customs: mine.clone() });
            }
            customs.insert(id, mine);
            continue;
        }
        let uses_var = decls.iter().any(|d| contains_var(&d.value));
        // The share key is the winning declarations' addresses in the rule set. A style attribute's
        // declarations live in `inline`, which is freed at the end of this iteration, so the next
        // element's attribute can reuse the same addresses: an element with a style attribute never
        // shares (the AETHERFONT join found two inline-styled siblings folded into one style).
        let shareable = !uses_var && inline.is_empty();
        let key: Vec<usize> = decls.iter().map(|d| *d as *const _ as usize).collect();
        let style = match shareable.then(|| shared.get(&key)).flatten() {
            Some(s) => s.clone(),
            None => {
                let mut s = SpecifiedStyle::default();
                for d in &decls {
                    let name = d.name.to_ascii_lowercase();
                    if contains_var(&d.value) {
                        match substitute_vars(&d.value, &|n| mine.get(n).cloned()) {
                            Ok(v) => apply_declaration(&name, &value_text(&v), &mut s),
                            Err(()) => crate::ledger::record_css(&format!("var-unresolved:{}", clip(&name))),
                        }
                    } else {
                        apply_declaration(&name, &value_text(&d.value), &mut s);
                    }
                }
                let s = Rc::new(s);
                if shareable {
                    shared.insert(key, s.clone());
                }
                s
            }
        };
        if let Some(nc) = new_cache.as_mut() {
            nc.insert(id, CachedEl { boxed: true, style: Some(style.clone()), pseudo: pseudo_out.get(&id).cloned(), customs: mine.clone() });
        }
        out.insert(id, style);
        if let Some(r) = own_resolved.take() {
            resolved.insert(id, r);
        }
        customs.insert(id, mine);
    }
    crate::perf::add_cascaded(n_cascaded);
    (out, root_customs, pseudo_out, new_cache)
}

/// The cascaded styles of an element's ::marker, ::before and ::after (in that order; `None` = no
/// rule styles it).
pub(crate) type PseudoStyles = [Option<std::rc::Rc<SpecifiedStyle>>; 6]; // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): [3] ::placeholder, [4] ::selection; AETHERTEXTINDENTFIRSTLINE (SR1282): [5] ::first-line

/// AETHERSTYLE3 (SR103): each query container's names and content-box size, by element, from a first layout.
pub(crate) struct QueryContainer {
    pub names: Vec<String>,
    /// Width / height None on both axes: not a size container.
    pub size: css_core::container::ContainerSize,
    /// AETHERSTYLE3C (SR122): a `container-type: scroll-state` container's state as this layout left it.
    pub scroll: Option<css_core::container::ScrollState>,
}

thread_local! {
    /// AETHERSTYLE3C (SR122): the page's viewport scroll, which `scroll-state(stuck)` measures sticky boxes
    /// against (set by the engine when it scrolls, `set_page_scroll`).
    static PAGE_SCROLL: std::cell::RefCell<Vec<(usize, (f32, f32))>> = const { std::cell::RefCell::new(Vec::new()) }; // AETHERPAGESCROLLPERDOCUMENT (SR1190): by document
}

/// AETHERSTYLE3C (SR122): the engine's viewport scroll offset, for `scroll-state(stuck)` queries.
pub fn set_page_scroll(doc: Option<&crate::dom::NodeRef>, x: f64, y: f64) { // AETHERPAGESCROLLPERDOCUMENT (SR1190): the engine's document
    let Some(d) = doc.and_then(crate::layout::doc_key) else { return }; PAGE_SCROLL.with(|p| { let mut p = p.borrow_mut(); p.retain(|e| e.0 != d); p.push((d, (x as f32, y as f32))) });
}
pub(crate) type ContainerSizes = std::collections::HashMap<html_core::NodeId, QueryContainer>;

/// The query containers of a laid-out tree: every element whose `container-type` is `size` (both axes) or
/// `inline-size` (the inline axis), at its content-box size.
fn container_sizes(tree: &LayoutTree) -> ContainerSizes {
    let mut out = ContainerSizes::new();
    for (tid, n) in &tree.node_map {
        let Some(p) = tree.paint_map.get(tid) else { continue };
        let ty = p.container_type.unwrap_or(0);
        let scrolls = p.container_scroll == Some(true);
        if (ty == 0 && !scrolls) || !n.is_element() {
            continue;
        }
        let Ok(l) = tree.taffy.layout(*tid) else { continue };
        let w = (l.size.width - l.padding.left - l.padding.right - l.border.left - l.border.right).max(0.0) as f64;
        let h = (l.size.height - l.padding.top - l.padding.bottom - l.border.top - l.border.bottom).max(0.0) as f64;
        let vertical = layout_core::writing::is_vertical(p.writing_mode.unwrap_or(0));
        let (iw, ih) = match (ty, vertical) {
            (0, _) => (None, None),
            (1, _) => (Some(w), Some(h)),
            (_, false) => (Some(w), None),
            (_, true) => (None, Some(h)),
        };
        let scroll = scrolls.then(|| layout_core::scroll::scroll_state(tree, *tid, page_scroll_of(tree), tree.viewport));
        let fs = p.used_font_size.unwrap_or(16.0) as f64;
        out.insert(
            n.id(),
            QueryContainer {
                names: p.container_name.clone().unwrap_or_default(),
                size: css_core::container::ContainerSize { width: iw, height: ih, vertical, font_size: fs },
                scroll,
            },
        );
    }
    out
}

/// Applies a set of stylesheets (document order, author origin) as ONE cascade through css_core, with
/// each element's `style` attribute at its CSS priority (above normal rules, below `!important` ones;
/// an `!important` style attribute beats every author rule). AETHERSTYLE3 (SR103): when the sheets hold
/// `@container` rules, the first cascade + layout sizes the query containers and the tree is rebuilt and
/// cascaded again with those sizes (css-contain-3 §4: container rules apply against the containers' laid-out
/// size; one round, so a rule that resizes its own container does not loop).
pub fn apply_stylesheets(layout_tree: &mut LayoutTree, sheets: &[String]) {
    apply_stylesheets_inner(layout_tree, sheets, None);
}

/// AETHERAPIS (SR145): the user-agent style sheet rules the top layer needs (HTML §15.5.x "the dialog element": a
/// dialog without an `open` attribute is `display: none`). Owed beside it, once css_core parses the pseudo-classes
/// (docs/dev/evidence/aetherwpt/WPT.md §AETHERAPIS): `[popover]:not(:popover-open) { display: none }`,
/// `dialog:modal` and `::backdrop`.
/// AETHERTOP (SR146): HTML §15.5.x "the top layer" / §15.3.x rendering rules for the dialog element and popovers,
/// Fullscreen §7's UA rules, and the `::backdrop` boxes (CSS Position 4 §top-layer): a hidden popover has no box; a
/// showing one and a modal dialog are fixed boxes of the viewport — AETHERFIT (SR189): the spec's `inset: 0;
/// margin: auto; width: fit-content; height: fit-content`, CENTRED (layout_core's `fit-content` keyword and its
/// fixed-box pass, which gives a fixed box the viewport as its containing block); the fullscreen element fills the
/// viewport; a modal dialog's backdrop is the spec's translucent black, a popover's transparent. `render` paints each
/// top-layer element after its backdrop (`top_layer_paint`).
/// AETHERFIT2 (SR191): HTML §15.3.x's `dialog` rule, its layout half — `position: absolute; inset-inline-start: 0;
/// inset-inline-end: 0; width: fit-content; height: fit-content; margin: auto` (an open non-modal dialog is out of
/// flow, centred in the inline axis; `inset-inline` is written as `left` / `right`, horizontal-tb, since layout_core
/// has no logical insets; the paint half — `border: solid; padding: 1em; background-color: Canvas; color:
/// CanvasText` — is owed). `dialog:modal`'s `max-width` / `max-height` are the spec's `calc(100% - 6px - 2em)`
/// written as `calc(100vw - 6px - 2em)` / `calc(100vh - 6px - 2em)`: that is right ONLY because a top-layer box's
/// containing block is the viewport (its `position: fixed`), so its 100% IS 100vw / 100vh — layout_core keeps no
/// block-axis %-calc expression (`pct_math` is the width family, resolved against the DOM parent), so the % text
/// would not resolve against the viewport. A later logical-inset or containing-block arc that changes either
/// premise rewrites these two values.
const UA_SHEET: &str = "\
dialog:not([open]) { display: none; }\
dialog { position: absolute; left: 0; right: 0; width: fit-content; height: fit-content; margin: auto; }\
[popover]:not(:popover-open):not(dialog[open]) { display: none; }\
dialog:popover-open { display: block; }\
[popover] { position: fixed; inset: 0; width: fit-content; height: fit-content; margin: auto; border: solid; padding: 0.25em; overflow: auto; color: canvastext; background-color: canvas; }\
dialog:modal { position: fixed; overflow: auto; inset: 0; width: fit-content; height: fit-content; margin: auto; max-width: calc(100vw - 6px - 2em); max-height: calc(100vh - 6px - 2em); }\
:not(:root):fullscreen { position: fixed; inset: 0; margin: 0; box-sizing: border-box; min-width: 0; max-width: none; min-height: 0; max-height: none; width: 100%; height: 100%; transform: none; }\
::backdrop { position: fixed; inset: 0; }\
dialog:modal::backdrop { background-color: rgba(0, 0, 0, 0.1); }\
";

thread_local! {
    /// AETHERTOP (SR146): the top layer as the last cascade of the page's document saw it — each element (DOM node)
    /// with its `::backdrop`'s background colour and alpha (None: no backdrop paints — `transparent`, or no rule).
    static TOP_LAYER_PAINT: std::cell::RefCell<Vec<(usize, Vec<(html_core::NodeId, Option<((u8, u8, u8), f32)>)>)>> = const { std::cell::RefCell::new(Vec::new()) }; // AETHERTOPLAYERCSSOMPERDOCUMENT (SR1233): by document
}

/// The top layer to paint above the document, in order, each with its `::backdrop` colour (see `TOP_LAYER_PAINT`).
pub(crate) fn top_layer_paint(tree: &LayoutTree) -> Vec<(html_core::NodeId, Option<((u8, u8, u8), f32)>)> { // AETHERTOPLAYERCSSOMPERDOCUMENT (SR1233): the painted tree's document
    let d = tree.node_map.values().next().and_then(crate::layout::doc_key); TOP_LAYER_PAINT.with(|t| t.borrow().iter().find(|e| Some(e.0) == d).map(|e| e.1.clone()).unwrap_or_default()) // AETHERTOPLAYERCSSOMPERDOCUMENT (SR1233): that document's list only
}

/// The `::backdrop` of each top-layer element: its `background-color` (or a `background` that is one colour) from
/// the winning `::backdrop` rule (Cascade 5 order: importance, origin, specificity, appearance — `@media` and
/// `@container` conditions of the rule's ancestors are not evaluated here, the dated gap), the UA sheet's included.
fn top_layer_backdrops(doc: &html_core::Document, rules: &css_core::cascade::RuleSet<'_>) -> Vec<(html_core::NodeId, Option<((u8, u8, u8), f32)>)> {
    use css_core::matching::{matches_for_pseudo, MatchContext};
    use css_core::selectors::PseudoElement as PE;
    let top = crate::js::toplayer::top_layer();
    let mut out = Vec::with_capacity(top.len());
    for (id, _) in top {
        let id = html_core::NodeId(id);
        if doc.element(id).is_none() {
            continue;
        }
        let me = crate::dom::El::new(doc, id);
        let cx = MatchContext { scope: None };
        let mut best: Option<((bool, u8, css_core::selectors::Specificity, u32, usize), String)> = None;
        for e in &rules.entries {
            if e.selector.pseudo_element != Some(PE::Backdrop) || !matches_for_pseudo(e.selector, &me, Some(&PE::Backdrop), &cx) {
                continue;
            }
            let origin = match e.origin {
                css_core::cascade::Origin::UserAgent => 0,
                css_core::cascade::Origin::User => 1,
                css_core::cascade::Origin::Author => 2,
            };
            for (k, d) in e.declarations.iter().enumerate() {
                let name = d.name.to_ascii_lowercase();
                if name != "background-color" && name != "background" {
                    continue;
                }
                // an important declaration beats every normal one; among importants the UA's win (Cascade 5 §6.1)
                let origin_rank = if d.important { 2 - origin } else { origin };
                let key = (d.important, origin_rank, e.selector.specificity, e.order, k);
                if best.as_ref().is_none_or(|(b, _)| key > *b) {
                    best = Some((key, value_text(&d.value)));
                }
            }
        }
        let color = best.and_then(|(_, v)| <crate::layout::AetherHost as layout_core::Host>::parse_color_alpha(&v)).filter(|c| c.1 > 0.0);
        out.push((id, color));
    }
    out
}

// AETHERWPT3 (SR138): constructable stylesheets adopted by the page's document (CSSOM §6.1.2
// `adoptedStyleSheets`, js/stylesheets.rs). The document's CSS style sheets are its own sheets in tree order
// followed by its adopted sheets (CSSOM §6.1.2 "document or shadow root CSS style sheets"), so the cascade of a
// tree of that document's arena takes them after the sheets its caller collected; a nested document painted
// from a snapshot (its own arena) does not.
thread_local! {
    static ADOPTED: std::cell::RefCell<Option<(crate::dom::NodeRef, Vec<String>)>> = const { std::cell::RefCell::new(None) };
}

/// The adopted sheets' texts of the document `doc` (None, or an empty list: none), in order.
pub fn set_adopted(doc: Option<crate::dom::NodeRef>, sheets: Vec<String>) {
    ADOPTED.with(|a| *a.borrow_mut() = doc.filter(|_| !sheets.is_empty()).map(|d| (d, sheets)));
}

/// `sheets`, with the adopted sheets after them when `tree` lays out the adopting document.
fn with_adopted<'a>(tree: &LayoutTree, sheets: &'a [String]) -> std::borrow::Cow<'a, [String]> {
    let extra = ADOPTED.with(|a| {
        let a = a.borrow();
        let (doc, list) = a.as_ref()?;
        let root = tree.node_map.get(&tree.root_node)?;
        root.same_document(doc).then(|| list.clone())
    });
    match extra {
        Some(list) => {
            let mut v = sheets.to_vec();
            v.extend(list);
            std::borrow::Cow::Owned(v)
        }
        None => std::borrow::Cow::Borrowed(sheets),
    }
}

/// AETHERWPT4 (SR142): each element's author declarations in cascade order (Cascade 5 §6: origin and importance,
/// layers, specificity, order of appearance — css_core's sort), the inline `style` attribute included, over `sheets`
/// and the document's adopted sheets: what CSSOM §9's resolved value reads for a property the layout report does not
/// compute (js/cssom.rs `computed_value`: the last declaration of a property wins). `root` is the document node of
/// `doc`; `@media` is evaluated against the `vw` × `vh` viewport.
pub fn author_declarations(
    doc: &html_core::Document,
    root: html_core::NodeId,
    sheets: &[String],
    vw: f32,
    vh: f32,
) -> std::collections::HashMap<html_core::NodeId, Vec<css_core::parser::Declaration>> {
    let mut all: Vec<String> = sheets_tree_order(doc, root, sheets).into_owned(); // AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): the same composed list the cascade reads; AETHERSHEETTREEORDER (SR1247): in tree order
    ADOPTED.with(|a| {
        if let Some((d, list)) = a.borrow().as_ref() {
            if d.id() == root {
                all.extend(list.iter().cloned());
            }
        }
    });
    let parsed: Vec<css_core::stylesheet::Stylesheet> = all.iter().map(|s| css_core::stylesheet::parse_stylesheet(s)).collect();
    let env = media_environment(vw, vh);
    let supports = |d: &css_core::parser::Declaration| declaration_supported(&d.name, &d.value);
    let (parsed, imports) = import_sheets(Some(doc as *const html_core::Document), &all, parsed); let import = |u: &str| import_find(&imports, u); // AETHERSTYLESHEETIMPORT (SR1244): the leading @imports' sheets, loaded per (document, url), expanded by css_core at their position
    let cond = css_core::cascade::Conditions { env: &env, supports: &supports, import: &import };
    let mut rules = css_core::cascade::RuleSet::new();
    for s in &parsed {
        rules.add_sheet(s, css_core::cascade::Origin::Author, &cond);
    }
    rules.build_index();
    let mut out = std::collections::HashMap::new();
    for id in doc.descendants(root) {
        let Some(el) = doc.element(id) else { continue };
        let inline = el.attr("style").filter(|t| crate::security::csp::allow_style_attr(t)).map(css_core::stylesheet::parse_style_attribute).unwrap_or_default();
        let me = crate::dom::El::new(doc, id);
        let applied = css_core::cascade::cascade(&rules, &me, &inline, None);
        out.insert(id, applied.into_iter().map(|a| a.declaration.clone()).collect());
    }
    out
}

/// AETHERPAINTPERF (SR130): the engine's restyle — [`apply_stylesheets`] for the page's own document, which
/// re-cascades only the elements the DOM changes since its last call can re-match (`restyle_plan`) and reuses
/// that call's cascade for every other element. `hover` is the hover chain the engine set
/// (`dom::El::set_hover_chain`): a `:hover` rule re-matches the elements that entered or left it. Falls back
/// to the whole document whenever the plan cannot be bounded (see `restyle_plan`).
pub fn apply_stylesheets_scoped(layout_tree: &mut LayoutTree, sheets: &[String], hover: &[html_core::NodeId]) {
    apply_stylesheets_inner(layout_tree, sheets, Some(hover));
}

fn apply_stylesheets_inner(layout_tree: &mut LayoutTree, sheets: &[String], hover: Option<&[html_core::NodeId]>) {
    let linked = with_script_links(layout_tree, sheets); let effective = with_adopted(layout_tree, &linked); // AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): the document's script-link sheets (tree order) after the caller's, before the adopted
    let sheets: &[String] = &effective;
    let mut round = apply_stylesheets_with(layout_tree, sheets, None, hover); let rebuilt = round.containers.is_none() && contents_round(layout_tree, sheets, &mut round, None, true); // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): at most one rebuild per apply when the display: contents set moved; with an @container round owed, the set is decided there (against the sizes)
    if let Some(sizes) = round.containers.take() {
        if let Some(root) = layout_tree.node_map.get(&layout_tree.root_node).cloned() {
            let (vw, vh) = layout_tree.viewport;
            *layout_tree = crate::layout::build_tree(&root, vw, vh);
            round = apply_stylesheets_with(layout_tree, sheets, Some(&sizes), None); contents_round(layout_tree, sheets, &mut round, Some(&sizes), !rebuilt); // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): a set the @container round moved rebuilds only when the first call did not
        }
    }
    // AETHERSTYLE3 (SR103): transitions start from the style change, animations follow the names, and the
    // values running now are applied over the fresh layout.
    anim::sync(layout_tree, &round.styles, round.keyframes);
}

/// What one cascade round hands back: the query-container sizes when a second round is due, each element's
/// computed style and the document's `@keyframes`.
#[derive(Default)]
struct Round {
    containers: Option<ContainerSizes>,
    styles: std::collections::HashMap<html_core::NodeId, std::rc::Rc<SpecifiedStyle>>,
    keyframes: Vec<(String, layout_core::anim::KeyframeSet)>,
}

/// One cascade + layout. With `containers` None, returns the query-container sizes when the sheets carry
/// `@container` rules and the page has query containers (the caller's cue for the second round).
fn apply_stylesheets_with(
    layout_tree: &mut LayoutTree,
    sheets: &[String],
    containers: Option<&ContainerSizes>,
    hover: Option<&[html_core::NodeId]>,
) -> Round {
    let t0 = std::time::Instant::now();
    let (vw, vh) = layout_tree.viewport;
    set_viewport(vw, vh);
    let parsed: Vec<css_core::stylesheet::Stylesheet> =
        sheets.iter().map(|s| css_core::stylesheet::parse_stylesheet(s)).collect();
    if containers.is_none() {
        for s in &parsed {
            ledger_rules(&s.rules);
        }
        // css-fonts-4 §4: the document's @font-face faces (AETHERFONT); a changed set bumps the font caches.
        crate::fonts::webfont::apply_rules(&with_imported_faces(tree_doc(layout_tree), sheets, &parsed), &crate::images::page_base()); // AETHERSTYLESHEETIMPORT (SR1244): an imported sheet's @font-face registers too (Borrowed, no walk, without an @import)
    }
    let env = media_environment(vw, vh);
    let supports = |d: &css_core::parser::Declaration| declaration_supported(&d.name, &d.value);
    let (parsed, imports) = import_sheets(tree_doc(layout_tree), sheets, parsed); let import = |u: &str| import_find(&imports, u); // AETHERSTYLESHEETIMPORT (SR1244): the leading @imports' sheets, loaded per (document, url), expanded by css_core at their position
    let cond = css_core::cascade::Conditions { env: &env, supports: &supports, import: &import };
    // AETHERAPIS (SR145): the user-agent rules of the top layer (HTML §15.5.x rendering: a dialog without `open`
    // has no box), at the UA origin so an author rule still wins.
    let ua = css_core::stylesheet::parse_stylesheet(&ua_sheet_meta(layout_tree));
    let mut rules = css_core::cascade::RuleSet::new();
    rules.add_sheet(&ua, css_core::cascade::Origin::UserAgent, &cond);
    for s in &parsed {
        rules.add_sheet(s, css_core::cascade::Origin::Author, &cond);
    }
    let t_parse = t0.elapsed();
    // AETHER_NO_RULE_INDEX: the full scan, for measuring the hash (tests/style_time.rs);
    // AETHER_STYLE_PROFILE: print the phase times.
    if std::env::var_os("AETHER_NO_RULE_INDEX").is_none() {
        rules.build_index();
    }

    // The boxes of each DOM element (a layout node maps back to one DOM node).
    let mut boxes: std::collections::HashMap<html_core::NodeId, Vec<taffy::NodeId>> = std::collections::HashMap::new();
    let mut any: Option<crate::dom::NodeRef> = None;
    for (tid, n) in &layout_tree.node_map {
        if n.is_element() {
            boxes.entry(n.id()).or_default().push(*tid);
            any.get_or_insert_with(|| n.clone());
        }
    }
    // AETHERPAINTPERF (SR130): the engine's restyle consumes the DOM changes recorded since its last cascade,
    // whatever it decides; a document without elements leaves nothing to reuse.
    let dk = layout_tree.node_map.values().next().and_then(crate::layout::doc_key); let changes = if hover.is_some() { CHANGES.with(|c| { let mut c = c.borrow_mut(); let i = c.iter().position(|e| Some(e.0) == dk); i.map(|i| c.swap_remove(i).1) }).unwrap_or_default() } else { (Vec::new(), false) }; // AETHERENGINETHREADSTATEISOLATION (SR1198): this tree's document's changes and cache only
    let prev = if hover.is_some() { STYLE_CACHE.with(|c| { let mut c = c.borrow_mut(); let i = c.iter().position(|e| Some(e.0) == dk); i.map(|i| c.swap_remove(i).1) }) } else { None };
    let Some(any) = any else {
        STYLE_TIMING.with(|t| t.set((t0.elapsed(), std::time::Duration::ZERO)));
        return Round::default();
    };
    let boxed: std::collections::HashSet<html_core::NodeId> = svg_styled(&any, boxes.keys().copied().chain(crate::layout::contents_ids(&any)).collect()); // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): a contents element has no box but is cascaded; AETHERSVGDOMGEOMETRY (SR1297): an inline svg's unboxed descendants are styled too (css/anim runs their animations)
    // AETHERGEN (SR71): the rules that style ::marker, ::before and ::after, one hashed set each.
    let pseudo_rules: [css_core::cascade::RuleSet<'_>; 6] = std::array::from_fn(|k| { // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): + ::placeholder, ::selection
        use css_core::selectors::PseudoElement as PE;
        let mut set = css_core::cascade::RuleSet::new();
        for e in &rules.entries {
            let hit = match (&e.selector.pseudo_element, k) {
                (Some(PE::Marker), 0) | (Some(PE::Before), 1) | (Some(PE::After), 2) | (Some(PE::Placeholder), 3) | (Some(PE::Selection), 4) | (Some(PE::FirstLine), 5) => true, // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269)
                _ => false,
            };
            if hit {
                set.entries.push(css_core::cascade::RuleEntry {
                    selector: e.selector,
                    declarations: e.declarations,
                    origin: e.origin,
                    layer: e.layer.clone(),
                    order: e.order,
                    container: e.container.clone(),
                });
            }
        }
        if std::env::var_os("AETHER_NO_RULE_INDEX").is_none() {
            set.build_index();
        }
        set
    });
    let t_c = std::time::Instant::now();
    // AETHERPAINTPERF (SR130): the engine's restyle of its own document re-cascades the plan's elements only, and
    // records this cascade for the next one (never under `@container` rules: their matches follow layout sizes).
    // (Only the engine's restyle reads the page state; the script-side layout flushes have no use for it.)
    let (version, focused) = match hover {
        Some(_) => crate::js::page(|p| (p.version, p.focused.map(html_core::NodeId))),
        None => (0, None),
    };
    let pf = pointer_focus();
    let cacheable = hover.is_some() && containers.is_none() && !rules.has_container_rules();
    let plan = match (&prev, hover) {
        (Some(prev), Some(hover)) if cacheable && crate::perf::scoped() && !changes.1 => {
            let same_inputs = prev.sheets.as_slice() == sheets && prev.viewport == (vw, vh) && prev.env == env;
            if same_inputs {
                let set = rules.invalidation();
                any.with_doc(|doc, _| restyle_plan(doc, &set, prev, &changes.0, version, hover, focused, pf))
            } else {
                None
            }
        }
        _ => None,
    };
    if hover.is_some() {
        crate::perf::add_restyle(plan.is_some());
    }
    let scope = match (&prev, plan) {
        (Some(prev), Some((self_only, subtree))) => Some(Scope { cache: &prev.els, self_only, subtree }),
        _ => None,
    };
    let (styles, root_customs, pseudo_styles, recorded) =
        any.with_doc(|doc, _| { let sh = shadow_sheets(doc); let sc = shadow_scopes(&sh, &ua, &cond); cascade_document(doc, &rules, &pseudo_rules, &boxed, containers, scope.as_ref(), cacheable, &sc) }); // AETHERSHADOWRENDER (SR1262): shadow sheets parsed once per cascade
    drop(scope); publish_highlight_pseudos(dk, &pseudo_styles); // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269)
    // AETHERTOP (SR146): the top layer's `::backdrop` colours, read off this cascade's rules when the tree is the
    // page's own document (the top layer is the page's); the painter reads them each frame.
    if hover.is_some() {
        let own = crate::js::page(|p| p.doc.clone()).is_some_and(|d| any.same_document(&d));
        let list = if own { any.with_doc(|doc, _| top_layer_backdrops(doc, &rules)) } else { Vec::new() };
        TOP_LAYER_PAINT.with(|t| { let mut t = t.borrow_mut(); t.retain(|e| Some(e.0) != dk); if let Some(d) = dk { t.push((d, list)); } }); // AETHERTOPLAYERCSSOMPERDOCUMENT (SR1233): this tree's document only
    }
    if let (Some(els), Some(hover)) = (recorded, hover) {
        STYLE_CACHE.with(|c| {
            let Some(d) = dk else { return }; let mut c = c.borrow_mut(); c.retain(|e| e.0 != d); c.push((d, StyleCache { // AETHERENGINETHREADSTATEISOLATION (SR1198): by document
                sheets: sheets.to_vec(),
                viewport: (vw, vh),
                env: env.clone(),
                version, value_read: typed::reads(&rules.invalidation()), quiet: version,
                hover: hover.to_vec(),
                focused,
                pointer_focus: pf,
                toplayer_gen: crate::js::toplayer::generation(),
                els,
            }))
        });
    }
    if std::env::var_os("AETHER_STYLE_PROFILE").is_some() {
        eprintln!(
            "[style] parse + rule set {:?}, cascade {:?}, {} selector entries, rule hash {}",
            t_parse,
            t_c.elapsed(),
            rules.entries.len(),
            if rules.index().is_some() { "on" } else { "off (AETHER_NO_RULE_INDEX)" }
        );
    }
    // The build-time inline-style pass (layout) resolves var() against the document's tokens.
    CUSTOM_PROPS.with(|m| {
        let mut map = m.borrow_mut();
        map.clear();
        for (k, v) in &root_customs {
            map.insert(k.clone(), value_text(v));
        }
    });

    LAST_CURSORS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|e| Some(e.0) != dk); // AETHERENGINETHREADSTATEISOLATION (SR1198): the other documents' cursors stay
        if let Some(d) = dk { c.push((d, styles.iter().filter_map(|(id, s)| s.cursor.map(|k| (*id, k))).collect())); }
    });
    let round_styles = styles.clone();
    // the last `@keyframes` of each name wins (css-animations-1 §3)
    let mut keyframes: Vec<(String, layout_core::anim::KeyframeSet)> = Vec::new();
    for k in &rules.keyframes {
        keyframes.retain(|(n, _)| *n != k.name);
        keyframes.push((k.name.clone(), layout_core::anim::KeyframeSet::from_rule(k)));
    }
    // AETHERGEN (SR71): counters, quotes and the ::marker/::before/::after boxes (layout::generated),
    // the generated boxes folded with their pseudo-element's cascaded style below like any other box.
    let generated = crate::layout::generated::generate(layout_tree, &any, &styles, &pseudo_styles, &boxes);
    let mut acc: std::collections::HashMap<taffy::NodeId, std::rc::Rc<SpecifiedStyle>> = std::collections::HashMap::new();
    for (dom_id, style) in styles {
        for tid in boxes.get(&dom_id).into_iter().flatten() {
            acc.insert(*tid, style.clone());
        }
    }
    acc.extend(generated);
    // LAYOUTCORE (SR76): the fold onto the boxes, the flex-item auto widths and the static-position fallback
    // are layout_core's `apply_specs` (the same pass AETHER.ELF's cascade ends in).
    let specs: Vec<(taffy::NodeId, std::rc::Rc<SpecifiedStyle>)> = acc.iter().map(|(k, v)| (*k, v.clone())).collect();
    layout_core::apply_specs(layout_tree, &specs); contents_fold(layout_tree, &any, &boxes, &round_styles); // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): a contents element's inherited paint reaches its promoted children
    LAST_CASCADE.with(|l| { let mut l = l.borrow_mut(); l.retain(|e| Some(e.0) != dk); if let Some(d) = dk { l.push((d, acc.clone())); } }); // AETHERENGINETHREADSTATEISOLATION (SR1198): by document
    let t1 = std::time::Instant::now();
    // set_style only marks nodes dirty; re-lay out with text measurement.
    crate::layout::remeasure(layout_tree);
    // AETHERSTYLE3 (SR103): scroll containers keep their offsets across a relayout.
    crate::layout::restore_scroll(layout_tree);
    STYLE_TIMING.with(|t| t.set((t1 - t0, t1.elapsed())));
    let mut round = Round { containers: None, styles: round_styles, keyframes };
    if containers.is_none() && rules.has_container_rules() {
        let sizes = container_sizes(layout_tree);
        if !sizes.is_empty() {
            round.containers = Some(sizes);
        }
    }
    round
}

/// AETHERSTYLE3 (SR103): one animation frame (`anim::frame`) — the engine repaints or relayouts on its answer.
///
/// AETHERSTYLE3B (SR115): the frame also advances programmatic scrolling (`layout::scroll_frame`: script
/// scrolls start, smooth scrolls step; the engine's `tick` runs it before the scroll flush, SR1215) — a moved offset repaints.
///
/// AETHERPAINTPERF (SR130): with the scope of its damage — the elements whose animated values
/// moved, when every value the timeline runs on them is one whose ink stays inside the boxes the last frame
/// painted for the element and its descendants (`render::subtree_ink`): colours, `opacity`,
/// `background-position`. None when the frame scrolled, or something else animates (a transform, a filter, a
/// clip-path, `visibility`, `z-index`, an outline colour — their ink or their stacking moves — or a layout
/// property, which re-lays the tree out); the engine then damages the viewport.
pub(crate) fn animation_frame_scoped(tree: &mut LayoutTree, scrolled: bool) -> (anim::Frame, Option<Vec<html_core::NodeId>>) { // AETHERSCROLLEVENTRAFTIMING (SR1215): `scrolled` is the engine's `layout::scroll_frame` answer, run before its one scroll flush
    match anim::frame(tree) {
        anim::Frame::Idle if scrolled => (anim::Frame::Repaint, None),
        anim::Frame::Repaint if !scrolled => (anim::Frame::Repaint, ink_bounded_animations()),
        anim::Frame::Repaint => (anim::Frame::Repaint, None),
        f => (f, None),
    }
}

/// The elements the timeline runs anything on, when every property it runs is ink-bounded (see
/// [`animation_frame_scoped`]); None otherwise.
fn ink_bounded_animations() -> Option<Vec<html_core::NodeId>> {
    fn bounded(prop: &str) -> bool {
        matches!(
            prop,
            "color" | "background-color" | "border-color" | "border-top-color" | "border-right-color" | "border-bottom-color"
                | "border-left-color" | "opacity" | "background-position"
        )
    }
    let now = anim::now_ms();
    anim::with_timeline(|t| {
        let keys = t.keys();
        for k in &keys {
            for id in t.animation_ids(Some(k)) {
                let props: Vec<String> = match t.keyframes(id) {
                    Some(frames) => frames.properties(),
                    // a transition: its name is the property it runs
                    None => match t.info(id, now) {
                        Some(info) => vec![info.name],
                        None => continue,
                    },
                };
                if props.is_empty() || !props.iter().all(|p| bounded(p)) {
                    return None;
                }
            }
        }
        Some(keys)
    })
}

// ---------------------------------------------------------------------------------------------------------
// AETHERPAINTPERF (SR130): the restyle scope
//
// The script lane records every DOM change it makes (js/dom.rs `restyle_root`, right after the `touch()` that
// counts it in the page's DOM version) as a [`Change`]. The engine's restyle (`apply_stylesheets_scoped`) turns
// the changes since its last cascade into dirty roots through the rule set's invalidation set
// (css_core::cascade::invalidation) — an attribute change reaches the element, its subtree or its parent's subtree
// as the selectors that read the attribute (the changed class tokens, the old and new id) say; a change of an
// element's children re-matches the added subtrees, every child when a selector reads sibling structure, and the
// element itself (or its parent's subtree) when a selector reads `:empty`; a text change reaches its element only
// through `:empty` — and re-cascades the elements under those roots, reusing the last cascade for the rest. It
// cascades the whole document instead when a DOM change was not recorded (a `touch()` outside js/dom.rs leaves a
// gap in the version count), when the sheets, the viewport or the media environment differ, when the rules carry
// `@container` (matches follow layout sizes) or a selector the reach cannot bound (`:has()`, `:lang()`, `:dir()`,
// `::slotted()`, `::part()`, `:defined`), or when the document has shadow trees.
// ---------------------------------------------------------------------------------------------------------

/// One DOM change the script lane made.
#[derive(Clone, Debug)]
pub(crate) enum Change {
    /// `parent`'s children changed; `added` went in (new or moved nodes).
    Children { parent: usize, added: Vec<usize> },
    /// Attribute `name` of `el` changed from `old` to `new` (None: absent).
    Attribute { el: usize, name: String, old: Option<String>, new: Option<String> },
    /// A character-data node's data changed.
    Text { node: usize },
}

/// Changes kept between two restyles; past it the next restyle cascades the whole document.
const MAX_CHANGES: usize = 65_536;

/// One element's last cascade.
#[derive(Clone)]
pub(crate) struct CachedEl {
    /// It had a box (the cascade styles boxed elements only).
    boxed: bool,
    style: Option<std::rc::Rc<SpecifiedStyle>>,
    pseudo: Option<PseudoStyles>,
    customs: std::rc::Rc<std::collections::BTreeMap<String, Vec<css_core::CV>>>,
}

/// The last engine cascade of the page's document, with every input it ran against besides the DOM.
struct StyleCache {
    sheets: Vec<String>,
    viewport: (f32, f32),
    env: css_core::media::Environment,
    /// The page's DOM version (`js::touch` count) the cascade saw.
    version: u64,
    hover: Vec<html_core::NodeId>,
    focused: Option<html_core::NodeId>,
    pointer_focus: bool,
    /// AETHERTOP (SR146): the top-layer generation (js/toplayer.rs) the cascade read `:popover-open` / `:modal` /
    /// `:fullscreen` at.
    toplayer_gen: u64, value_read: bool, quiet: u64, // AETHER-TYPED-RELAYOUT (SR1696): css/typed.rs
    els: std::collections::HashMap<html_core::NodeId, CachedEl>,
}

/// What a scoped cascade re-cascades: these elements, and every element under these.
struct Scope<'c> {
    cache: &'c std::collections::HashMap<html_core::NodeId, CachedEl>,
    self_only: std::collections::HashSet<html_core::NodeId>,
    subtree: std::collections::HashSet<html_core::NodeId>,
}

thread_local! {
    /// The changes since the last engine restyle (with the DOM version each one bumped to), and whether more
    /// than [`MAX_CHANGES`] came (the next restyle is whole).
    static CHANGES: std::cell::RefCell<Vec<(usize, (Vec<(u64, Change)>, bool))>> = const { std::cell::RefCell::new(Vec::new()) }; // AETHERENGINETHREADSTATEISOLATION (SR1198): by document (layout::doc_key)
    static STYLE_CACHE: std::cell::RefCell<Vec<(usize, StyleCache)>> = const { std::cell::RefCell::new(Vec::new()) }; // AETHERENGINETHREADSTATEISOLATION (SR1198): by document
}

/// Records a DOM change the script lane just counted as DOM version `version`.
pub(crate) fn note_change(version: u64, change: Change) {
    let Some(d) = crate::js::page(|p| p.doc.clone()).as_ref().and_then(crate::layout::doc_key) else { return }; CHANGES.with(|c| { // AETHERENGINETHREADSTATEISOLATION (SR1198): the page's document's log
        let mut c = c.borrow_mut(); let i = match c.iter().position(|e| e.0 == d) { Some(i) => i, None => { c.push((d, (Vec::new(), false))); c.len() - 1 } }; let c = &mut c[i].1;
        if c.1 {
            return;
        }
        if c.0.len() >= MAX_CHANGES {
            c.0.clear();
            c.1 = true;
            return;
        }
        c.0.push((version, change));
    });
}

/// A new document (or a DOM change the engine made itself): the next restyle cascades the whole document.
pub(crate) fn forget_restyle() {
    let d = crate::js::page(|p| p.doc.clone()).as_ref().and_then(crate::layout::doc_key); CHANGES.with(|c| c.borrow_mut().retain(|e| Some(e.0) != d)); // AETHERENGINETHREADSTATEISOLATION (SR1198): the page's document only
    STYLE_CACHE.with(|c| c.borrow_mut().retain(|e| Some(e.0) != d));
}

/// Adds the elements a change of reach `r` at element `id` can re-match; false when that is beyond the document's
/// elements (a sibling reach at the document element).
fn reach_into(
    doc: &html_core::Document,
    id: html_core::NodeId,
    r: css_core::cascade::invalidation::Reach,
    self_only: &mut std::collections::HashSet<html_core::NodeId>,
    subtree: &mut std::collections::HashSet<html_core::NodeId>,
) -> bool {
    use css_core::cascade::invalidation::Reach;
    match r {
        Reach::None => true,
        Reach::SelfOnly => {
            self_only.insert(id);
            true
        }
        Reach::Subtree => {
            subtree.insert(id);
            true
        }
        Reach::Siblings => match doc.parent_element(id) {
            Some(p) => {
                subtree.insert(p);
                true
            }
            None => false,
        },
    }
}

/// The dirty roots of a scoped restyle — (elements re-cascaded alone, elements re-cascaded with their subtree) —
/// from the changes since `prev` (the last cascade) under invalidation set `set`, and the engine state `:hover` /
/// `:focus*` read; None when the restyle must cascade the whole document.
#[allow(clippy::too_many_arguments)]
fn restyle_plan(
    doc: &html_core::Document,
    set: &css_core::cascade::invalidation::InvalidationSet,
    prev: &StyleCache,
    changes: &[(u64, Change)],
    version: u64,
    hover: &[html_core::NodeId],
    focused: Option<html_core::NodeId>,
    pointer_focus: bool,
) -> Option<(std::collections::HashSet<html_core::NodeId>, std::collections::HashSet<html_core::NodeId>)> {
    use css_core::selectors::ElementState as S;
    use html_core::{Document, NodeId};
    if set.whole || crate::dom::shadow::any(doc) {
        return None;
    }
    // Every DOM version since the last cascade must carry its recorded change: a `touch()` the script lane made
    // outside js/dom.rs (innerHTML, form state, …) is a gap, and a gap is a change nobody can bound.
    let span = version.wrapping_sub(prev.version);
    if span > MAX_CHANGES as u64 {
        return None;
    }
    let in_span = |v: u64| v.wrapping_sub(prev.version).wrapping_sub(1) < span;
    let seen: std::collections::HashSet<u64> = changes.iter().map(|(v, _)| *v).filter(|v| in_span(*v)).collect();
    if seen.len() as u64 != span {
        return None;
    }
    let connected = |n: NodeId| -> bool {
        let mut cur = Some(n);
        while let Some(x) = cur {
            if x == Document::ROOT {
                return true;
            }
            cur = doc.parent(x);
        }
        false
    };
    let mut self_only = std::collections::HashSet::new();
    let mut subtree = std::collections::HashSet::new();
    for (v, ch) in changes {
        if !in_span(*v) {
            continue;
        }
        match ch {
            Change::Children { parent, added } => {
                let p = NodeId(*parent);
                if !connected(p) {
                    continue; // a detached tree: it is cascaded when it is inserted (an `added` root then)
                }
                if doc.element(p).is_none() {
                    return None; // the document's own children
                }
                for a in added {
                    let a = NodeId(*a);
                    if doc.element(a).is_some() && connected(a) {
                        subtree.insert(a);
                    }
                }
                if set.siblings {
                    subtree.insert(p);
                }
                if !reach_into(doc, p, set.empty, &mut self_only, &mut subtree) {
                    return None;
                }
            }
            Change::Attribute { el, name, old, new } => {
                let e = NodeId(*el);
                if doc.element(e).is_none() || !connected(e) {
                    continue;
                }
                let r = set.attribute(name, old.as_deref(), new.as_deref());
                if !reach_into(doc, e, r, &mut self_only, &mut subtree) {
                    return None;
                }
            }
            Change::Text { node } => {
                let t = NodeId(*node);
                if !connected(t) {
                    continue;
                }
                if let Some(p) = doc.parent_element(t) {
                    if !reach_into(doc, p, set.empty, &mut self_only, &mut subtree) {
                        return None;
                    }
                }
            }
        }
    }
    // The states the engine drives: the elements whose state flipped since the last cascade.
    let chain = |f: Option<NodeId>| -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = f.filter(|f| doc.element(*f).is_some());
        while let Some(x) = cur {
            out.push(x);
            cur = doc.parent_element(x);
        }
        out
    };
    for (s, r) in &set.states {
        let flipped: Vec<NodeId> = match s {
            S::Hover if prev.hover.as_slice() != hover => {
                prev.hover.iter().filter(|x| !hover.contains(*x)).chain(hover.iter().filter(|x| !prev.hover.contains(*x))).copied().collect()
            }
            S::Focus if prev.focused != focused => [prev.focused, focused].into_iter().flatten().collect(),
            S::FocusVisible if prev.focused != focused || prev.pointer_focus != pointer_focus => {
                [prev.focused, focused].into_iter().flatten().collect()
            }
            S::FocusWithin if prev.focused != focused => {
                let (a, b) = (chain(prev.focused), chain(focused));
                a.iter().filter(|x| !b.contains(*x)).chain(b.iter().filter(|x| !a.contains(*x))).copied().collect()
            }
            // Custom element definitions change without a recorded DOM change.
            S::Defined => return None, S::Valid | S::Invalid | S::InRange | S::OutOfRange => return None, // AETHERAUDITJSSMALLFIXES (SR1263): validity flips with a value, a custom error or a descendant control (a form / fieldset) and no recorded change names it: a sheet that USES a validity state cascades whole (this loop walks only the states the sheets use)
            // AETHERTOP (SR146): the top layer changes without a recorded DOM change (a popover shown, a modal
            // dialog opened, the fullscreen element set): its generation says whether anything could have flipped.
            S::PopoverOpen | S::Modal | S::Fullscreen if prev.toplayer_gen != crate::js::toplayer::generation() => return None,
            S::Indeterminate => changes.iter().filter(|(v, _)| in_span(*v)).filter_map(|(_, c)| match c { Change::Attribute { el, name, .. } if name == "checked" || name == "indeterminate" => Some(NodeId(*el)), _ => None }).collect(), // AETHERSELECTCONTROLSTATES (SR1280): `dom::El::state` answers it from the live flag / radio group: the boxes whose checkedness or flag changed
            // Every other host-driven state is `dom::El::state`'s `html_state` fallback, which answers false for
            // it whatever the document does: nothing can flip it.
            _ => Vec::new(),
        };
        for x in flipped {
            if doc.element(x).is_some() && connected(x) && !reach_into(doc, x, *r, &mut self_only, &mut subtree) {
                return None;
            }
        }
    }
    Some((self_only, subtree))
}

thread_local! {
    /// The `cursor` keyword each element's own winning declarations chose, from the last
    /// `apply_stylesheets` (AETHERHOVER, SR67) — inheritance and `auto` are resolved by [`cursor_for`].
    static LAST_CURSORS: std::cell::RefCell<Vec<(usize, std::collections::HashMap<html_core::NodeId, &'static str>)>> = // AETHERENGINETHREADSTATEISOLATION (SR1198): by document
        std::cell::RefCell::new(Vec::new());
}

/// The used cursor over `node` (AETHERHOVER, SR67): the nearest element, from `node` outward, whose own
/// declarations set `cursor` (it is inherited), where a link (`a`/`area` with `href`) carries the UA
/// sheet's `cursor: pointer` (Chromium's `:any-link`; an author declaration on the same element wins).
/// `auto` resolves as css-ui-4 §5.1 leaves it to the UA: the I-beam over text (`over_text`, or an
/// editable text control), the arrow otherwise. The result is a css-ui-4 keyword, which is also the
/// GTK/freedesktop cursor name the shell hands the platform.
pub fn cursor_for(node: &crate::dom::NodeRef, over_text: bool) -> String {
    let d = crate::layout::doc_key(node); let set = LAST_CURSORS.with(|c| { // AETHERENGINETHREADSTATEISOLATION (SR1198): node's document's cursors
        let c = c.borrow(); let c = c.iter().find(|e| Some(e.0) == d).map(|e| &e.1);
        node.with_doc(|doc, id| {
            let mut cur = if doc.element(id).is_some() { Some(id) } else { doc.parent_element(id) };
            while let Some(e) = cur {
                if let Some(k) = c.and_then(|c| c.get(&e)) {
                    return Some(*k);
                }
                if let Some(el) = doc.element(e) {
                    if matches!(el.local.as_str(), "a" | "area") && el.attr("href").is_some() {
                        return Some("pointer");
                    }
                }
                cur = doc.parent_element(e);
            }
            None
        })
    });
    match set {
        Some(k) if k != "auto" => k.to_string(),
        _ => {
            let editable = node.with_doc(|doc, id| {
                doc.element(id).is_some_and(|el| match el.local.as_str() {
                    "textarea" => true,
                    "input" => !matches!(
                        el.attr("type").map(|t| t.to_ascii_lowercase()).as_deref(),
                        Some("checkbox" | "radio" | "submit" | "button" | "reset" | "image" | "file" | "color" | "range" | "hidden")
                    ),
                    _ => false,
                })
            });
            if over_text || editable { "text" } else { "default" }.to_string()
        }
    }
}

thread_local! {
    /// The folded `SpecifiedStyle` of each box from the last `apply_stylesheets`, for
    /// [`computed_report`] (the facts the box tree no longer distinguishes: `display: flex` versus
    /// Aether's block-as-column-flex approximation, `position`, `flex-direction`).
    static LAST_CASCADE: std::cell::RefCell<Vec<(usize, std::collections::HashMap<taffy::NodeId, std::rc::Rc<SpecifiedStyle>>)>> = // AETHERENGINETHREADSTATEISOLATION (SR1198): by document
        std::cell::RefCell::new(Vec::new());
}

/// The properties [`computed_report`] serializes, in css_core's oracle order (CSSCORE SR47).
pub const REPORT_COLS: usize = 56; pub const REPORT_PROPS: [&str; REPORT_COLS] = [ // SR1181: row-gap / column-gap, 56
    "display", "position", "color", "background-color", "font-size", "font-weight", "font-style", "font-family", "line-height",
    "text-align", "text-decoration-line", "white-space", "visibility", "list-style-type", "border-top-width", "border-top-style",
    "border-left-color", "padding-top", "margin-top", "flex-direction", "direction", "unicode-bidi", "white-space-collapse", "text-wrap-mode", "text-decoration-color",
    "margin-right", "margin-bottom", "margin-left", "padding-right", "padding-bottom", "padding-left", "border-right-width", "border-bottom-width", "border-left-width", // SR1096
    "border-right-style", "border-bottom-style", "border-left-style", // SR1103
    "border-top-color", "border-right-color", "border-bottom-color", // SR1104
    "text-decoration-style", "text-decoration-thickness", "text-underline-offset", "text-underline-position", "caret-color", // SR1108
    "outline-width", "outline-style", "outline-color", "outline-offset", // SR1124
    "top", "right", "bottom", "left", // SR1127
    "text-justify", // SR1179
    "row-gap", "column-gap", // SR1181
];

/// AETHERSTYLE (SR54) M5: AETHER's computed values — what its layout and paint actually consume after
/// `apply_stylesheets` — serialized the way `getComputedStyle` serializes them, for every element of the
/// tree's document (keyed by DOM node). Inherited properties follow the renderer's own inheritance
/// (`render::draw_node`: the per-tag UA defaults of `layout::default_*`, the link colour, underline
/// propagation); box properties come from the taffy style; the values Aether does not model are
/// reported as what it effectively uses (sans/serif/monospace classes, solid borders, no list markers,
/// static for every non-absolute position). An element without a box reports `display: none`.
pub fn computed_report(tree: &LayoutTree) -> std::collections::HashMap<html_core::NodeId, [String; REPORT_COLS]> {
    use std::collections::HashMap;
    #[derive(Clone)]
    struct Inh {
        color: (u8, u8, u8), color_alpha: f32,
        font_size: f32,
        weight: u16,
        italic: bool,
        family: u16,
        line_height: f32,
        text_align: u8, text_justify: u8, // SR1179
        underline: bool,
        nowrap: bool, white_space: u8, list_style: u8, rtl: bool,
        hidden: bool, ul_pos: u8, caret: Option<(u8, u8, u8, u8)>, ul_offset: Option<f32>, scheme: Option<u8>,
    }
    fn num(v: f32) -> String {
        let a = (v as f64).abs(); let d = if a > 0.0 && a.is_finite() { (5 - a.log10().floor() as i32).clamp(0, 15) } else { 0 }; let k = 10f64.powi(d); let r = (v as f64 * k).round() / k; // SR1023: 6 significant digits (Blink's CSS number serialization)
        if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
    }
    let px = |v: f32| format!("{}px", num(v));
    let rgb = |c: (u8, u8, u8)| rgba(c, 1.0); // AETHERCSSOMBORDERSIDEALPHAREAD (SR1115): every report colour through ONE alpha-aware serializer
    let lp = |v: LengthPercentage| {
        use taffy::style::ExpandedLengthPercentage as E;
        match v.expand() {
            E::Percent(p) => format!("{}%", num(p * 100.0)),
            E::Length(l) => px(l),
            #[allow(unreachable_patterns)]
            _ => "calc".to_string(),
        }
    };
    let lpa_s = |v: LengthPercentageAuto| {
        use taffy::style::ExpandedLengthPercentageAuto as E;
        match v.expand() {
            E::Auto => "auto".to_string(),
            E::Percent(p) => format!("{}%", num(p * 100.0)),
            E::Length(l) => px(l),
            #[allow(unreachable_patterns)]
            _ => "calc".to_string(),
        }
    };
    let mut out = HashMap::new();
    let Some(any) = tree.node_map.values().find(|n| n.is_element()) else { return out };
    let mut box_of: HashMap<html_core::NodeId, taffy::NodeId> = HashMap::new();
    for (tid, n) in &tree.node_map {
        if n.is_element() {
            box_of.insert(n.id(), *tid);
        }
    }
    let d = crate::layout::doc_key(any); let last = LAST_CASCADE.with(|l| l.borrow().iter().find(|e| Some(e.0) == d).map(|e| e.1.clone()).unwrap_or_default()); // AETHERENGINETHREADSTATEISOLATION (SR1198): the tree's document's cascade
    any.with_doc(|doc, _| {
        let root = Inh {
            color: (0, 0, 0), color_alpha: 1.0, font_size: 16.0, weight: 400, italic: false, family: crate::fonts::STANDARD, line_height: 0.0,
            text_align: 0, text_justify: 0, underline: false, nowrap: false, white_space: 0, list_style: 1, hidden: false, rtl: false, ul_pos: 0, caret: None, ul_offset: None, scheme: None,
        };
        let mut inh: HashMap<html_core::NodeId, Inh> = HashMap::new();
        for id in style_walk(doc) { // AETHERSHADOWRENDER (SR1262): shadow elements report too
            let Some(el) = doc.element(id) else { continue };
            let tag = el.local.as_str();
            let parent = style_parent(doc, id).and_then(|p| inh.get(&p)).cloned().unwrap_or_else(|| root.clone()); // AETHERSHADOWRENDER (SR1262): the flat-tree parent
            let tid = box_of.get(&id).copied();
            let paint = tid.and_then(|t| tree.paint_map.get(&t)).cloned().unwrap_or_default();
            let spec = tid.and_then(|t| last.get(&t)).cloned();
            let mut me = parent.clone();
            me.font_size = paint.font_size.unwrap_or_else(|| layout_core::paint::or_tag(Some(&paint), layout_core::paint::INHERIT_FONT_SIZE, parent.font_size, |fs| crate::layout::default_font_size(tag, fs))); me.font_size = font_size_used(&paint, me.font_size);
            me.weight = paint
                .weight
                .map(|w| w.resolve(parent.weight))
                .unwrap_or_else(|| layout_core::paint::or_tag(Some(&paint), layout_core::paint::INHERIT_WEIGHT, parent.weight, |w| crate::layout::default_weight(tag, w)));
            me.italic = paint.italic.unwrap_or_else(|| layout_core::paint::or_tag(Some(&paint), layout_core::paint::INHERIT_ITALIC, parent.italic, |i| crate::layout::default_italic(tag, i)));
            me.family = paint.family.unwrap_or_else(|| layout_core::paint::or_tag(Some(&paint), layout_core::paint::INHERIT_FAMILY, parent.family, |f| crate::layout::default_family(tag, f)));
            if let Some(lh) = paint.line_height {
                me.line_height = lh;
            }
            if let Some(j) = paint.text_justify { me.text_justify = j; } if let Some(a) = paint.text_align { // AETHERCSSOMTEXTJUSTIFYCOLUMN (SR1179): text-justify inherits on the text_align road
                me.text_align = a;
            }
            me.underline = false; if layout_core::ua_underline_style(tag, &any.node_at(id)).is_some() { // SR1121: text-decoration-line is not inherited: the column reads the element's own line (the paint propagation is render's) (SR1203: the shared reader)
                me.underline = true;
            }
            if let Some(u) = paint.underline {
                me.underline = u;
            }
            if let Some(nw) = paint.nowrap {
                me.nowrap = nw;
            }
            me.white_space = paint.white_space.unwrap_or_else(|| layout_core::css::white_space_halves(Some(&paint), layout_core::paint::or_tag(Some(&paint), layout_core::paint::INHERIT_WHITE_SPACE, parent.white_space, |w| crate::layout::default_white_space(tag, w)))); me.list_style = crate::render::list_style_of(tag, parent.list_style, &paint, &any.node_at(id)); me.rtl = paint.rtl.unwrap_or_else(|| layout_core::paint::or_tag(Some(&paint), layout_core::paint::INHERIT_DIRECTION, parent.rtl, |r| crate::layout::default_rtl(&any.node_at(id), r)));
            if let Some(h) = paint.hidden {
                me.hidden = h;
            }
            me.scheme = crate::render::scheme_of(&paint, parent.scheme); me.color = paint.color.unwrap_or_else(|| layout_core::paint::or_tag(Some(&paint), layout_core::paint::INHERIT_COLOR, parent.color, |c| crate::render::ua_color(tag, c, me.scheme))); me.color_alpha = crate::render::color_alpha_of(&paint, tag, parent.color_alpha); if let Some(p) = paint.underline_position { me.ul_pos = p; } if let Some(c) = paint.caret_color { me.caret = c; } if let Some(o) = paint.underline_offset { me.ul_offset = o; } // SR1108: deco_ink's ul_pos and caret_inherit, verbatim
            let st = tid.and_then(|t| tree.taffy.style(t).ok()).cloned();
            let display = match (&st, &spec) {
                (None, _) => "none",
                (Some(s), _) if s.display == Display::None => "none", (Some(s), _) if s.display == Display::Grid => if paint.display_kind == Some(2) { "inline-grid" } else { "grid" }, // AETHERLAYOUTGRID (SR1264)
                _ if paint.flex_container == Some(true) || spec.as_ref().is_some_and(|sp| sp.flex_container == Some(true)) => "flex",
                _ if crate::layout::is_inline(tag) => "inline",
                _ => "block",
            };
            // AETHERJS: the five position kinds Aether paints (relative/sticky offsets, fixed to the
            // viewport) — the report used to fold everything but absolute into static.
            let position = match paint.position_kind {
                Some(1) => "relative",
                Some(2) => "absolute",
                Some(3) => "fixed",
                Some(4) => "sticky",
                _ => match spec.as_ref().and_then(|s| s.position) {
                    Some(taffy::style::Position::Absolute) => "absolute",
                    _ => "static",
                },
            };
            let flex_direction = match spec.as_ref().and_then(|s| s.flex_direction) {
                Some(FlexDirection::Column) => "column",
                Some(FlexDirection::ColumnReverse) => "column-reverse",
                Some(FlexDirection::RowReverse) => "row-reverse",
                _ => "row",
            };
            let side = |i: usize| paint.border.map(|b| layout_core::paint::border_ink(b, paint.currentcolor, me.color)).and_then(|b| b[i]);
            let sstyle = |i: usize| { let w = paint.border_width.and_then(|w| w[i]).or(side(i).map(|s| s.0)).unwrap_or(0.0); (if side(i).is_some() && w > 0.0 { layout_core::css::border_style_word(paint.border_style.map_or(0, |s| s[i])) } else { "none" }).to_string() }; // AETHERCSSOMBORDERSIDESTYLECOLUMNS (SR1103): the four border-style columns, the render's paint rule
            let scolor = |i: usize| { let c = side(i).map(|s| s.1).unwrap_or(me.color); css_core::color::Rgba { r: c.0 as f64, g: c.1 as f64, b: c.2 as f64, a: (if side(i).is_some() { layout_core::css::border_side_alpha_ink(&paint, i, me.color_alpha) } else { me.color_alpha }) as f64 }.serialize() }; // AETHERCSSOMBORDERSIDECOLORCOLUMNS (SR1104): the four border-color columns, one rule (an unpainted side reads the element's color; SR1134's per-side alpha kept by the fold compose)
            // AETHERCSSOMBOXSIDECOLUMNS (SR1096): the box-side columns, one expression per property for all four sides (i: top, right, bottom, left).
            let mside = |i: usize| st.as_ref().map(|s| tid.and_then(|t| margin_used(tree, t, s, i)).map_or_else(|| lpa_s(rect_side(&s.margin, i)), px)).unwrap_or_else(|| px(0.0)); // AETHERCSSOMMARGINAUTORESOLVED (SR1180): a box's auto / percent margin reads its used px (margin_used); fixed, boxless and inline-level keep the specified value
            let pside = |i: usize| st.as_ref().map(|s| tid.and_then(|t| padding_used(tree, t, s, i)).map_or_else(|| lp(rect_side(&s.padding, i)), px)).unwrap_or_else(|| px(0.0)); // AETHERCSSOMPADDINGPERCENTRESOLVED (SR1187): a box's percent padding reads its used px (padding_used); fixed, boxless and inline-level keep the computed value
            let bside = |i: usize| {
                let w = paint.border_width.and_then(|w| w[i]).or(side(i).map(|s| s.0)).unwrap_or(0.0);
                px(if side(i).is_some() || w > 0.0 { w } else { 0.0 })
            };
            let lh = line_height_used(&paint, me.line_height, me.font_size, layout_core::FontSel { family: me.family, weight: me.weight, italic: me.italic, ..Default::default() }).map(px).unwrap_or_else(|| "normal".to_string());
            let iside = |i: usize| { let ins = |k: usize| inset_font_rel(&paint, k, me.font_size, doc.document_element().and_then(|r| inh.get(&r)).map_or(me.font_size, |r| r.font_size)).or_else(|| spec.as_ref().and_then(|s| [s.inset_top, s.inset_right, s.inset_bottom, s.inset_left][k])); tid.and_then(|t| inset_used(tree, t, i, &ins)).map_or_else(|| ins(i).map_or_else(|| "auto".to_string(), |v| lpa_s(v)), px) }; // AETHERCSSOMINSETCOLUMNS (SR1127): the four inset columns from the cascade's SpecifiedStyle (the taffy inset is rewritten for table cells / fixed boxes and never written for sticky); AETHERCSSOMINSETFONTRELATIVE (SR1133): a font-relative inset re-resolved at the element font first; AETHERCSSOMPADDINGPERCENTRESOLVED (SR1187): a positioned box's percent / auto inset reads its used px (inset_used)
            let gside = |axis: usize| gap_column(spec.as_deref(), st.as_ref(), &paint, axis).map_or_else(|| "normal".to_string(), |v| lp(v)); // AETHERCSSOMGAPCOLUMNS (SR1181): row-gap (0) / column-gap (1) from the taffy gap, `normal` when undeclared or written by the keyword
            let values = [
                display.to_string(),
                position.to_string(),
                css_core::color::Rgba { r: me.color.0 as f64, g: me.color.1 as f64, b: me.color.2 as f64, a: me.color_alpha as f64 }.serialize(),
                paint.background.map(|c| { let c = layout_core::paint::bg_ink(c, paint.currentcolor, me.color); css_core::color::Rgba { r: c.0 as f64, g: c.1 as f64, b: c.2 as f64, a: layout_core::css::bg_alpha_ink(&paint, me.color_alpha) as f64 }.serialize() }).unwrap_or_else(|| "rgba(0, 0, 0, 0)".to_string()),
                px(font_size_used(&paint, me.font_size)),
                me.weight.to_string(),
                if me.italic { "italic" } else { "normal" }.to_string(),
                crate::fonts::serialize_family_list(&crate::fonts::family_list(me.family)),
                lh,
                match me.text_align { 1 => "center", 2 => "right", 3 => "end", 4 => "left", 5 => "-webkit-center", 6 => "-webkit-right", 7 => "-webkit-left", 8 => "justify", _ => "start" }.to_string(),
                decoration_line_words(me.underline, paint.overline.unwrap_or(false), paint.line_through.unwrap_or_else(|| crate::layout::default_line_through(tag, false))), // SR1121
                white_space_word(me.white_space).to_string(),
                if me.hidden { "hidden" } else { "visible" }.to_string(),
                list_style_word(me.list_style).to_string(),
                bside(0),
                sstyle(0),
                scolor(3),
                pside(0),
                mside(0),
                flex_direction.to_string(), if me.rtl { "rtl" } else { "ltr" }.to_string(), unicode_bidi_word(crate::render::unicode_bidi_of(tag, &paint, &any.node_at(id))).to_string(),
                white_space_longhands(me.white_space).0.to_string(),
                white_space_longhands(me.white_space).1.to_string(),
                rgb(paint.decoration_color.flatten().unwrap_or(me.color)),
                mside(1), mside(2), mside(3), pside(1), pside(2), pside(3), bside(1), bside(2), bside(3), // SR1096
                sstyle(1), sstyle(2), sstyle(3), // SR1103
                scolor(0), scolor(1), scolor(2), // SR1104
                layout_core::css::text_decoration_style_word(paint.decoration_style.or(layout_core::ua_underline_style(tag, &any.node_at(id))).unwrap_or(0)).to_string(), paint.decoration_thickness.flatten().map(px).unwrap_or_else(|| "auto".to_string()),
                me.ul_offset.map(px).unwrap_or_else(|| "auto".to_string()), layout_core::css::underline_position_word(me.ul_pos).to_string(), me.caret.map_or_else(|| rgb(me.color), |c| rgba((c.0, c.1, c.2), c.3 as f32 / 255.0)), // SR1108
                px(layout_core::paint::outline_of(&paint).map_or(0.0, |o| o.width)), layout_core::css::outline_style_word(paint.outline_style.unwrap_or(0)).to_string(), paint.outline_color.flatten().map_or_else(|| rgb(me.color), |c| rgba((c.0, c.1, c.2), c.3 as f32 / 255.0)), px(paint.outline_offset.unwrap_or(0.0)), // SR1124
                iside(0), iside(1), iside(2), iside(3), // SR1127
                layout_core::css::text_justify_word(me.text_justify).to_string(), // SR1179
                gside(0), gside(1), // SR1181
            ];
            out.insert(id, values);
            inh.insert(id, me);
        }
    });
    out
}

/// Properties this engine genuinely implements (the honest support set for @supports). AETHERCSSSUPPORTSLIST (SR1039):
/// never hand-kept — the names layout_core's parser takes: every `apply_declaration` arm (SR1021's `ALL_LONGHANDS` +
/// `ALL_SKIPPED`, which its scan pins to the arms), a vendor spelling through `vendor_alias_base` (the alias arm's
/// own list), and [`ROAD_PROPS`]. The value is checked by `declaration_supported` (SR1048).
fn property_supported(prop: &str) -> bool {
    let base = layout_core::css::vendor_alias_base(prop).unwrap_or(prop);
    [layout_core::css::ALL_LONGHANDS, layout_core::css::ALL_SKIPPED, ROAD_PROPS].iter().any(|l| l.contains(&base))
}

/// AETHERCSSSUPPORTSLIST (SR1039): the names layout_core parses on its two roads that are not `apply_declaration` arms:
/// the transition / animation road (`layout_core::anim::apply_declaration`, entered before the arm match) and the
/// logical road (`apply_logical`, behind the `other =>` arm: the flow-relative sizes and the margin / padding / inset /
/// border inline / block names).
const ROAD_PROPS: &[&str] = &[
    "transition", "transition-property", "transition-duration", "transition-timing-function", "transition-delay",
    "transition-behavior", "animation", "animation-name", "animation-duration", "animation-timing-function",
    "animation-delay", "animation-iteration-count", "animation-direction", "animation-fill-mode", "animation-play-state",
    "inline-size", "block-size", "min-inline-size", "min-block-size", "max-inline-size", "max-block-size",
    "margin-inline", "margin-inline-start", "margin-inline-end", "margin-block", "margin-block-start", "margin-block-end",
    "padding-inline", "padding-inline-start", "padding-inline-end", "padding-block", "padding-block-start", "padding-block-end",
    "inset-inline", "inset-inline-start", "inset-inline-end", "inset-block", "inset-block-start", "inset-block-end",
    "border-inline", "border-inline-width", "border-inline-style",
    "border-inline-start", "border-inline-start-width", "border-inline-start-style",
    "border-inline-end", "border-inline-end-width", "border-inline-end-style",
    "border-block", "border-block-width", "border-block-style",
    "border-block-start", "border-block-start-width", "border-block-start-style",
    "border-block-end", "border-block-end-width", "border-block-end-style",
];


thread_local! {
    /// Viewport the cascade resolves `vh`/`vw` against. Set by the layout
    /// builder and the cascade entry point; both know the real size.
    static VIEWPORT: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((800.0, 600.0)) };
}

/// Records the viewport that viewport-relative units resolve against.
pub fn set_viewport(w: f32, h: f32) {
    VIEWPORT.with(|v| v.set((w.max(1.0), h.max(1.0))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_font_size_and_weight_parsing() {
        assert_eq!(parse_font_size("14px"), Some(14.0));
        assert_eq!(parse_font_size("1.5em"), Some(24.0));
        assert_eq!(parse_font_size("2rem"), Some(32.0));
        assert_eq!(parse_font_size("110%"), Some(17.6));
        assert_eq!(parse_font_size("medium"), Some(16.0));
        assert_eq!(parse_font_size("banana"), None);
        use crate::layout::FontWeight;
        assert_eq!(parse_font_weight("bold"), Some(FontWeight::Abs(700)));
        assert_eq!(parse_font_weight("400"), Some(FontWeight::Abs(400)));
        assert_eq!(parse_font_weight("650"), Some(FontWeight::Abs(650)));
        assert_eq!(parse_font_weight("bolder"), Some(FontWeight::Bolder));
        assert_eq!(FontWeight::Bolder.resolve(400), 700);
        assert_eq!(FontWeight::Bolder.resolve(700), 900);
        assert_eq!(FontWeight::Lighter.resolve(700), 400);
        assert_eq!(FontWeight::Lighter.resolve(400), 100);
        assert_eq!(parse_font_stretch("condensed"), Some(75));
        assert_eq!(parse_font_stretch("120%"), Some(120));
        assert!(is_neutral_keyword("transparent"));
        assert!(is_neutral_keyword("Inherit"));
        assert!(!is_neutral_keyword("red"));
    }

    #[test]
    fn test_color_functions() {
        assert_eq!(parse_color_str("rgb(10, 20, 30)"), Some((10, 20, 30)));
        assert_eq!(parse_color_str("rgba(10, 20, 30, 0.5)"), Some((10, 20, 30)));
        assert_eq!(parse_color_str("rgba(10, 20, 30, 0)"), None);
        assert_eq!(parse_color_str("#abc"), Some((170, 187, 204)));
        assert_eq!(parse_color_str("#336699"), Some((51, 102, 153)));
    }

    /// Colour of the element with `id` after applying `css` to `html`.
    fn color_of(html: &str, css: &str, id: &str) -> Option<(u8, u8, u8)> {
        let mut tree = crate::layout::compute_layout(&crate::dom::parse_html(html));
        apply_css(&mut tree, css);
        for (node_id, dom_node) in &tree.node_map {
            let Some(el) = dom_node.as_element() else { continue };
            if el.attributes.borrow().get("id") == Some(id) {
                return tree.paint_map.get(node_id).and_then(|p| p.color);
            }
        }
        None
    }

    const LOWER_HTML: &str = r#"<html><body>
        <div id="a" class="x"><span id="s">s</span></div>
        <p id="b" class="y">y</p>
        <input id="i" required>
    </body></html>"#;

    /// Escaped punctuation is part of an identifier (CSS Syntax 3 §4.3.7): the
    /// whole `md:`/`lg:` utility layer of a utility-CSS page keys and matches
    /// on the class string the DOM actually carries.
    #[test]
    fn test_escaped_utility_classes() {
        let html = r#"<html><body><div id="a" class="md:block w-1/2 h-[5.75rem]">x</div></body></html>"#;
        for sel in [r".md\:block", r".w-1\/2", r".h-\[5\.75rem\]", r"body .md\:block", r".md\3a block"] {
            let css = format!("{sel} {{ color: rgb(1, 2, 3); }}");
            assert_eq!(color_of(html, &css, "a"), Some((1, 2, 3)), "{sel}");
        }
    }

    /// Selectors 4 through css_core (AETHERSTYLE): `:is()`/`:where()`, `:not()`
    /// with a list, `:has()`, form states. (The legacy `:-webkit-any()` that
    /// the old lowering rewrote is not a css_core pseudo-class: owed.)
    #[test]
    fn test_selectors4_match() {
        for sel in ["body :is(.x, .y)", "body :where(.x, .y)"] {
            let css = format!("{sel} {{ color: rgb(1, 2, 3); }}");
            assert_eq!(color_of(LOWER_HTML, &css, "a"), Some((1, 2, 3)), "{sel}");
            assert_eq!(color_of(LOWER_HTML, &css, "b"), Some((1, 2, 3)), "{sel}");
        }
        assert_eq!(color_of(LOWER_HTML, "p:is(.y, .z) { color: rgb(4, 5, 6); }", "b"), Some((4, 5, 6)));
        assert_eq!(color_of(LOWER_HTML, "body :is(.x > span) { color: rgb(7, 8, 9); }", "s"), Some((7, 8, 9)));
        assert_eq!(color_of(LOWER_HTML, "div.x:is(body > div) { color: rgb(7, 8, 9); }", "a"), Some((7, 8, 9)));
        assert_eq!(color_of(LOWER_HTML, ".x:not(.q, .r) { color: rgb(1, 2, 3); }", "a"), Some((1, 2, 3)));
        assert_eq!(color_of(LOWER_HTML, ".x:not(.q, .x) { color: rgb(1, 2, 3); }", "a"), None);
        assert_eq!(color_of(LOWER_HTML, ".x:not(:focus-visible) { color: rgb(4, 5, 6); }", "a"), Some((4, 5, 6)));
        assert_eq!(color_of(LOWER_HTML, ".x:has(> span) { color: rgb(4, 5, 6); }", "a"), Some((4, 5, 6)));
        assert_eq!(color_of(LOWER_HTML, ".y:has(> span) { color: rgb(4, 5, 6); }", "b"), None);
        assert_eq!(color_of(LOWER_HTML, "input:required { color: rgb(1, 2, 3); }", "i"), Some((1, 2, 3)));
        assert_eq!(color_of(LOWER_HTML, "input:optional { color: rgb(1, 2, 3); }", "i"), None);
        assert_eq!(color_of(LOWER_HTML, "input:placeholder-shown { color: rgb(1, 2, 3); }", "i"), None);
        assert_eq!(color_of(LOWER_HTML, ":lang(en) { color: rgb(1, 2, 3); }", "a"), None);
        assert_eq!(color_of(LOWER_HTML, ".x:focus-within { color: rgb(1, 2, 3); }", "a"), None);
    }

    /// Specificity is the spec's (Selectors 4 §17): `:where()` weighs nothing,
    /// `:is()`/`:not()`/`:has()` weigh their most specific argument.
    #[test]
    fn test_selectors4_specificity() {
        let css = "#a:where(.x) { color: rgb(1, 1, 1); } .x.x { color: rgb(2, 2, 2); }";
        assert_eq!(color_of(LOWER_HTML, css, "a"), Some((1, 1, 1)));
        let css = ".y:is(.y) { color: rgb(1, 1, 1); } .y.y { color: rgb(2, 2, 2); }";
        assert_eq!(color_of(LOWER_HTML, css, "b"), Some((2, 2, 2)));
        // `:is(#b, p)` weighs (1,0,0) even when it matches through `p`
        let css = "p:is(#zz, p) { color: rgb(1, 1, 1); } p.y.y { color: rgb(2, 2, 2); }";
        assert_eq!(color_of(LOWER_HTML, css, "b"), Some((1, 1, 1)));
        let css = ":where(#b) { color: rgb(1, 1, 1); } p { color: rgb(2, 2, 2); }";
        assert_eq!(color_of(LOWER_HTML, css, "b"), Some((2, 2, 2)));
    }

    /// A selector list with an INVALID member is an invalid selector, and the
    /// whole style rule is dropped (Selectors 4 §4.1, what Chromium does); a
    /// member that is valid but does not match the element (`::before`,
    /// `:focus-visible`) leaves its siblings alone. AETHERGEN (SR71): `.x::before`
    /// styles a generated box — the first child of `#a`'s box, carrying the rule's
    /// colour and the `content` text — and is no longer ledgered; a pseudo-element
    /// Aether generates no box for is ledgered by name.
    #[test]
    fn test_selector_list_validity() {
        crate::ledger::reset();
        let css = ".x::before, .y:focus-visible, .y { color: rgb(1, 2, 3); content: \"\\2713\"; } p::selection { color: red; }";
        assert_eq!(color_of(LOWER_HTML, css, "b"), Some((1, 2, 3)));
        assert_eq!(color_of(LOWER_HTML, css, "a"), None);
        let mut tree = crate::layout::compute_layout(&crate::dom::parse_html(LOWER_HTML));
        apply_css(&mut tree, css);
        let a = tree.node_map.iter().find(|(_, n)| n.as_element().is_some_and(|e| e.attributes.borrow().get("id") == Some("a"))).map(|(t, _)| *t).unwrap();
        let first = tree.taffy.children(a).unwrap()[0];
        let gbox = tree.node_map.get(&first).expect("the ::before box is a node of the tree");
        assert!(gbox.parent().is_none(), "a generated box is not in the DOM");
        assert_eq!(gbox.text_contents(), "\u{2713}");
        assert_eq!(tree.paint_map.get(&first).and_then(|p| p.color), Some((1, 2, 3)));
        let dump = format!("{:?}", crate::ledger::snapshot());
        assert!(!dump.contains("pseudo-element-rule:before"), "{dump}");
        assert!(!dump.contains("pseudo-element-rule:selection"), "{dump}"); // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): ::selection is styled, no longer ledgered
        let css = ".x:-moz-ui-invalid, .y { color: rgb(1, 2, 3); }";
        assert_eq!(color_of(LOWER_HTML, css, "b"), None, "an unknown pseudo-class invalidates the rule");
        let css = ".x:is(:-moz-ui-invalid, .x), .y { color: rgb(1, 2, 3); }";
        assert_eq!(color_of(LOWER_HTML, css, "a"), Some((1, 2, 3)), ":is() is forgiving");
    }

    /// Custom properties cascade and inherit per element (css-variables 1):
    /// element-scoped overrides, fallbacks, and cycles (guaranteed-invalid).
    #[test]
    fn test_custom_properties_per_element() {
        let html = r#"<html><body><div id="o" class="t"><p id="i">x</p></div><p id="p">y</p>
            <p id="c" class="cyc">z</p></body></html>"#;
        let css = r#"
            :root { --fg: rgb(1, 2, 3); }
            .t { --fg: rgb(9, 8, 7); }
            p { color: var(--fg); }
            .cyc { --a: var(--b); --b: var(--a); color: var(--a, rgb(5, 5, 5)); }
            #o { color: var(--missing, rgb(4, 4, 4)); }
        "#;
        assert_eq!(color_of(html, css, "p"), Some((1, 2, 3)));
        assert_eq!(color_of(html, css, "i"), Some((9, 8, 7)), "inherited from the scoped override");
        assert_eq!(color_of(html, css, "c"), Some((5, 5, 5)), "a cycle falls back");
        assert_eq!(color_of(html, css, "o"), Some((4, 4, 4)));
    }

    /// `@media` is Media Queries 4 (css_core) against Aether's viewport.
    #[test]
    fn test_media_queries() {
        let html = r#"<html><body><p id="p">y</p></body></html>"#;
        let at = |q: &str, w: f32| {
            let mut tree = crate::layout::compute_layout_sized(&crate::dom::parse_html(html), w, 600.0);
            apply_css(&mut tree, &format!("@media {q} {{ p {{ color: rgb(1, 2, 3); }} }}"));
            tree.node_map.iter().any(|(id, n)| {
                n.as_element().is_some_and(|e| e.attributes.borrow().get("id") == Some("p"))
                    && tree.paint_map.get(id).and_then(|p| p.color) == Some((1, 2, 3))
            })
        };
        assert!(at("screen", 800.0));
        assert!(!at("print", 800.0));
        assert!(at("screen and (min-width: 600px)", 800.0));
        assert!(!at("screen and (min-width: 1200px)", 800.0));
        assert!(at("screen and (min-width: 1200px)", 1280.0));
        assert!(at("(max-width: 900px)", 800.0));
        assert!(at("print, screen", 800.0));
        assert!(!at("(prefers-reduced-motion: reduce)", 800.0));
        assert!(at("(prefers-color-scheme: light)", 800.0));
        assert!(!at("(prefers-color-scheme: dark)", 800.0));
        assert!(at("(hover: hover)", 800.0));
        assert!(at("(orientation: landscape)", 800.0));
        assert!(!at("not all", 800.0));
        assert!(at("not print", 800.0));
        assert!(at("(400px <= width < 900px)", 800.0));
        assert!(!at("(400px <= width < 900px)", 1000.0));
        assert!(at("(width >= 40em)", 800.0));
    }

    #[test]
    fn test_viewport_units() {
        set_viewport(1000.0, 500.0);
        assert_eq!(parse_px("100vh"), Some(500.0));
        assert_eq!(parse_px("50vw"), Some(500.0));
        assert_eq!(parse_px("100dvh"), Some(500.0));
        assert_eq!(parse_px("100svh"), Some(500.0));
        assert_eq!(parse_px("100vmin"), Some(500.0));
        assert_eq!(parse_px("100vmax"), Some(1000.0));
        assert_eq!(eval_length("calc(100vh - 64px)", None), Some(436.0));
        // Units that merely contain "vw"/"vh" letters must not be misread.
        assert_eq!(parse_px("2rem"), Some(32.0));
        assert_eq!(parse_px("10px"), Some(10.0));
        set_viewport(800.0, 600.0);
    }


}

// ---- AETHERCSSOMFONTSIZEREL (LEDGER SR819): getComputedStyle's fontSize is the used size (named tail block) ----

/// AETHERCSSOMFONTSIZEREL (SR819): the computed `font-size` is the size the element is laid out and painted at:
/// `PaintStyle::used_font_size`, which layout_core's prepass writes per element from `computed_font_size` (em, %,
/// smaller / larger, rem and `font: inherit`'s parent-relative road against the parent's used size) and the painter
/// reads. `computed_report` passes the node's paint record from the same flushed tree, so nothing is recomputed; an
/// element without a laid-out record (no box) keeps the report's specified / tag-default chain.
fn font_size_used(paint: &crate::layout::PaintStyle, specified: f32) -> f32 {
    paint.used_font_size.unwrap_or(specified)
}

// ---- AETHERCSSOMLINEHEIGHTUSED (LEDGER SR824): getComputedStyle's lineHeight is the used px (named tail block) ----

/// AETHERCSSOMLINEHEIGHTUSED (SR824): the resolved `line-height` (CSSOM: `normal` if the computed value is `normal`,
/// else the used value). `mult` is the inherited `PaintStyle::line_height` in layout_core's sign encoding (css.rs
/// `line-height` arm: > 0 a <number>, < 0 -(px) for a length / %, 0 `normal`, LINE_HEIGHT_ZERO an author 0 that reads 0px, SR843); em and % were already replayed against
/// the element's own used font by `reresolve_font_relative`. `None` is the keyword `normal`; otherwise the px the line
/// box takes: the layout's own resolver `Fonts::line_height` over SR819's used font size.
fn line_height_used(paint: &crate::layout::PaintStyle, mult: f32, specified: f32, sel: layout_core::FontSel) -> Option<f32> {
    if mult == 0.0 {
        return None;
    }
    Some(line_height_used_px(paint, mult, specified, sel))
}

// ---- AETHERCSSOMINHERITEDRESTREPORT (LEDGER SR842): the report's white-space / list-style-type keywords (named tail block) ----

/// AETHERCSSOMINHERITEDRESTREPORT (SR842): a `PaintStyle::white_space` code as its keyword (the inverse of layout_core's
/// `white-space` arm: 0 normal, 1 nowrap, 2 pre, 3 pre-wrap, 4 pre-line, 5 break-spaces).
fn white_space_word(c: u8) -> &'static str {
    match c {
        1 => "nowrap",
        2 => "pre",
        3 => "pre-wrap",
        4 => "pre-line",
        5 => "break-spaces",
        _ => "normal",
    }
}

/// AETHERCSSOMINHERITEDRESTREPORT (SR842): a `PaintStyle::list_style` code as its keyword (the inverse of layout_core's
/// `counter_style_code`; the `-latin` aliases serialize as their `-alpha` names).
fn list_style_word(c: u8) -> &'static str {
    match c {
        0 => "none",
        2 => "circle",
        3 => "square",
        4 => "decimal",
        5 => "lower-alpha",
        6 => "upper-alpha",
        7 => "lower-roman",
        8 => "upper-roman",
        9 => "decimal-leading-zero",
        10 => "lower-greek",
        _ => "disc",
    }
}

// ---- AETHERCOLORSCHEMEMETA (LEDGER SR1047): `<meta name="color-scheme">` as a UA-origin root declaration (named tail block) ----

/// AETHERCOLORSCHEMEMETA (SR1047): the UA sheet of one cascade: [`UA_SHEET`], plus `:root { color-scheme: <v> }` when the
/// document's head carries a valid `<meta name="color-scheme">` (HTML §4.2.5.5; css-color-adjust-1 §3.1). The rule sits at
/// the UA origin, so an author `color-scheme` on the root still wins. `<v>` is rebuilt from the parsed bits, never the
/// page's text, so the content cannot inject a rule.
fn ua_sheet_meta(layout_tree: &LayoutTree) -> std::borrow::Cow<'static, str> {
    let Some(bits) = meta_color_scheme(layout_tree) else { return std::borrow::Cow::Borrowed(UA_SHEET) };
    let v = match bits & 3 {
        0 => "normal",
        1 => "light",
        2 => "dark",
        _ => "light dark",
    };
    std::borrow::Cow::Owned(format!("{UA_SHEET}\n:root {{ color-scheme: {v} }}\n"))
}

/// AETHERCOLORSCHEMEMETA (SR1047): the page's supported colour schemes: the first `<meta>` child of the document's
/// `<head>` whose `name` is `color-scheme` (ASCII case-insensitive) and whose `content` SR1031's `parse_color_scheme`
/// accepts, as its bits; read from the DOM at each cascade (no stored copy to go stale).
fn meta_color_scheme(layout_tree: &LayoutTree) -> Option<u8> {
    let (_, any) = layout_tree.node_map.iter().next()?;
    any.with_doc(|d, _| {
        let root = html_core::Document::ROOT;
        let html = d.children(root).find(|c| d.element(*c).is_some_and(|e| e.is_html("html")))?;
        let head = d.children(html).find(|c| d.element(*c).is_some_and(|e| e.is_html("head")))?;
        d.children(head).find_map(|c| {
            let e = d.element(c).filter(|e| e.is_html("meta"))?;
            if !e.attr("name").is_some_and(|n| n.trim().eq_ignore_ascii_case("color-scheme")) {
                return None;
            }
            layout_core::css::parse_color_scheme(e.attr("content")?)
        })
    })
}

// ---- AETHERCSSOMCOLUMNSREST (LEDGER SR1036): white-space's two css-text-4 longhands from the one code (named tail block) ----

use layout_core::css::white_space_longhands; // SR1036's code -> (white-space-collapse, text-wrap-mode) table, lifted to layout_core by SR1044 (one table for the arms, the resolve and these columns)

// ---- AETHERCSSOMUNICODEBIDI (LEDGER SR1008): the report's unicode-bidi keyword, the 22nd column (named tail block) ----

/// AETHERCSSOMUNICODEBIDI (SR1008): a `PaintStyle::unicode_bidi` code as its keyword (the inverse of layout_core's
/// `unicode_bidi_code`: 0 normal, 1 embed, 2 isolate, 3 bidi-override, 4 isolate-override, 5 plaintext).
fn unicode_bidi_word(c: u8) -> &'static str {
    match c {
        1 => "embed",
        2 => "isolate",
        3 => "bidi-override",
        4 => "isolate-override",
        5 => "plaintext",
        _ => "normal",
    }
}

// ---- AETHERCSSSUPPORTSLIST (LEDGER SR1039): @supports reads layout_core's parse lists (named tail block) ----

#[cfg(test)]
mod supports_list_tests {
    use super::{apply_declaration, property_supported, SpecifiedStyle, ROAD_PROPS};
    use layout_core::css::{ALL_LONGHANDS, ALL_SKIPPED};

    /// AETHERCSSSUPPORTSLIST (SR1039): names the hand-kept list lacked now answer true (SR1018, SR1014, SR1016, SR1021,
    /// the logical border road, a vendor alias, the anim road).
    #[test]
    fn supports_gains() {
        for p in [
            "text-decoration-color", "border-top-color", "border-left-color", "align-content", "direction", "all",
            "opacity", "z-index", "box-shadow", "float", "border-inline-start-width", "-webkit-transform",
            "-webkit-filter", "-moz-box-sizing", "transition", "animation-name",
        ] {
            assert!(property_supported(p), "@supports ({p}: ..) answers true");
        }
    }

    /// AETHERCSSSUPPORTSLIST (SR1039): an unknown name, a vendor spelling the alias arm does not take
    /// (`-webkit-text-decoration-color`: AETHER-CSS-VENDOR-ALIAS-TEXT-DECORATION-COLOR owed), and the old
    /// `-webkit-box-*` flexbox answer false.
    #[test]
    fn supports_rejects() {
        for p in ["bogus-prop", "-webkit-text-decoration-color", "-webkit-box-flex", "text-decoration-thickness-x"] {
            assert!(!property_supported(p), "@supports ({p}: ..) answers false");
        }
    }

    /// AETHERCSSSUPPORTSLIST (SR1039): every name of SR1021's two lists (every arm) answers true.
    #[test]
    fn supports_list_reads_parse_lists() {
        assert!(ALL_LONGHANDS.len() > 140 && ALL_SKIPPED.len() > 50, "the lists are SR1021's");
        for p in ALL_LONGHANDS.iter().chain(ALL_SKIPPED.iter()).chain(ROAD_PROPS.iter()) {
            assert!(property_supported(p), "listed {p:?} answers true");
        }
    }

    /// AETHERCSSSUPPORTSLIST (SR1039): the drift pin through the parser itself: no name @supports answers true for
    /// reaches layout_core's unknown-property record (`property:<name>`); armed by `bogus-prop`, which does.
    #[test]
    fn supports_never_lies() {
        let unknown = |p: &str| -> bool {
            crate::ledger::reset();
            let mut s = SpecifiedStyle::default();
            apply_declaration(p, "1px", &mut s);
            crate::ledger::snapshot().contains(crate::ledger::ApiCategory::Css, &format!("property:{p}"))
        };
        assert!(unknown("bogus-prop"), "armed: an unknown name records property:");
        let aliases = ["-webkit-transform", "-webkit-filter", "-moz-box-sizing", "-webkit-box-decoration-break"];
        for p in ALL_LONGHANDS.iter().chain(ALL_SKIPPED.iter()).chain(ROAD_PROPS.iter()).chain(aliases.iter()) {
            assert!(property_supported(p), "{p:?} answers true");
            assert!(!unknown(*p), "@supports answers true for {p:?} but the parser records it unknown");
        }
        crate::ledger::reset();
    }
}

// ---- AETHERCSSSUPPORTSVALUE (LEDGER SR1048): @supports checks the whole declaration, the value through layout_core's parse road (named tail block) ----

thread_local! {
    /// AETHERCSSSUPPORTSVALUE (SR1048): set when a `@supports` probe's declaration recorded a coverage note (dropped).
    static SUPPORTS_DROPPED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// AETHERCSSSUPPORTSVALUE (SR1048): the probe's sink: this thread's [`SUPPORTS_DROPPED`] (never the page's ledger).
#[derive(Clone, Copy, Debug, Default)]
struct SupportsProbe;

impl layout_core::css::ProbeSink for SupportsProbe {
    fn reset() {
        SUPPORTS_DROPPED.with(|f| f.set(false));
    }
    fn mark() {
        SUPPORTS_DROPPED.with(|f| f.set(true));
    }
    fn marked() -> bool {
        SUPPORTS_DROPPED.with(|f| f.get())
    }
}

/// AETHERCSSSUPPORTSVALUE (SR1048): css-conditional-3 §6.1 `@supports (name: value)` — the name is one this engine
/// parses ([`property_supported`], SR1039) AND the value parses (`layout_core::css::declaration_parses` under the
/// engine's own hooks): `(display: ruby)` is false, so a page's `not (display: ruby)` fallback applies (grid answers true, SR1264).
fn declaration_supported(name: &str, value: &[css_core::CV]) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("--") || property_supported(&name)
        && layout_core::css::declaration_parses::<AetherHost, SupportsProbe>(&name, &value_text(value), &parse_cx())
}

#[cfg(test)]
mod supports_value_tests {
    use super::{apply_declaration, declaration_supported, SpecifiedStyle};

    fn sup(name: &str, value: &str) -> bool {
        declaration_supported(name, &css_core::parser::parse_component_values(value))
    }

    /// AETHERCSSSUPPORTSVALUE (SR1048): the values Aether parses answer true (Chromium: true).
    #[test]
    fn supports_value_parsed_true() {
        for (n, v) in [
            ("display", "flex"), ("color", "red"), ("width", "10px"), ("color", "inherit"), ("display", "inherit"),
            ("text-decoration-color", "red"), ("clear", "left"), ("color", "var(--x)"), ("-moz-box-sizing", "border-box"), ("display", "grid"), ("display", "inline-grid"), ("DISPLAY", "grid"), // SR1264: grid lays out
        ] {
            assert!(sup(n, v), "@supports ({n}: {v}) answers true");
        }
    }

    /// AETHERCSSSUPPORTSVALUE (SR1048): a value Aether drops answers false (`display: ruby`: Aether lays out no ruby;
    /// `display: grid` answers true since AETHERLAYOUTGRID SR1264), as does a bad colour and an unknown name.
    #[test]
    fn supports_value_dropped_false() {
        for (n, v) in [("display", "ruby"), ("color", "bogus"), ("bogus", "1"), ("DISPLAY", "ruby")] {
            assert!(!sup(n, v), "@supports ({n}: {v}) answers false");
        }
    }

    /// AETHERCSSSUPPORTSVALUE (SR1048): `width: fit-content` as Aether parses it (AETHERFIT SR189: a sizing keyword).
    #[test]
    fn supports_value_fit_content_pin() {
        assert!(sup("width", "fit-content"), "@supports (width: fit-content) answers true");
    }

    /// AETHERCSSSUPPORTSVALUE (SR1048): the probe never writes the page's ledger; armed: the engine's own
    /// `apply_declaration` records `display:ruby` (grid lays out since SR1264).
    #[test]
    fn supports_value_probe_leaves_ledger() {
        crate::ledger::reset();
        assert!(!sup("display", "ruby"));
        assert!(!crate::ledger::snapshot().contains(crate::ledger::ApiCategory::Css, "display:ruby"), "the probe recorded nothing");
        let mut s = SpecifiedStyle::default();
        apply_declaration("display", "ruby", &mut s);
        assert!(crate::ledger::snapshot().contains(crate::ledger::ApiCategory::Css, "display:ruby"), "armed: the engine records it");
        crate::ledger::reset();
    }
}

// ---- AETHERCSSOMLINEHEIGHTNORMALPX (LEDGER SR1063): the used line-height px, `normal` included (named tail block) ----

/// AETHERCSSOMLINEHEIGHTNORMALPX (SR1063): the px the line box takes for the element, `normal` included: the layout's
/// own resolver `Fonts::line_height` over SR819's used font size (mult 0 = `normal` = the face's ascent + descent + line
/// gap, `fonts::line_height`; no second metrics fn). THE resolver: [`line_height_used`] routes its non-`normal` road
/// through it and only adds the keyword gate. Chromium note: `getComputedStyle(el).lineHeight` stays the keyword
/// `normal` for a computed `normal` (CSSOM resolved values: line-height resolves to the used value only when it is not
/// `normal`), so the report keeps calling `line_height_used`; this fn is for a reader that needs the number.
pub(crate) fn line_height_used_px(paint: &crate::layout::PaintStyle, mult: f32, specified: f32, sel: layout_core::FontSel) -> f32 {
    layout_core::Fonts::line_height(&crate::layout::HostFonts, sel, font_size_used(paint, specified), mult)
}

// ---- AETHERCSSOMBOXSIDECOLUMNS (LEDGER SR1096): one side of a taffy Rect by index, for computed_report's box-side columns (named tail block) ----

/// AETHERCSSOMBOXSIDECOLUMNS (SR1096): side `i` of `r` in CSS order (0 top, 1 right, 2 bottom, 3 left), so
/// [`computed_report`] reads margin / padding for every side through one expression.
fn rect_side<T: Copy>(r: &taffy::geometry::Rect<T>, i: usize) -> T {
    [r.top, r.right, r.bottom, r.left][i]
}

// ---- AETHERCSSOMBORDERSIDEALPHAREAD (LEDGER SR1115): the report's colour columns serialize alpha (named tail block) ----

/// AETHERCSSOMBORDERSIDEALPHAREAD (SR1115): [`computed_report`]'s ONE colour serializer: `c` at alpha `a` through
/// css_core's [`css_core::color::Rgba::serialize`] (the tree's one: `rgb(r, g, b)` at a >= 1, else `rgba(r, g, b, a)` with
/// a through 8 bits as the shortest round-tripping decimal), so a half-alpha border side reads `rgba(255, 0, 0, 0.5)`.
fn rgba(c: (u8, u8, u8), a: f32) -> String {
    css_core::color::Rgba { r: c.0 as f64, g: c.1 as f64, b: c.2 as f64, a: a as f64 }.serialize()
}

// ---- AETHERCSSOMINSETFONTRELATIVE (LEDGER SR1133): a font-relative inset re-resolved at the element's font for the report (named tail block) ----

/// AETHERCSSOMINSETFONTRELATIVE (SR1133): the cascade parses `top: 1em` at the 16px basis, so [`computed_report`]'s inset
/// column read `16px` under any font. This replays the node's LAST recorded declaration for `side` (the longhand or the
/// `inset` shorthand, `PaintStyle::font_rel` in cascade order) through layout_core's own `reapply_declarations` (the
/// replay `reresolve_font_relative` runs) at the element's used font `fs` and the root's `root_fs`; ex / ch at fs/2
/// (owed AETHER-CSSOM-FONT-RELATIVE-EX-CH). `None` when that declaration is not font-relative: the spec road reads it.
fn inset_font_rel(paint: &crate::layout::PaintStyle, side: usize, fs: f32, root_fs: f32) -> Option<LengthPercentageAuto> {
    let last = paint.font_rel.as_ref()?.iter().rev().find(|(p, _)| p == ["top", "right", "bottom", "left"][side] || p == "inset")?;
    if !layout_core::css::is_font_relative(&last.1) {
        return None;
    }
    let cx = ParseCx { viewport: parse_cx().viewport, font: (fs, root_fs, fs * 0.5, fs * 0.5), container: (None, None), ..ParseCx::default() }; // AETHERTEXTINDENTFIRSTLINE (SR1282): the default lh basis
    let s: SpecifiedStyle = layout_core::css::reapply_declarations(std::slice::from_ref(last), &cx);
    [s.inset_top, s.inset_right, s.inset_bottom, s.inset_left][side]
}

// ---- AETHERCSSOMTEXTDECORATIONLINECOLUMNMULTI (LEDGER SR1121): the text-decoration-line column's words from the element's own line bools (named tail block) ----

/// AETHERCSSOMTEXTDECORATIONLINECOLUMNMULTI (SR1121): the computed text-decoration-line in css-text-decor-3 §2.1 canonical
/// order (`underline` then `line-through`, `none` when neither), from the element's OWN lines (not the propagated paint).
/// AETHERCSSTEXTDECORATIONOVERLINE (SR1128): Chromium's order `underline overline line-through` (the §2.1 grammar order).
fn decoration_line_words(underline: bool, overline: bool, line_through: bool) -> String {
    let w: Vec<&str> = [(underline, "underline"), (overline, "overline"), (line_through, "line-through")].into_iter().filter(|p| p.0).map(|p| p.1).collect();
    if w.is_empty() { "none".to_string() } else { w.join(" ") }
}

// ---- AETHERPAGESCROLLPERDOCUMENT (LEDGER SR1190): page scroll and script scrolls keyed by document (named tail block) ----

/// AETHERPAGESCROLLPERDOCUMENT (SR1190): the page scroll of `tree`'s own document (its engine's last tick); a document no
/// engine scrolls (an iframe snapshot's fresh arena) reads (0, 0).
fn page_scroll_of(tree: &LayoutTree) -> (f32, f32) {
    let Some(d) = tree.node_map.values().next().and_then(crate::layout::doc_key) else { return (0.0, 0.0) };
    PAGE_SCROLL.with(|p| p.borrow().iter().find(|e| e.0 == d).map(|e| e.1)).unwrap_or((0.0, 0.0))
}

/// AETHERPAGESCROLLPERDOCUMENT (SR1190): dead documents' page scrolls go (`layout::doc_key`'s sweep).
pub(crate) fn forget_page_scroll(dead: &[usize]) {
    PAGE_SCROLL.with(|p| p.borrow_mut().retain(|e| !dead.contains(&e.0))); forget_dead_cascades(dead); // AETHERENGINETHREADSTATEISOLATION (SR1198): and the cascade's stores
}

// ---- AETHERENGINETHREADSTATEISOLATION (LEDGER SR1198): the cascade's per-thread stores keyed by document (named tail block) ----

/// AETHERENGINETHREADSTATEISOLATION (SR1198): dead documents' change logs, style caches, cursor tables and box cascades go
/// (`layout::doc_key`'s sweep, through [`forget_page_scroll`]).
fn forget_dead_cascades(dead: &[usize]) {
    CHANGES.with(|c| c.borrow_mut().retain(|e| !dead.contains(&e.0)));
    STYLE_CACHE.with(|c| c.borrow_mut().retain(|e| !dead.contains(&e.0)));
    LAST_CURSORS.with(|c| c.borrow_mut().retain(|e| !dead.contains(&e.0)));
    LAST_CASCADE.with(|c| c.borrow_mut().retain(|e| !dead.contains(&e.0)));
    TOP_LAYER_PAINT.with(|c| c.borrow_mut().retain(|e| !dead.contains(&e.0))); HIGHLIGHT_PSEUDOS.with(|c| c.borrow_mut().retain(|e| !dead.contains(&e.0))); crate::layout::forget_contents(dead); // AETHERTOPLAYERCSSOMPERDOCUMENT (SR1233): and the top-layer paint lists; AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the highlight pseudos and contents sets
}

/// AETHERENGINETHREADSTATEISOLATION (SR1198): the documents each store holds — [CHANGES, STYLE_CACHE, LAST_CURSORS,
/// LAST_CASCADE] (the sweep test's reader).
#[cfg(test)]
pub(crate) fn thread_state_docs() -> [usize; 4] {
    [
        CHANGES.with(|c| c.borrow().len()),
        STYLE_CACHE.with(|c| c.borrow().len()),
        LAST_CURSORS.with(|c| c.borrow().len()),
        LAST_CASCADE.with(|c| c.borrow().len()),
    ]
}

// ---- AETHERCSSOMCSSSUPPORTS (LEDGER SR1170): CSS.supports' entry to the @supports oracle (named tail block) ----

/// AETHERCSSOMCSSSUPPORTS (SR1170): css-conditional-3 §7 `CSS.supports()` over the ONE oracle @supports uses
/// ([`declaration_supported`]; no second list). `value` Some: the two-argument form, `property: value` (a value ending
/// `!important` is not the property's grammar: false). None: `property` is conditionText, parsed and evaluated as a
/// `<supports-condition>` (css_core `supports_condition`, `selector()` included, the cascade's own closure), else the
/// same text wrapped in parentheses (a bare declaration); an unparsable text is false.
pub(crate) fn css_supports(property: &str, value: Option<&str>) -> bool {
    let decl = |d: &css_core::parser::Declaration| declaration_supported(&d.name, &d.value);
    let Some(value) = value else {
        let ns = css_core::selectors::Namespaces::default();
        let eval = |t: &str| {
            css_core::stylesheet::supports_condition(&css_core::parser::parse_component_values(t)).is_some_and(|c| c.evaluate(&ns, &decl))
        };
        return eval(property) || eval(&format!("({property})"));
    };
    let cvs = css_core::parser::parse_component_values(value);
    let w: Vec<&css_core::CV> = cvs.iter().filter(|c| !c.is_whitespace()).collect();
    let important = w.len() >= 2
        && w[w.len() - 2].is_delim('!')
        && matches!(w[w.len() - 1].ident(), Some(i) if i.eq_ignore_ascii_case("important"));
    !important && declaration_supported(property, &cvs)
}

// ---- AETHERCSSOMGAPCOLUMNS (LEDGER SR1181): row-gap / column-gap report columns (named tail block) ----

/// AETHERCSSOMGAPCOLUMNS (SR1181): the box's taffy gap for `axis` (0 row-gap = `gap.height`, 1 column-gap = `gap.width`),
/// or `None` for the computed keyword `normal` (css-align-3 §8.1; Chromium reads `normal` by default on every element).
/// SR1077 stores a declared `normal` as an explicit 0, so the keyword fact is read where it lives: the row axis from
/// `SpecifiedStyle::row_gap_normal`, the column axis from SR1016's `PaintStyle::col_gap` (`Some(None)` = an explicit
/// `normal`; a zero LENGTH only, so a later `0%` reads its percent). Undeclared (`None` in the cascade) is `normal`.
fn gap_column(spec: Option<&SpecifiedStyle>, st: Option<&taffy::Style>, paint: &crate::layout::PaintStyle, axis: usize) -> Option<LengthPercentage> {
    let (spec, st) = (spec?, st?);
    let v = if paint.flex_container == Some(true) { if axis == 0 { st.gap.height } else { st.gap.width } } else if axis == 0 { spec.row_gap.unwrap_or(st.gap.height) } else { spec.column_gap.unwrap_or(st.gap.width) }; // AETHERLAYOUTGAPBREAKFIXES (SR1277): a non-flex / non-grid box keeps its declared gap out of taffy
    let zero_len = matches!(v.expand(), taffy::style::ExpandedLengthPercentage::Length(l) if l == 0.0);
    let normal = if axis == 0 { spec.row_gap.is_none() || spec.row_gap_normal == Some(true) } else { spec.column_gap.is_none() || (zero_len && paint.col_gap == Some(None)) };
    (!normal).then_some(v)
}

// ---- AETHERCSSOMMARGINAUTORESOLVED (LEDGER SR1180): margin columns read the used px from the box's layout (named tail block) ----

/// AETHERCSSOMMARGINAUTORESOLVED (SR1180): cssom-1 §9: margin-* is a resolved-value-is-used-value property when the element
/// has a box, so [`computed_report`]'s margin side `i` (0 top, 1 right, 2 bottom, 3 left) reads the used px. Blink's rule
/// decides when: a fixed length, an element without a box (itself or a taffy ancestor `display: none`) and an inline-level
/// box keep the specified value (`None`: `auto` / `10%`). taffy's `Layout.margin` holds the used margins (cross / main axis
/// auto margins of Aether's flex columns, blockwidth's placeholder roads, abspos §10.3.7 / §10.6.4), so a horizontal side,
/// an absolutely positioned box and a box whose parent is not block flow read it; a VERTICAL side in block flow does not,
/// because layout_core's collapse pass rewrites it to the collapsed length for the run: there `auto` is 0 (CSS 2.2 §10.6.3)
/// and a percentage resolves against the parent's content-box width (calc keeps the specified road).
fn margin_used(tree: &LayoutTree, tid: taffy::NodeId, st: &taffy::style::Style, i: usize) -> Option<f32> {
    use taffy::style::ExpandedLengthPercentageAuto as E;
    let v = rect_side(&st.margin, i).expand();
    if matches!(v, E::Length(_)) || !box_used(tree, tid) {
        return None;
    }
    let parent = tree.taffy.parent(tid);
    let block_flow = i % 2 == 0
        && st.position != taffy::style::Position::Absolute
        && parent.and_then(|p| tree.taffy.style(p).ok()).is_some_and(|p| p.display == Display::Flex && p.flex_direction == FlexDirection::Column)
        && parent.and_then(|p| tree.paint_map.get(&p)).and_then(|p| p.flex_container) != Some(true);
    if !block_flow {
        return Some(rect_side(&tree.taffy.layout(tid).ok()?.margin, i));
    }
    match v {
        E::Auto => Some(0.0),
        E::Percent(p) => {
            let l = tree.taffy.layout(parent?).ok()?;
            Some(p * (l.size.width - l.padding.left - l.padding.right - l.border.left - l.border.right).max(0.0))
        }
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

// ---- AETHERCSSOMPADDINGPERCENTRESOLVED (LEDGER SR1187): padding / inset columns read the used px from the box's layout (named tail block) ----

/// AETHERCSSOMPADDINGPERCENTRESOLVED (SR1187): Blink's "has a used value" gate, ONE for [`margin_used`], [`padding_used`]
/// and [`inset_used`]: the box is block-level (an inline-level box keeps the computed value) and neither it nor a taffy
/// ancestor is `display: none` (an element without a box keeps the computed value).
pub(crate) fn box_used(tree: &LayoutTree, tid: taffy::NodeId) -> bool {
    if !layout_core::is_block_level(tree, tid) {
        return false;
    }
    !in_display_none(tree, tid) // AETHERANIMATIONDISPLAYNONESUBTREE (SR1230): the ancestor walk is its own fn (tail), unchanged
}

/// AETHERCSSOMPADDINGPERCENTRESOLVED (SR1187): cssom-1 §9: padding-* is a resolved-value-is-used-value property, so
/// [`computed_report`]'s padding side `i` of a box ([`box_used`]) reads taffy's `Layout.padding` (a percentage resolved
/// against the containing block width); a fixed length keeps the specified road (`None`).
fn padding_used(tree: &LayoutTree, tid: taffy::NodeId, st: &taffy::style::Style, i: usize) -> Option<f32> {
    if matches!(rect_side(&st.padding, i).expand(), taffy::style::ExpandedLengthPercentage::Length(_)) || !box_used(tree, tid) {
        return None;
    }
    Some(rect_side(&tree.taffy.layout(tid).ok()?.padding, i))
}

/// AETHERCSSOMPADDINGPERCENTRESOLVED (SR1187): Blink's ValueForPositionOffset for inset side `i` (0 top, 1 right, 2 bottom,
/// 3 left) of a POSITIONED box ([`box_used`], position_kind 1..=4); `ins(k)` is the computed side k (the SR1127 / SR1133
/// road). A specified length keeps itself (`None`); a percentage resolves against the containing block (relative / sticky:
/// the parent's content box; absolute: layout_core's [`layout_core::abs_containing_block`], or the parent's padding box
/// when the parent is it; fixed: the viewport); `auto` on a relative box is 0, or the negated opposite side; `auto` on an
/// absolute / fixed box is the used offset of its margin box from the containing block's padding edge
/// ([`layout_core::chain_origin`]); a sticky `auto`, a calc and a static box keep the computed value.
fn inset_used(tree: &LayoutTree, tid: taffy::NodeId, i: usize, ins: &dyn Fn(usize) -> Option<LengthPercentageAuto>) -> Option<f32> {
    use taffy::style::ExpandedLengthPercentageAuto as E;
    let kind = tree.paint_map.get(&tid).and_then(|p| p.position_kind).filter(|k| (1..=4).contains(k))?;
    let parent = tree.taffy.parent(tid).filter(|_| box_used(tree, tid))?;
    let (l, pl) = (tree.taffy.layout(tid).ok()?, tree.taffy.layout(parent).ok()?);
    let abs = kind == 2 || kind == 3;
    let (cx, cy, cw, ch) = if kind == 3 {
        (0.0, 0.0, tree.viewport.0, tree.viewport.1)
    } else if abs {
        layout_core::abs_containing_block(tree, parent).unwrap_or_else(|| {
            let (x, y) = layout_core::chain_origin(tree, parent);
            (x + pl.border.left, y + pl.border.top, pl.size.width - pl.border.left - pl.border.right - pl.scrollbar_size.width, pl.size.height - pl.border.top - pl.border.bottom - pl.scrollbar_size.height)
        })
    } else {
        (0.0, 0.0, pl.size.width - pl.padding.left - pl.padding.right - pl.border.left - pl.border.right, pl.size.height - pl.padding.top - pl.padding.bottom - pl.border.top - pl.border.bottom)
    };
    let basis = if i % 2 == 1 { cw } else { ch };
    let opp = (i + 2) % 4;
    match ins(i).map(|v| v.expand()).unwrap_or(E::Auto) {
        E::Percent(p) => Some(p * basis),
        E::Auto if kind == 1 => match ins(opp).map(|v| v.expand()).unwrap_or(E::Auto) {
            E::Auto => Some(0.0),
            E::Length(v) => Some(-v),
            E::Percent(p) => Some(-p * basis),
            #[allow(unreachable_patterns)]
            _ => None,
        },
        E::Auto if abs => {
            let (x, y) = layout_core::chain_origin(tree, tid);
            Some([y - l.margin.top - cy, cx + cw - x - l.size.width - l.margin.right, cy + ch - y - l.size.height - l.margin.bottom, x - l.margin.left - cx][i])
        }
        _ => None,
    }
}

// ---- AETHERANIMATIONDISPLAYNONESUBTREE (LEDGER SR1230): box_used's display: none ancestor walk as its own fn (named tail block) ----

/// AETHERANIMATIONDISPLAYNONESUBTREE (SR1230): `tid` or a taffy ancestor of it is `display: none` (a box without a style
/// counts as none) — [`box_used`]'s walk, split out unchanged so an inline box can ask it (`anim::sync`'s hidden-subtree
/// rule); `display: contents` leaves the taffy display at its default and does not hide.
pub(crate) fn in_display_none(tree: &LayoutTree, tid: taffy::NodeId) -> bool {
    let mut a = Some(tid);
    while let Some(n) = a {
        if tree.taffy.style(n).map_or(true, |s| s.display == Display::None) {
            return true;
        }
        a = tree.taffy.parent(n);
    }
    false
}

// ---- AETHERTOPLAYERCSSOMPERDOCUMENT (LEDGER SR1233): the top-layer paint list keyed by document (named tail block) ----

/// AETHERTOPLAYERCSSOMPERDOCUMENT (SR1233): the documents TOP_LAYER_PAINT holds a list for (the sweep test's reader).
#[cfg(test)]
pub(crate) fn top_layer_docs() -> usize {
    TOP_LAYER_PAINT.with(|t| t.borrow().len())
}

// ---- AETHERSCRIPTINSERTEDSTYLESHEET (LEDGER SR1238): script-inserted <link rel=stylesheet> fetched off-thread, settled in tick, composed in tree order (named tail block) ----

type LinkDoc = std::rc::Weak<std::cell::RefCell<html_core::Document>>;

thread_local! {
    /// AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): the in-flight set (request id, document, link, url, preload). The Weak keeps the
    /// arena's address from naming a later document: a late settle for a document that is gone is dropped.
    static LINK_PENDING: std::cell::RefCell<Vec<(u64, LinkDoc, usize, String, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The applied script-link sheets (document, link, url, text).
    static LINKED: std::cell::RefCell<Vec<(LinkDoc, usize, String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The fetched `rel=preload as=style` texts (document, url, text), taken by that url's stylesheet request (no second fetch).
    static LINK_PRELOADED: std::cell::RefCell<Vec<(LinkDoc, String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): settled fetches (asking engine thread, request id, text; None = refused, failed or
/// not text/css), pushed by the fetch thread, drained by the asking thread's [`take_script_links_settled`].
static LINK_DONE: std::sync::Mutex<Vec<(std::thread::ThreadId, u64, Option<String>)>> = std::sync::Mutex::new(Vec::new());
static LINK_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn same_doc(w: &LinkDoc, a: &crate::dom::Arena) -> bool {
    std::ptr::eq(w.as_ptr(), std::rc::Rc::as_ptr(a))
}

/// AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): HTML §4.6.7 `el`'s fetch target now: (absolute href, preload) for a main-document
/// `<link>` whose rel holds `stylesheet` (not `alternate`, no non-CSS `type`, not `disabled`) or `preload` with `as=style`.
fn link_target(el: usize) -> Option<(String, bool)> {
    if !crate::js::dom::in_main_document(el) {
        return None;
    }
    let (rel, href, ty, as_, disabled) = crate::js::dom::with_doc(|d| {
        let e = d.element(html_core::NodeId(el)).filter(|e| e.is_html("link"))?;
        Some((e.attr("rel").unwrap_or("").to_ascii_lowercase(), e.attr("href").map(str::to_string), e.attr("type").map(|t| t.trim().to_ascii_lowercase()), e.attr("as").map(|a| a.trim().to_ascii_lowercase()), e.attr("disabled").is_some()))
    })?;
    let has = |w: &str| rel.split_ascii_whitespace().any(|t| t == w);
    let sheet = has("stylesheet") && !has("alternate") && ty.as_deref().is_none_or(|t| t.is_empty() || t == "text/css") && !disabled;
    let preload = !sheet && has("preload") && as_.as_deref() == Some("style");
    let href = href.filter(|h| !h.trim().is_empty())?;
    (sheet || preload).then(|| crate::js::dom::resolve_url(crate::js::dom::node_document(el), &href)).flatten().map(|u| (u, preload))
}

/// AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): js/dom.rs `insert`'s post-insertion hook: every `<link>` of the inserted subtree.
pub fn script_link_inserted(n: usize) {
    let links: Vec<usize> = crate::js::dom::with_doc(|d| std::iter::once(html_core::NodeId(n)).chain(d.descendants(html_core::NodeId(n))).filter(|i| d.element(*i).is_some_and(|e| e.is_html("link"))).map(|i| i.0).collect());
    for l in links {
        script_link_update(l);
    }
}

/// AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): js/dom.rs `attribute_changed`'s hook: a link's href / rel / as / type / disabled.
pub fn script_link_mutation(el: usize, local: &str) {
    if matches!(local, "href" | "rel" | "as" | "type" | "disabled") && crate::js::dom::with_doc(|d| d.element(html_core::NodeId(el)).is_some_and(|e| e.is_html("link"))) {
        script_link_update(el);
    }
}

/// AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): a link that is no longer a sheet drops its rules (a `disabled` one keeps them for
/// re-enabling; composition skips it); a new target is asked once: a preloaded text settles it without a request, data: /
/// blob: read locally, http(s) on the shared blocking client (jar + cache) on its own thread with a 30 s timeout.
fn script_link_update(el: usize) {
    let Some(arena) = crate::js::page(|p| p.doc.clone()).map(|d| d.arena().clone()) else { return };
    let target = link_target(el);
    if target.as_ref().is_none_or(|t| t.1) && crate::js::dom::attr_value(el, "disabled").is_none() {
        LINKED.with(|l| l.borrow_mut().retain(|e| !(same_doc(&e.0, &arena) && e.1 == el)));
    }
    let Some((url, preload)) = target else { return };
    if LINKED.with(|l| l.borrow().iter().any(|e| same_doc(&e.0, &arena) && e.1 == el && e.2 == url)) || LINK_PENDING.with(|p| p.borrow().iter().any(|e| same_doc(&e.1, &arena) && e.2 == el && e.3 == url && e.4 == preload)) {
        return;
    }
    let (id, me) = (LINK_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed), std::thread::current().id());
    LINK_PENDING.with(|p| p.borrow_mut().push((id, std::rc::Rc::downgrade(&arena), el, url.clone(), preload)));
    let done = move |t: Option<String>| LINK_DONE.lock().unwrap().push((me, id, t));
    let preloaded = if preload { None } else { LINK_PRELOADED.with(|p| { let mut p = p.borrow_mut(); let i = p.iter().position(|e| same_doc(&e.0, &arena) && e.1 == url)?; Some(p.swap_remove(i).2) }) };
    let Some(u) = crate::security::stylesheet_url(Some(el), &url) else { return done(None) };
    let anonymous = crate::js::dom::attr_value(el, "crossorigin").is_some_and(|v| !v.trim().eq_ignore_ascii_case("use-credentials"));
    if preloaded.is_some() {
        return done(preloaded);
    }
    fetch_css_text(u, !anonymous, done)
}

/// AETHERSTYLESHEETIMPORT (SR1244): SR1238's one stylesheet fetch, split out of `script_link_update` unchanged so an `@import` asks the same road (data: / blob: locally, http(s) on the shared blocking client, 30 s, 2xx, text/css, 10 MB, UTF-8; anything else answers None).
fn fetch_css_text(u: String, everywhere: bool, done: impl FnOnce(Option<String>) + Send + 'static) {
    if u.starts_with("data:") || u.starts_with("blob:") {
        return done(crate::js::host::fetch_script_text(&u).ok());
    }
    if !(u.starts_with("http://") || u.starts_with("https://")) {
        return done(None);
    }
    let ctx = crate::security::RequestContext::for_subresource("style", everywhere); // SR1892
    std::thread::Builder::new()
        .name("aether-link-css".into())
        .spawn(move || {
            use std::io::Read;
            let text = (|| -> Option<String> {
                let client = crate::net::blocking_client_builder(ctx).timeout(std::time::Duration::from_secs(30)).build().ok()?;
                let mut resp = client.get(&u).send().ok()?; note_link_redirect(&u, &resp.url().to_string());
                let css = resp.headers().get("content-type").is_none_or(|t| t.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("text/css"));
                if !(200..300).contains(&resp.status().as_u16()) || !css {
                    return None;
                }
                let mut body = Vec::new();
                resp.read_to_end(&mut body).ok()?;
                (body.len() <= 10 << 20).then(|| String::from_utf8(body).ok()).flatten()
            })();
            if text.is_none() {
                crate::ledger::record_css(&format!("stylesheet-fetch-failed:{u}"));
            }
            done(text)
        })
        .ok();
}

/// AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): the tick drain. A request whose document is gone, or whose link no longer targets
/// its url (removed, href / rel swapped), is dropped with no event; a sheet (SRI-checked) replaces its link's old one and
/// fires `load`, a failure drops it and fires `error`; a preload's text waits for its link's `stylesheet`. Answers how many.
pub fn take_script_links_settled() -> usize {
    let me = std::thread::current().id();
    let mine: Vec<(u64, Option<String>)> = {
        let mut q = LINK_DONE.lock().unwrap();
        if !q.iter().any(|e| e.0 == me) {
            return 0;
        }
        let (m, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *q).into_iter().partition(|e| e.0 == me);
        *q = rest;
        m.into_iter().map(|(_, i, t)| (i, t)).collect()
    };
    let page = crate::js::page(|p| p.doc.clone()).map(|d| d.arena().clone());
    let mut n = 0;
    for (id, text) in mine {
        let Some((_, w, el, url, preload)) = LINK_PENDING.with(|p| { let mut p = p.borrow_mut(); let i = p.iter().position(|e| e.0 == id)?; Some(p.swap_remove(i)) }) else { n += import_settled(id, text); continue };
        let Some(arena) = page.as_ref().filter(|a| same_doc(&w, a)) else { continue };
        if link_target(el) != Some((url.clone(), preload)) {
            continue;
        }
        let eligible = crate::frame_identity::origin_of(&crate::js::page_url()).same_origin(&crate::security::origin::Origin::of(&url)) || crate::js::dom::attr_value(el, "crossorigin").is_some();
        let text = text.filter(|t| crate::js::dom::attr_value(el, "integrity").is_none_or(|i| i.trim().is_empty()) || crate::security::stylesheet_integrity_ok(el, &url, t, eligible));
        let ok = text.is_some();
        match text {
            Some(t) if preload => LINK_PRELOADED.with(|p| p.borrow_mut().push((w, url, t))),
            Some(t) => { let t = sheet_url_base(t, &url, true); LINKED.with(|l| { let mut l = l.borrow_mut(); l.retain(|e| !(same_doc(&e.0, arena) && e.1 == el)); l.push((w, el, url, t)); }) } // AETHERSHEETURLBASE (SR1252): the sheet text's url()s absolute against the sheet, its images asked
            None if !preload => LINKED.with(|l| l.borrow_mut().retain(|e| !(same_doc(&e.0, arena) && e.1 == el))),
            None => {}
        }
        link_load_or_hold(el, ok); // AETHERLOADWAITSSTYLESHEETS (SR1250): load / error queued as before, or the load held while the sheet's @imports are in flight
        n += 1;
    }
    LINKED.with(|l| l.borrow_mut().retain(|e| e.0.strong_count() > 0));
    LINK_PRELOADED.with(|p| p.borrow_mut().retain(|e| e.0.strong_count() > 0));
    if n > 0 {
        crate::js::touch();
    }
    n
}

/// AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): `d`'s script-link sheets in the TREE ORDER of their links (a disconnected, disabled
/// or no-longer-stylesheet link gives nothing; `media` wraps the text in `@media`); empty when no script link settled in `d`.
fn script_link_sheets(d: &html_core::Document, root: html_core::NodeId) -> Vec<(usize, String)> {
    let mine: Vec<(usize, String)> = LINKED.with(|l| l.borrow().iter().filter(|e| e.0.upgrade().is_some_and(|a| std::ptr::eq(a.as_ptr() as *const html_core::Document, d))).map(|e| (e.1, e.3.clone())).collect());
    if mine.is_empty() {
        return Vec::new();
    }
    d.descendants(root)
        .filter_map(|i| {
            let (_, text) = mine.iter().find(|m| m.0 == i.0)?;
            let e = d.element(i).filter(|e| e.attr("disabled").is_none() && e.attr("rel").is_some_and(|r| r.split_ascii_whitespace().any(|t| t.eq_ignore_ascii_case("stylesheet"))))?;
            let over = link_om_text(d, i.0, text, e.attr("media")); let text = match &over { Some(None) => return None, Some(Some(t)) => t, None => text }; // AETHERLINKSHEET (SR1254): a link sheet script read and edited (or disabled) paints through the one CSSOM overlay
            match e.attr("media").map(str::trim).filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("all")) {
                Some(m) if m.contains(['{', '}', ';']) => None,
                Some(m) => Some((i.0, format!("@media {m} {{\n{text}\n}}"))),
                None => Some((i.0, text.clone())),
            }
        })
        .collect()
}

/// AETHERSCRIPTINSERTEDSTYLESHEET (SR1238): `sheets` with the tree's document's script-link sheets after them (Borrowed, and
/// no walk, for every document without one).
fn with_script_links<'a>(tree: &LayoutTree, sheets: &'a [String]) -> std::borrow::Cow<'a, [String]> {
    with_page_links(tree.node_map.get(&tree.root_node), sheets) // AETHERPARSERLINKLIVE (SR1241): the body moved into with_page_links (the engine's other sheet readers share it)
}

// ---- AETHERPARSERLINKLIVE (LEDGER SR1241): parser <link> sheets on the per-link road: shell identity, LINKED seed, load / error, parser preload (named tail block) ----

thread_local! {
    /// AETHERPARSERLINKLIVE (SR1241): the shell's parser links of the page being loaded (`net::Page::sheet_urls`), taken by that load's seed.
    static SHELL_LINKS: std::cell::RefCell<Vec<(String, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// AETHERPARSERLINKLIVE (SR1241): `AetherEngine::load_page`'s handoff: (fetched url, arrived) per parser stylesheet link.
pub fn parser_links_from_shell(links: Vec<(String, bool)>) {
    SHELL_LINKS.with(|s| *s.borrow_mut() = links);
}

/// AETHERPARSERLINKLIVE (SR1241): after the document's parse, scripts and load: each shell link pairs with the FIRST unpaired
/// main-document `<link>` (tree order) whose resolved href is its url; an arrived text enters LINKED as a settled script link
/// would, and the link queues `load` (arrived) or `error` (failed). Pairing is exact or not at all (the arrived count must equal
/// `external`'s). Every parser `rel=preload as=style` link is asked through [`script_link_update`]. Answers the texts with no
/// element (they stay positional) and makes them the page's `external_css`.
pub fn seed_parser_links(external: &[String]) -> Vec<String> {
    let shell = SHELL_LINKS.with(|s| std::mem::take(&mut *s.borrow_mut()));
    let Some(arena) = crate::js::page(|p| p.doc.clone()).map(|d| d.arena().clone()) else { return external.to_vec() };
    let doc = crate::js::dom::main_doc();
    let links: Vec<usize> = crate::js::dom::with_doc(|d| d.descendants(html_core::NodeId(doc)).filter(|i| d.element(*i).is_some_and(|e| e.is_html("link"))).map(|i| i.0).collect());
    let href = |l: usize| crate::js::dom::attr_value(l, "href").and_then(|h| crate::js::dom::resolve_url(crate::js::dom::node_document(l), &h));
    let mut leftover = Vec::new();
    if shell.is_empty() || shell.iter().filter(|s| s.1).count() != external.len() {
        leftover = external.to_vec();
    } else {
        let (mut used, mut texts, mut queued) = (vec![false; links.len()], external.iter(), false);
        for (url, ok) in shell {
            let text = if ok { texts.next().cloned() } else { None };
            let Some(i) = (0..links.len()).find(|&i| !used[i] && href(links[i]).as_deref() == Some(url.as_str())) else {
                leftover.extend(text);
                continue;
            };
            used[i] = true;
            let el = links[i];
            if let Some(t) = text {
                let u = link_target(el).map_or(url, |t| t.0);
                let t = sheet_url_base(t, &u, false); LINKED.with(|l| l.borrow_mut().push((std::rc::Rc::downgrade(&arena), el, u, t))); // AETHERSHEETURLBASE (SR1252): absolute against the sheet; the shell already fetched its images
            }
            link_load_or_hold(el, ok); // AETHERLOADWAITSSTYLESHEETS (SR1250): load / error queued as before, or the load held while the sheet's @imports are in flight
            queued = true;
        }
        if queued {
            crate::js::touch();
        }
    }
    for l in links {
        if link_target(l).is_some_and(|t| t.1) {
            script_link_update(l);
        }
    }
    crate::js::page(|p| p.external_css = leftover.clone());
    leftover
}

/// AETHERPARSERLINKLIVE (SR1241): `sheets` with `root`'s document's link sheets after them in tree order (Borrowed, and no
/// walk, for a document without one): the composition (`with_script_links`) and the engine's other sheet readers (the
/// `:hover` gate, the webfont restore, the kept-tree `@container` check, the `:focus-visible` table) read the same list.
pub fn with_page_links<'a>(root: Option<&crate::dom::NodeRef>, sheets: &'a [String]) -> std::borrow::Cow<'a, [String]> {
    let extra = match root {
        Some(root) if !LINKED.with(|l| l.borrow().is_empty()) => return root.arena().try_borrow().map(|d| sheets_tree_order(&d, root.id(), sheets)).unwrap_or(std::borrow::Cow::Borrowed(sheets)), // AETHERSHEETTREEORDER (SR1247): merged in tree order
        _ => Vec::new(),
    };
    if extra.is_empty() {
        return std::borrow::Cow::Borrowed(sheets);
    }
    let mut v = sheets.to_vec();
    v.extend(extra);
    std::borrow::Cow::Owned(v)
}

// ---- AETHERSTYLESHEETIMPORT (LEDGER SR1244): @import fetched through SR1238's one stylesheet fetch, cached per (document, url), resolved by css_core's cascade (named tail block) ----

type Imported = Vec<(String, css_core::stylesheet::Stylesheet)>;

thread_local! {
    /// AETHERSTYLESHEETIMPORT (SR1244): the imported-text cache per (document, absolute url) with its request id: None while in
    /// flight, Some(None) failed, Some(Some(text)) arrived. One request per url per document; a failure is not asked again.
    static IMPORTED: std::cell::RefCell<Vec<(u64, LinkDoc, String, Option<Option<String>>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// AETHERSTYLESHEETIMPORT (SR1244): the cascade's tree's document.
fn tree_doc(tree: &LayoutTree) -> Option<*const html_core::Document> {
    tree.node_map.get(&tree.root_node).map(|r| r.arena().as_ptr() as *const html_core::Document)
}

/// AETHERSTYLESHEETIMPORT (SR1244): a sheet whose leading rules (only @layer statements may precede) hold an @import.
fn has_import(s: &css_core::stylesheet::Stylesheet) -> bool {
    use css_core::stylesheet::CssRule;
    s.rules.iter().take_while(|r| matches!(r, CssRule::Import(_) | CssRule::LayerStatement(_))).any(|r| matches!(r, CssRule::Import(_)))
}

/// AETHERSTYLESHEETIMPORT (SR1244): css_core's `Conditions.import`: the loaded sheet of an absolute url.
fn import_find<'a>(m: &'a [(String, css_core::stylesheet::Stylesheet)], u: &str) -> Option<&'a css_core::stylesheet::Stylesheet> {
    m.iter().find(|e| e.0 == u).map(|e| &e.1)
}

/// AETHERSTYLESHEETIMPORT (SR1244): `parsed` (the sheets of `d`, `sheets`' texts) with every leading @import's url absolute — against
/// the LINKED link whose text the sheet is, else the document's base — and the loaded imported sheets (each parsed with its own
/// imports absolute against ITS url). Imports load for the page's own document only; with no @import nothing is walked.
fn import_sheets(d: Option<*const html_core::Document>, sheets: &[String], mut parsed: Vec<css_core::stylesheet::Stylesheet>) -> (Vec<css_core::stylesheet::Stylesheet>, Imported) {
    let mut map = Imported::new();
    if !parsed.iter().any(has_import) {
        return (parsed, map);
    }
    let page = crate::js::page(|p| p.doc.clone()).map(|n| n.arena().clone());
    let Some(arena) = page.filter(|a| d == Some(a.as_ptr() as *const html_core::Document)) else { return (parsed, map) };
    for (s, text) in parsed.iter_mut().zip(sheets) {
        if has_import(s) {
            let base = LINKED.with(|l| l.borrow().iter().find(|e| same_doc(&e.0, &arena) && e.3 == *text).map(|e| e.2.clone()));
            let mut chain: Vec<String> = base.iter().cloned().collect();
            import_walk(&arena, base.as_deref(), s, &mut chain, &mut map);
        }
    }
    (parsed, map)
}

/// AETHERSTYLESHEETIMPORT (SR1244): `s`'s imports made absolute against `base` and loaded depth first; an import of a url already on
/// `chain` (a cycle, a self-import) or past 8 sheets deep is removed and ledgered, so what css_core expands is acyclic.
fn import_walk(arena: &crate::dom::Arena, base: Option<&str>, s: &mut css_core::stylesheet::Stylesheet, chain: &mut Vec<String>, map: &mut Imported) {
    s.rules.retain_mut(|r| {
        let css_core::stylesheet::CssRule::Import(imp) = r else { return true };
        let abs = match base {
            Some(b) => html_core::url::Url::parse(b).ok().and_then(|b| b.join(imp.url.trim()).ok()).map(|u| u.to_string()),
            None => crate::js::dom::resolve_url(crate::js::dom::main_doc(), &imp.url),
        };
        let Some(u) = abs else { return false };
        if chain.contains(&u) || chain.len() >= 8 {
            crate::ledger::record_css(&format!("stylesheet-import-{}:{u}", if chain.contains(&u) { "cycle" } else { "depth" }));
            return false;
        }
        imp.url = u.clone();
        if map.iter().all(|e| e.0 != u) {
            if let Some(text) = import_text(arena, &u) {
                let mut sub = css_core::stylesheet::parse_stylesheet(&text);
                chain.push(u.clone());
                import_walk(arena, Some(&u), &mut sub, chain, map);
                chain.pop();
                map.push((u, sub));
            }
        }
        true
    });
}

/// AETHERSTYLESHEETIMPORT (SR1244): `u`'s text when it arrived for this document; a url not asked yet is asked once through SR1238's
/// fetch (`security::stylesheet_url`, then [`fetch_css_text`]), its answer settling in SR1238's tick drain ([`import_settled`]).
fn import_text(arena: &crate::dom::Arena, u: &str) -> Option<String> {
    if let Some(t) = IMPORTED.with(|m| m.borrow().iter().find(|e| same_doc(&e.1, arena) && e.2 == u).map(|e| e.3.clone())) {
        return t.flatten();
    }
    let (id, me) = (LINK_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed), std::thread::current().id());
    IMPORTED.with(|m| m.borrow_mut().push((id, std::rc::Rc::downgrade(arena), u.to_string(), None)));
    let done = move |t: Option<String>| LINK_DONE.lock().unwrap().push((me, id, t));
    match crate::security::stylesheet_url(None, u) {
        Some(v) => fetch_css_text(v, true, done),
        None => done(None),
    }
    None
}

/// AETHERSTYLESHEETIMPORT (SR1244): SR1238's drain hands an id it did not ask: an import's answer. Entries of documents that are gone
/// are pruned FIRST, so an import still in flight when its document went away finds nothing and is dropped. An arrival forgets the
/// page's restyle (the sheet texts did not change, so the StyleCache would reuse the cascade) and counts 1 (the tick relayouts).
fn import_settled(id: u64, text: Option<String>) -> usize {
    let arrived = IMPORTED.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|e| e.1.strong_count() > 0);
        let e = m.iter_mut().find(|e| e.0 == id && e.3.is_none())?;
        let ok = text.is_some();
        e.3 = Some(text.map(|t| sheet_url_base(t, &e.2, true))); // AETHERSHEETURLBASE (SR1252): an imported sheet's url()s absolute against ITS url, its images asked
        Some(ok)
    });
    link_imports_release(); // AETHERLOADWAITSSTYLESHEETS (SR1250): an import's answer (arrived or failed) may release a link held for its imports
    if arrived != Some(true) {
        return 0;
    }
    forget_restyle();
    1
}

/// AETHERSTYLESHEETIMPORT (SR1244): the sheets `webfont::apply_rules` reads: `parsed` (Borrowed, no walk, without an @import), else
/// the loaded imported sheets ahead of them (an import applies at its position, before its sheet's own rules).
fn with_imported_faces<'a>(d: Option<*const html_core::Document>, sheets: &[String], parsed: &'a [css_core::stylesheet::Stylesheet]) -> std::borrow::Cow<'a, [css_core::stylesheet::Stylesheet]> {
    if !parsed.iter().any(has_import) {
        return std::borrow::Cow::Borrowed(parsed);
    }
    let (own, imported) = import_sheets(d, sheets, parsed.to_vec());
    std::borrow::Cow::Owned(imported.into_iter().map(|e| e.1).chain(own).collect())
}

// ---- AETHERSHEETTREEORDER (LEDGER SR1247): one author-sheet list in document tree order (named tail block) ----

thread_local! {
    /// AETHERSHEETTREEORDER (SR1247): per document, the elements (and text lengths) of the style-element sheets js/cssom.rs's
    /// collector produced at its last collection, in its order: the ordering key [`sheets_tree_order`] merges link sheets by.
    static STYLE_ORDER: std::cell::RefCell<Vec<(LinkDoc, Vec<(usize, usize)>)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// AETHERSHEETTREEORDER (SR1247): merges that found no matching record and appended the link sheets (tests).
    #[cfg(test)]
    static TREE_ORDER_FALLBACKS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// AETHERSHEETTREEORDER (SR1247): the fallbacks [`sheets_tree_order`] took on this thread (tests).
#[cfg(test)]
pub(crate) fn tree_order_fallbacks() -> u64 {
    TREE_ORDER_FALLBACKS.with(|c| c.get())
}

/// AETHERSHEETTREEORDER (SR1247): js/cssom.rs `style_element_sheets`' exit: records `keyed`'s elements for `root`'s document and
/// answers the texts.
pub(crate) fn note_style_order(root: &crate::dom::NodeRef, keyed: Vec<(usize, String)>) -> Vec<String> {
    let w = std::rc::Rc::downgrade(root.arena());
    let order: Vec<(usize, usize)> = keyed.iter().map(|(e, t)| (*e, t.len())).collect();
    STYLE_ORDER.with(|s| {
        let mut s = s.borrow_mut();
        s.retain(|e| e.0.strong_count() > 0 && !e.0.ptr_eq(&w));
        s.push((w, order));
    });
    keyed.into_iter().map(|e| e.1).collect()
}

/// AETHERSHEETTREEORDER (SR1247): CSSOM "document CSS style sheets": `sheets` (the collector's style-element sheets, then the
/// positional sheets with no element) and `d`'s link sheets merged in the TREE ORDER of their elements (one stable merge by
/// `js::dom::precedes`); the positional sheets stay right after the last style-element sheet. Borrowed with no link sheet; with no
/// record of `d`'s collection matching `sheets` (count and lengths), the link sheets go after `sheets`, as before.
fn sheets_tree_order<'a>(d: &html_core::Document, root: html_core::NodeId, sheets: &'a [String]) -> std::borrow::Cow<'a, [String]> {
    let links = script_link_sheets(d, root);
    if links.is_empty() {
        return std::borrow::Cow::Borrowed(sheets);
    }
    let record = STYLE_ORDER
        .with(|s| s.borrow().iter().find(|e| e.0.upgrade().is_some_and(|a| std::ptr::eq(a.as_ptr() as *const html_core::Document, d))).map(|e| e.1.clone()))
        .filter(|r| r.len() <= sheets.len() && r.iter().zip(sheets).all(|((_, n), t)| *n == t.len()));
    #[cfg(test)]
    {
        if record.is_none() {
            TREE_ORDER_FALLBACKS.with(|c| c.set(c.get() + 1));
        }
    }
    let styles: Vec<usize> = record.map(|r| r.into_iter().map(|e| e.0).collect()).unwrap_or_default();
    let mut out = Vec::with_capacity(sheets.len() + links.len());
    let mut li = links.into_iter().peekable();
    for (i, &el) in styles.iter().enumerate() {
        while let Some(l) = li.next_if(|l| crate::js::dom::precedes(d, l.0, el)) {
            out.push(l.1);
        }
        out.push(sheets[i].clone());
    }
    out.extend(sheets[styles.len()..].iter().cloned());
    out.extend(li.map(|l| l.1));
    std::borrow::Cow::Owned(out)
}

// ---- AETHERLOADWAITSSTYLESHEETS (LEDGER SR1250): the window load's stylesheet arm and a link's load held for its @imports (named tail block) ----

thread_local! {
    /// AETHERLOADWAITSSTYLESHEETS (SR1250): the links whose sheet arrived but whose @imports are in flight (document, link, url):
    /// their `load` waits for [`link_imports_release`] (HTML §4.2.4: a sheet is loaded when it and its imports are).
    static LINK_HELD: std::cell::RefCell<Vec<(LinkDoc, usize, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// AETHERLOADWAITSSTYLESHEETS (SR1250): `el` is still a stylesheet link of `url` (connected, not disabled: [`link_target`]) whose
/// `media` matches the page now (absent, empty or `all` always does): only such a link delays the window's load.
fn link_blocks(el: usize, url: &str) -> bool {
    link_target(el).is_some_and(|t| t.0 == url && !t.1) && crate::js::dom::attr_value(el, "media").map(|m| m.trim().to_string()).is_none_or(|m| m.is_empty() || m.eq_ignore_ascii_case("all") || crate::js::window::media_matches(&m))
}

/// AETHERLOADWAITSSTYLESHEETS (SR1250): js/loader.rs `load_blocked`'s stylesheet fact over the existing lists of the page's document:
/// the shell's parser links not yet seeded (their load / error is queued by the seed, so the window's load follows them), a
/// blocking link's request in flight (LINK_PENDING, not a preload), a blocking link held for its imports, or an import in flight.
pub fn stylesheets_block_load() -> bool {
    if SHELL_LINKS.with(|s| !s.borrow().is_empty()) {
        return true;
    }
    let Some(arena) = crate::js::page(|p| p.doc.clone()).map(|d| d.arena().clone()) else { return false };
    LINK_PENDING.with(|p| p.borrow().iter().filter(|e| same_doc(&e.1, &arena) && !e.4).map(|e| (e.2, e.3.clone())).collect::<Vec<_>>()).into_iter().any(|(el, u)| link_blocks(el, &u))
        || LINK_HELD.with(|h| h.borrow().iter().filter(|e| same_doc(&e.0, &arena)).map(|e| (e.1, e.2.clone())).collect::<Vec<_>>()).into_iter().any(|(el, u)| link_blocks(el, &u))
        || IMPORTED.with(|m| m.borrow().iter().any(|e| same_doc(&e.1, &arena) && e.3.is_none()))
}

/// AETHERLOADWAITSSTYLESHEETS (SR1250): SR1238's settle and SR1241's seed queue `el`'s load / error here: an arrived blocking sheet
/// with imports in flight is held in LINK_HELD instead; a failed sheet fires `error` at once (a failed import never fails a link).
fn link_load_or_hold(el: usize, ok: bool) {
    let arena = crate::js::page(|p| p.doc.clone()).map(|d| d.arena().clone());
    if let (true, Some(arena), Some((url, false))) = (ok, arena.as_ref(), link_target(el)) {
        if link_blocks(el, &url) && link_imports_pending(arena, el) {
            LINK_HELD.with(|h| h.borrow_mut().push((std::rc::Rc::downgrade(arena), el, url)));
            return;
        }
    }
    crate::js::page(|p| p.tasks.push_back(crate::js::Task::Event(crate::js::TargetKey::Node(el), (if ok { "load" } else { "error" }).into(), false)));
}

/// AETHERLOADWAITSSTYLESHEETS (SR1250): whether an import of `el`'s applied sheet, or of a sheet it loaded, is in flight: SR1244's
/// `import_walk` over the link's text against its url asks every import not asked yet (a nested one once its parent arrived).
fn link_imports_pending(arena: &crate::dom::Arena, el: usize) -> bool {
    let Some((url, text)) = LINKED.with(|l| l.borrow().iter().find(|e| same_doc(&e.0, arena) && e.1 == el).map(|e| (e.2.clone(), e.3.clone()))) else { return false };
    let mut s = css_core::stylesheet::parse_stylesheet(&text);
    if !has_import(&s) {
        return false;
    }
    let mut map = Imported::new();
    import_walk(arena, Some(&url), &mut s, &mut vec![url.clone()], &mut map);
    let flying = |u: &str| IMPORTED.with(|m| m.borrow().iter().any(|e| same_doc(&e.1, arena) && e.2 == u && e.3.is_none()));
    let pending = |s: &css_core::stylesheet::Stylesheet| s.rules.iter().any(|r| matches!(r, css_core::stylesheet::CssRule::Import(i) if flying(&i.url)));
    pending(&s) || map.iter().any(|e| pending(&e.1))
}

/// AETHERLOADWAITSSTYLESHEETS (SR1250): from `import_settled`: each held link of the page's document whose imports have all settled
/// queues its `load`; one that is no longer a stylesheet link of its url (removed, re-hrefed, disabled) is dropped with no event,
/// as SR1238's settle drops it; entries of a document that is gone are dropped, of another live document kept.
fn link_imports_release() {
    let Some(arena) = crate::js::page(|p| p.doc.clone()).map(|d| d.arena().clone()) else { return };
    let held = LINK_HELD.with(|h| std::mem::take(&mut *h.borrow_mut()));
    let (mut keep, mut fired) = (Vec::new(), false);
    for (w, el, url) in held {
        if w.strong_count() == 0 || (same_doc(&w, &arena) && link_target(el) != Some((url.clone(), false))) {
            continue;
        }
        if !same_doc(&w, &arena) || link_imports_pending(&arena, el) {
            keep.push((w, el, url));
            continue;
        }
        crate::js::page(|p| p.tasks.push_back(crate::js::Task::Event(crate::js::TargetKey::Node(el), "load".into(), false)));
        fired = true;
    }
    LINK_HELD.with(|h| h.borrow_mut().extend(keep));
    if fired {
        crate::js::touch();
    }
}

// ---- AETHERSHEETURLBASE (LEDGER SR1252): a link / imported sheet's url()s made absolute against THAT sheet's url once, at store time (named tail block) ----

/// AETHERSHEETURLBASE (SR1252): css-values §4.3: `text` (a link or imported sheet fetched from `url`) with every relative url
/// reference absolute against `url` (chrome/host.rs PAGESAVECSSURLS's one tokenizer walk; absolute, `data:` and `#…` refs, other
/// strings and comments untouched), so every reader (cascade, painter, webfont, getComputedStyle) sees the sheet's base. With
/// `fetch` (a sheet the shell never saw), each image ref the shell's own scanner would fetch is asked on the lazy image road.
pub(crate) fn sheet_url_base(text: String, url: &str, fetch: bool) -> String {
    let t = crate::chrome::host::css_urls_absolute(&text, url).unwrap_or(text);
    if fetch {
        let mut refs = Vec::new();
        crate::net::collect_css_image_refs(url, &crate::images::page_base(), &t, &mut refs);
        for (u, _) in refs {
            if !crate::images::has(&u) && !crate::images::failed(&u) {
                crate::images::request_lazy(&u);
            }
        }
    }
    t
}

// ---- AETHERLINKSHEET (LEDGER SR1254): a link's applied sheet for script (`link.sheet`), its origin-clean flag, its CSSOM overlay (named tail block) ----

/// AETHERLINKSHEET (SR1254): the stylesheet request urls whose response ended on ANOTHER origin (a redirect), pushed by the
/// fetch thread ([`fetch_css_text`]); deduplicated, at most [`LINK_CROSS_REDIRECTS_MAX`] (the oldest leaves first). Only a
/// cross-origin redirect writes it.
static LINK_CROSS_REDIRECTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
const LINK_CROSS_REDIRECTS_MAX: usize = 64;

thread_local! {
    /// AETHERLINKSHEET (SR1254): the links whose sheet script read (document, link): the only links the composition overlays.
    static LINK_READ: std::cell::RefCell<Vec<(LinkDoc, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// AETHERLINKSHEET (SR1254): the fetch thread's note of request `u`'s final url `fin`.
fn note_link_redirect(u: &str, fin: &str) {
    use crate::security::origin::Origin;
    if u == fin || Origin::of(u).same_origin(&Origin::of(fin)) {
        return;
    }
    let mut l = LINK_CROSS_REDIRECTS.lock().unwrap();
    l.retain(|e| e != u);
    if l.len() >= LINK_CROSS_REDIRECTS_MAX {
        l.remove(0);
    }
    l.push(u.to_string());
}

/// AETHERLINKSHEET (SR1254): the page's applied LINKED entry for stylesheet link `el`: (url, text).
fn link_applied(el: usize) -> Option<(String, String)> {
    let arena = crate::js::page(|p| p.doc.clone()).map(|d| d.arena().clone())?;
    LINKED.with(|l| l.borrow().iter().find(|e| same_doc(&e.0, &arena) && e.1 == el).map(|e| (e.2.clone(), e.3.clone())))
}

/// AETHERLINKSHEET (SR1254): stylesheets.rs `__css_link`: (absolute href, applied text, origin-clean) for connected link `el` of
/// the page whose rel holds `stylesheet` and whose sheet is applied, else None. CSSOM §6.1 origin-clean: data: / blob: are; else
/// the page's origin equals the request's (an http link on an https page was upgraded: its https form) and the response did not
/// end on another origin. A `crossorigin` attribute does not make it clean (no CORS check on the link road). Records the read.
pub(crate) fn link_sheet_info(el: usize) -> Option<(String, String, bool)> {
    use crate::security::origin::Origin;
    let rel = crate::js::dom::attr_value(el, "rel")?;
    if !crate::js::dom::in_main_document(el) || !rel.split_ascii_whitespace().any(|t| t.eq_ignore_ascii_case("stylesheet")) {
        return None;
    }
    let (url, text) = link_applied(el)?;
    let page = crate::js::page_url();
    let req = match url.strip_prefix("http://") {
        Some(rest) if page.starts_with("https://") => format!("https://{rest}"),
        _ => url.clone(),
    };
    let clean = url.starts_with("data:") || url.starts_with("blob:") || (crate::frame_identity::origin_of(&page).same_origin(&Origin::of(&req)) && !LINK_CROSS_REDIRECTS.lock().unwrap().iter().any(|e| *e == req || *e == url));
    if let Some(arena) = crate::js::page(|p| p.doc.clone()).map(|d| d.arena().clone()) {
        LINK_READ.with(|r| {
            let mut r = r.borrow_mut();
            r.retain(|e| e.0.strong_count() > 0);
            if !r.iter().any(|e| same_doc(&e.0, &arena) && e.1 == el) {
                r.push((std::rc::Rc::downgrade(&arena), el));
            }
        });
    }
    Some((url, text, clean))
}

/// AETHERLINKSHEET (SR1254): js/cssom.rs `style_om_publish`'s source for a link owner: its applied text and its `media` trimmed
/// (None when empty or `all`), as `style_source` reads a style element; None for any element with no applied link sheet.
pub(crate) fn link_source(el: usize) -> Option<(String, Option<String>)> {
    let (_, text) = link_applied(el)?;
    let media = crate::js::dom::attr_value(el, "media").map(|m| m.trim().to_string()).filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("all"));
    Some((text, media))
}

/// AETHERLINKSHEET (SR1254): [`script_link_sheets`]' overlay of link `el` of `d`: None (script never read its sheet: no work),
/// Some(None) (disabled or every rule deleted: paints nothing), Some(Some(rules)) (the overlaid text, or the applied one).
fn link_om_text(d: &html_core::Document, el: usize, text: &str, media: Option<&str>) -> Option<Option<String>> {
    let arena = LINK_READ.with(|r| r.borrow().iter().filter(|e| e.1 == el).find_map(|e| e.0.upgrade().filter(|a| std::ptr::eq(a.as_ptr() as *const html_core::Document, d))))?;
    let media = media.map(|m| m.trim().to_string()).filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("all"));
    let node = crate::dom::NodeRef { doc: arena, id: html_core::NodeId(el) };
    let mut om = crate::js::cssom::style_om_overlay(&node);
    Some(om((el, text.to_string(), media)).map(|r| r.1))
}

// ---- AETHERSHADOWRENDER (LEDGER SR1262): shadow-tree style scoping (named tail block) ----

/// AETHERSHADOWRENDER (SR1262): the elements a cascade visits: the light tree when the document has no shadow root (one
/// `shadow::any` lookup), else shadow-including tree order (each host, then its shadow tree, then its light children — a
/// flat-tree parent is decided before its children; the shadow root fragments are skipped as non-elements).
fn style_walk(doc: &html_core::Document) -> Box<dyn Iterator<Item = html_core::NodeId> + '_> {
    if crate::dom::shadow::any(doc) {
        Box::new(crate::dom::shadow::shadow_including_descendants(doc, html_core::Document::ROOT, false).into_iter())
    } else {
        Box::new(doc.descendants(html_core::Document::ROOT))
    }
}

/// AETHERSHADOWRENDER (SR1262): the element `id` inherits from (CSS Scoping §2.2, the flat tree): its assigned slot, else its
/// parent element, else the host when its parent is a shadow root. The parent element when the document has no shadow root.
fn style_parent(doc: &html_core::Document, id: html_core::NodeId) -> Option<html_core::NodeId> {
    use crate::dom::shadow;
    if !shadow::any(doc) {
        return doc.parent_element(id);
    }
    if let Some(slot) = shadow::find_slot(doc, id, false) {
        return Some(slot);
    }
    doc.parent_element(id).or_else(|| doc.parent(id).and_then(|p| shadow::host_of(doc, p)))
}

/// AETHERSHADOWRENDER (SR1262): one shadow tree's rules: the UA sheet and the tree's `<style>` sheets (`all`), the entries
/// whose subject is the host (`:host` / `:host(<compound>)`, rewritten to `Selectors::HOST_MARK`), and its `::slotted` entries.
struct ShadowScope<'a> {
    host: html_core::NodeId,
    all: css_core::cascade::RuleSet<'a>,
    host_rules: css_core::cascade::RuleSet<'a>,
    slotted: Vec<css_core::cascade::RuleEntry<'a>>,
}

/// AETHERSHADOWRENDER (SR1262): each connected shadow host with its shadow root's `<style>` sheets (js/cssom.rs
/// `shadow_style_sheets`), `:host` rewritten, parsed ONCE per cascade (not per element). Empty without shadow roots.
fn shadow_sheets(doc: &html_core::Document) -> Vec<(html_core::NodeId, Vec<css_core::stylesheet::Stylesheet>)> {
    use crate::dom::shadow;
    if !shadow::any(doc) {
        return Vec::new();
    }
    let parse = |t: &String| css_core::stylesheet::parse_stylesheet(&crate::dom::Selectors::host_rewritten(t).unwrap_or_else(|| t.clone()));
    shadow::shadow_including_descendants(doc, html_core::Document::ROOT, false)
        .into_iter()
        .filter_map(|h| shadow::shadow_root_of(doc, h).map(|sr| (h, crate::js::cssom::shadow_style_sheets(doc, sr.root).iter().map(parse).collect())))
        .collect()
}

/// AETHERSHADOWRENDER (SR1262): the rule sets of each shadow tree of [`shadow_sheets`], hashed like the document's. A shadow
/// sheet's `@import` resolves through the document's loaded imports.
fn shadow_scopes<'a, 'c: 'a>(
    sheets: &'a [(html_core::NodeId, Vec<css_core::stylesheet::Stylesheet>)],
    ua: &'a css_core::stylesheet::Stylesheet,
    cond: &css_core::cascade::Conditions<'c, '_>,
) -> Vec<ShadowScope<'a>> {
    use css_core::cascade::{Origin, RuleEntry, RuleSet};
    use css_core::selectors::{PseudoElement, Simple};
    let import = |u: &str| -> Option<&'a css_core::stylesheet::Stylesheet> { (cond.import)(u) };
    let cond = css_core::cascade::Conditions { env: cond.env, supports: cond.supports, import: &import };
    let on_host = |e: &&RuleEntry<'a>| {
        e.selector.pseudo_element.is_none()
            && e.selector.compounds.last().is_some_and(|c| c.iter().any(|s| matches!(s, Simple::Attr { name, .. } if name == crate::dom::Selectors::HOST_MARK)))
    };
    let copy = |e: &RuleEntry<'a>| RuleEntry { selector: e.selector, declarations: e.declarations, origin: e.origin, layer: e.layer.clone(), order: e.order, container: e.container.clone() };
    sheets
        .iter()
        .map(|(host, list)| {
            let mut all = RuleSet::new();
            all.add_sheet(ua, Origin::UserAgent, &cond);
            for s in list {
                all.add_sheet(s, Origin::Author, &cond);
            }
            let mut host_rules = RuleSet::new();
            host_rules.entries = all.entries.iter().filter(on_host).map(copy).collect();
            let slotted = all.entries.iter().filter(|e| matches!(e.selector.pseudo_element, Some(PseudoElement::Slotted(_)))).map(copy).collect();
            all.build_index();
            host_rules.build_index();
            ShadowScope { host: *host, all, host_rules, slotted }
        })
        .collect()
}

/// AETHERSHADOWRENDER (SR1262): the declarations that apply to element `id`, in cascade order, and whether `id` is in a
/// shadow tree. No shadow scope: exactly the document match. Else (CSS Scoping §3, Cascade 5 §6.2 context): an element in a
/// shadow tree matches ONLY its tree's rules (`El::in_tree`; document rules never match inside), a light element the
/// document's; the INNER context — the element's own shadow tree's `:host` rules (the featureless host) and, for a slotted
/// node, its slot's tree's `::slotted()` rules (`Selectors::matches_slotted`) — goes first, and a stable sort by origin and
/// importance keeps it there, so an outer rule wins at equal importance whatever the specificity. Owed: an inner
/// `!important` over an outer one (AETHER-SHADOW-IMPORTANT-CONTEXT).
#[allow(clippy::too_many_arguments)]
fn scoped_cascade<'a>(
    scopes: &'a [ShadowScope<'a>],
    doc: &html_core::Document,
    id: html_core::NodeId,
    rules: &'a css_core::cascade::RuleSet<'a>,
    me: &crate::dom::El<'_>,
    inline: &'a [css_core::parser::Declaration],
    filter: &css_core::cascade::AncestorFilter,
    query: &dyn Fn(&css_core::container::ContainerRule) -> bool,
) -> (Vec<css_core::cascade::Applied<'a>>, bool) {
    use crate::dom::{shadow, El};
    use css_core::cascade::{cascade_contained, Applied, Origin};
    if scopes.is_empty() {
        return (cascade_contained(rules, me, inline, None, Some(filter), Some(query)), false);
    }
    let scope_of = |h: html_core::NodeId| scopes.iter().find(|s| s.host == h);
    let host = shadow::containing_host(doc, id);
    let mut out: Vec<Applied<'a>> = Vec::new();
    if let Some(own) = scope_of(id) {
        out.extend(cascade_contained(&own.host_rules, &El::in_tree(doc, id, Some(id)), &[], None, None, Some(query)));
    }
    if let Some(sc) = shadow::find_slot(doc, id, false).and_then(|s| shadow::containing_host(doc, s)).and_then(scope_of) {
        for e in &sc.slotted {
            if crate::dom::Selectors(css_core::selectors::SelectorList(vec![e.selector.clone()])).matches_slotted(doc, id) {
                out.extend(e.declarations.iter().enumerate().map(|(i, d)| Applied {
                    declaration: d,
                    origin: e.origin,
                    important: d.important,
                    inline: false,
                    layer: e.layer.clone(),
                    specificity: e.selector.specificity,
                    order: e.order,
                    index: i as u32,
                }));
            }
        }
    }
    out.extend(match host.and_then(scope_of) {
        Some(t) => cascade_contained(&t.all, &El::in_tree(doc, id, host), inline, None, Some(filter), Some(query)),
        None => cascade_contained(rules, me, inline, None, Some(filter), Some(query)),
    });
    out.sort_by_key(|a| match (a.important, a.origin) {
        (false, Origin::UserAgent) => 0u8,
        (false, _) => 1,
        (true, Origin::UserAgent) => 3,
        (true, _) => 2,
    });
    (out, host.is_some())
}

// ---- AETHERSVGDOMGEOMETRY (LEDGER SR1297): an inline svg's unboxed descendants in the cascade's styled set (named tail block) ----

/// AETHERSVGDOMGEOMETRY (SR1297): `boxed` plus the element descendants of every boxed `<svg>` (SR1287 boxes none of them: the
/// svg's rasterizer draws them), so the cascade styles them and css/anim runs their CSS animations; they still get no box.
/// A page without an inline svg keeps exactly its boxed set.
fn svg_styled(any: &crate::dom::NodeRef, mut boxed: std::collections::HashSet<html_core::NodeId>) -> std::collections::HashSet<html_core::NodeId> {
    let svg = |d: &html_core::Document, i: html_core::NodeId| d.element(i).is_some_and(|e| e.ns == html_core::Namespace::Svg && e.local == "svg");
    let inner: Vec<html_core::NodeId> = any.with_doc(|d, _| boxed.iter().filter(|&&i| svg(d, i)).flat_map(|&s| d.descendants(s).filter(|&i| d.element(i).is_some()).collect::<Vec<_>>()).collect());
    boxed.extend(inner);
    boxed
}

// ---- AETHERPSEUDOPLACEHOLDERSELECTION (LEDGER SR1269): ::placeholder / ::selection paint data and the display: contents round (named tail block) ----

thread_local! {
    /// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): by document (`layout::doc_key`), the elements whose ::placeholder (0) or
    /// ::selection (1) a rule styles (the pseudo store's slots 3 / 4); a document with none has no entry, so the painters'
    /// lookups end on one empty check.
    static HIGHLIGHT_PSEUDOS: std::cell::RefCell<Vec<(usize, std::collections::HashMap<html_core::NodeId, [Option<std::rc::Rc<SpecifiedStyle>>; 2]>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn publish_highlight_pseudos(dk: Option<usize>, ps: &std::collections::HashMap<html_core::NodeId, PseudoStyles>) {
    let Some(d) = dk else { return };
    let m: std::collections::HashMap<_, _> = ps.iter().filter(|(_, p)| p[3].is_some() || p[4].is_some()).map(|(id, p)| (*id, [p[3].clone(), p[4].clone()])).collect();
    HIGHLIGHT_PSEUDOS.with(|h| {
        let mut h = h.borrow_mut();
        h.retain(|e| e.0 != d);
        if !m.is_empty() {
            h.push((d, m));
        }
    });
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): element `id`'s styled highlight pseudo `k` (0 ::placeholder, 1 ::selection).
fn highlight_pseudo(n: &crate::dom::NodeRef, id: html_core::NodeId, k: usize) -> Option<std::rc::Rc<SpecifiedStyle>> {
    HIGHLIGHT_PSEUDOS.with(|h| {
        let h = h.borrow();
        if h.is_empty() {
            return None;
        }
        let d = std::rc::Rc::as_ptr(n.arena()) as *const () as usize;
        h.iter().find(|e| e.0 == d).and_then(|e| e.1.get(&id)).and_then(|p| p[k].clone())
    })
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the cascaded `::placeholder` of a field `n` (None: the UA's darkGray).
pub(crate) fn placeholder_style(n: &crate::dom::NodeRef) -> Option<std::rc::Rc<SpecifiedStyle>> {
    highlight_pseudo(n, n.id(), 0)
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the `::selection` that styles node `n`'s selected text: the nearest inclusive
/// ancestor element with a ::selection rule (CSS Pseudo 4 §3.6, originating-element inheritance); None: the defaults.
pub(crate) fn selection_style(n: &crate::dom::NodeRef) -> Option<std::rc::Rc<SpecifiedStyle>> {
    if HIGHLIGHT_PSEUDOS.with(|h| h.borrow().is_empty()) {
        return None;
    }
    let mut cur = Some(n.clone());
    while let Some(c) = cur {
        if c.is_element() {
            if let Some(s) = highlight_pseudo(&c, c.id(), 1) {
                return Some(s);
            }
        }
        cur = c.parent();
    }
    None
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the elements `styles` computes `display: contents` (true: a replaced / form
/// element, which computes `none`, css-display-3 App. B).
fn contents_set(doc: &crate::dom::NodeRef, styles: &std::collections::HashMap<html_core::NodeId, std::rc::Rc<SpecifiedStyle>>) -> std::collections::HashMap<html_core::NodeId, bool> {
    const REPLACED: [&str; 12] = ["img", "video", "audio", "canvas", "iframe", "embed", "object", "input", "select", "textarea", "meter", "progress"];
    styles.iter().filter(|(_, s)| s.paint.contents == Some(true))
        .map(|(id, _)| (*id, doc.with_doc(|d, _| d.element(*id).is_some_and(|e| REPLACED.contains(&e.local.as_str())))))
        .collect()
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): the display: contents round. The box tree is built before the cascade, so
/// when this cascade's contents set differs from the one the tree was built with, the set is recorded and (with
/// `rebuild`) the tree is rebuilt and cascaded ONCE more against `sizes` (the @container round's shape); the set that
/// cascade computes is taken as final and recorded, never looped. Returns whether it rebuilt. `apply_stylesheets_inner`
/// calls it after the first cascade (rebuild allowed) and after the @container round (rebuild allowed only when the first
/// call did not; skipped when the @container round is owed, whose sizes the set may depend on): at most ONE rebuild
/// per apply, three cascades at most (first, container, contents, in either order).
/// A page with no contents element records an empty set over an empty one: no rebuild.
fn contents_round(layout_tree: &mut LayoutTree, sheets: &[String], round: &mut Round, sizes: Option<&ContainerSizes>, rebuild: bool) -> bool {
    let Some(root) = layout_tree.node_map.get(&layout_tree.root_node).cloned() else { return false };
    if !(crate::layout::set_contents(&root, contents_set(&root, &round.styles)) && rebuild) {
        return false;
    }
    let (vw, vh) = layout_tree.viewport;
    *layout_tree = crate::layout::build_tree(&root, vw, vh);
    *round = apply_stylesheets_with(layout_tree, sheets, sizes, None);
    crate::layout::set_contents(&root, contents_set(&root, &round.styles));
    true
}

/// AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): a box whose DOM parent chain is contents elements takes their INHERITED paint
/// (nearest first) for each field its own cascade leaves unset, since render inherits down the BOX tree. The field list
/// mirrors the render inheritance, `render::inherit_element` (code, not a list: its comment points back here); the rest
/// of the inherited properties (and a promoted text child, which takes its box parent's values) are owed
/// (AETHER-DISPLAY-CONTENTS-TEXT-INHERIT).
fn contents_fold(tree: &mut LayoutTree, any: &crate::dom::NodeRef, boxes: &std::collections::HashMap<html_core::NodeId, Vec<taffy::NodeId>>, styles: &std::collections::HashMap<html_core::NodeId, std::rc::Rc<SpecifiedStyle>>) {
    if crate::layout::contents_ids(any).is_empty() {
        return;
    }
    for (id, tids) in boxes {
        let mut chain: Vec<&std::rc::Rc<SpecifiedStyle>> = Vec::new();
        let mut p = any.with_doc(|d, _| d.parent_element(*id));
        while let Some(pid) = p.filter(|&q| crate::layout::contents_flag(any, q) == Some(false)) {
            chain.extend(styles.get(&pid));
            p = any.with_doc(|d, _| d.parent_element(pid));
        }
        let own = styles.get(id).map(|s| &s.paint);
        for tid in tids.iter().filter(|_| !chain.is_empty()) {
            let paint = tree.paint_map.entry(*tid).or_default();
            for q in chain.iter().rev().map(|s| &s.paint) {
                let free = |f: fn(&crate::layout::PaintStyle) -> bool| own.is_none_or(|o| !f(o));
                if q.color.is_some() && free(|o| o.color.is_some()) { (paint.color, paint.color_alpha) = (q.color, q.color_alpha); }
                if q.font_size.is_some() && free(|o| o.font_size.is_some()) { (paint.font_size, paint.font_size_rel) = (q.font_size, q.font_size_rel); }
                macro_rules! inh { ($($f:ident),*) => { $( if q.$f.is_some() && free(|o| o.$f.is_some()) { paint.$f = q.$f.clone(); } )* } }
                inh!(weight, italic, family, line_height, text_align, white_space, letter_spacing, word_spacing, text_transform);
            }
        }
    }
}
