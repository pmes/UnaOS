//! AETHERSTYLE3 (SR103): the host's side of `layout_core::anim` — the one [`Timeline`] of the page, keyed by
//! element, driven per frame by `AetherEngine::tick`.
//!
//! * [`sync`] runs after every cascade (`css::apply_stylesheets`): each element's new computed style is
//!   compared with the one before it (the before-change style, css-transitions-1 §3) — a changed animatable
//!   value under a matching `transition` starts or retargets a transition; the `animation-name` list starts,
//!   keeps or cancels animations with the document's `@keyframes`; then the current animated values are applied.
//! * [`frame`] samples the timeline at the frame time and re-applies the animated values onto the boxes (the
//!   values are folded over the cascaded style with `layout_core::apply_specs`; a layout property re-lays out
//!   with `remeasure`, a paint-only one only repaints). When a value stops being animated the engine relayouts
//!   from the cascade, which is how the element returns to its un-animated value.
//! * [`take_events`] hands the queued `transition*` / `animation*` events to the engine to dispatch.
//!
//! AETHERSTYLE3B (SR115): the events carry their `elapsedTime` (`layout_core::anim::TimedEvent`) and are
//! dispatched by the script lane as TransitionEvent / AnimationEvent with their fields
//! (`js::animations::poll` takes them with [`take_timed_events`]); [`take_events`] now hands the engine none,
//! so the plain-`Event` loop in lib.rs no longer double-fires them. The Web Animations binding drives the same
//! timeline ([`with_timeline`], [`poke`]).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use html_core::NodeId;
use layout_core::anim::{initial_value, is_paint_only, AnimEvent, KeyframeSet, TimedEvent, Timeline, TransitionLists};

use super::{parse_cx, SpecifiedStyle};
use crate::layout::{AetherHost, LayoutTree};

thread_local! {
    static TIMELINE: RefCell<Timeline<NodeId>> = RefCell::new(Timeline::new());
    /// The computed style of each element as of the last cascade (the next change's before-change style).
    static PREV: RefCell<HashMap<NodeId, Rc<SpecifiedStyle>>> = RefCell::new(HashMap::new());
    static KEYFRAMES: RefCell<HashMap<String, KeyframeSet>> = RefCell::new(HashMap::new());
    /// What the last frame animated: (element, property).
    static APPLIED: RefCell<HashSet<(NodeId, String)>> = RefCell::new(HashSet::new());
    static EPOCH: std::time::Instant = std::time::Instant::now();
    /// AETHERSTYLE3B (SR115): the timed events not yet dispatched (bounded: a page without script drops the
    /// oldest), and a script change to the timeline that the next frame must sample.
    static PENDING: RefCell<Vec<TimedEvent<NodeId>>> = const { RefCell::new(Vec::new()) };
    static POKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How many undispatched events are kept.
const MAX_PENDING: usize = 1024;

/// Moves the timeline's new events to the pending queue.
fn drain_events() {
    let new = TIMELINE.with(|t| t.borrow_mut().take_timed_events());
    if new.is_empty() {
        return;
    }
    PENDING.with(|p| {
        let mut p = p.borrow_mut();
        p.extend(new);
        let over = p.len().saturating_sub(MAX_PENDING);
        if over > 0 {
            p.drain(..over);
        }
    });
}

/// AETHERSTYLE3B (SR115): the Web Animations binding's access to the page's timeline.
pub(crate) fn with_timeline<R>(f: impl FnOnce(&mut Timeline<NodeId>) -> R) -> R {
    TIMELINE.with(|t| f(&mut t.borrow_mut()))
}

/// A script changed the timeline (paused, seeked, cancelled …): the next frame samples it even when nothing runs.
pub(crate) fn poke() {
    POKED.with(|p| p.set(true));
}

/// The cascaded (base) value of `prop` on `el`: what an animation's implicit keyframe holds.
pub(crate) fn base_value(el: NodeId, prop: &str) -> Option<String> {
    PREV.with(|p| value_of(p.borrow().get(&el).map(|s| &**s), prop))
}

/// AETHERSTYLE3C (SR122): `commitStyles()` — the values animation `id` applies now on `el`, as (property, CSS
/// text), composited onto `el`'s cascaded values (`layout_core::anim::Timeline::effect_values`).
pub(crate) fn commit_values(id: u64, el: NodeId) -> Vec<(String, String)> {
    let cx = parse_cx();
    let now = now_ms();
    let vals = PREV.with(|p| {
        let p = p.borrow();
        let base = |prop: &str| value_of(p.get(&el).map(|s| &**s), prop);
        TIMELINE.with(|t| t.borrow().effect_values::<AetherHost>(id, now, &base, &cx))
    });
    vals.unwrap_or_default().into_iter().map(|(p, v)| (p, layout_core::anim::to_css(&v))).collect()
}

/// AETHERSTYLE3B (SR115): the events since the last call, with their `elapsedTime`, for the script lane.
pub(crate) fn take_timed_events() -> Vec<TimedEvent<NodeId>> {
    drain_events();
    PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()))
}

/// The frame clock in milliseconds.
pub(crate) fn now_ms() -> f64 {
    EPOCH.with(|e| e.elapsed().as_secs_f64() * 1000.0)
}

/// A new document: nothing runs, no before-change styles.
pub(crate) fn reset() {
    TIMELINE.with(|t| *t.borrow_mut() = Timeline::new());
    PENDING.with(|p| p.borrow_mut().clear());
    POKED.with(|p| p.set(false));
    PREV.with(|p| p.borrow_mut().clear());
    KEYFRAMES.with(|k| k.borrow_mut().clear());
    APPLIED.with(|a| a.borrow_mut().clear());
}

/// The animatable value `prop` has in `style` (its own declaration, else the initial value this engine knows).
fn value_of(style: Option<&SpecifiedStyle>, prop: &str) -> Option<String> {
    style
        .and_then(|s| s.animatable.iter().rev().find(|(p, _)| p == prop).map(|(_, v)| v.clone()))
        .or_else(|| initial_value(prop).map(String::from))
}

/// After a cascade: transitions for the changed values, the animation lists, the current values applied.
pub(crate) fn sync(tree: &mut LayoutTree, styles: &HashMap<NodeId, Rc<SpecifiedStyle>>, keyframes: Vec<(String, KeyframeSet)>) {
    KEYFRAMES.with(|k| {
        let mut k = k.borrow_mut();
        k.clear();
        k.extend(keyframes);
    });
    let now = now_ms();
    let cx = parse_cx();
    let prev = PREV.with(|p| std::mem::take(&mut *p.borrow_mut()));
    let any_rules = !prev.is_empty() || styles.values().any(|s| s.transition != TransitionLists::default() || s.animation.name.is_some());
    if any_rules {
        TIMELINE.with(|t| {
            let mut t = t.borrow_mut();
            let hidden = display_none_subtree(tree, styles); let mut boxes = None; // AETHERANIMATIONDISPLAYNONESUBTREE (SR1230): the animated elements under a display: none ancestor
            for (id, st) in styles {
                if let Some(old) = prev.get(id) {
                    let specs = st.transition.resolve();
                    if (!specs.is_empty() || !t.keys().is_empty()) && transition_rendered(tree, st, old, &prev, &mut t, id, specs.is_empty(), now, &mut boxes) { // AETHERTRANSITIONDISPLAYNONERUN (SR1245): none on an element not rendered now or last pass
                        let mut props: Vec<&str> = old.animatable.iter().map(|(p, _)| p.as_str()).collect();
                        for (p, _) in &st.animatable {
                            if !props.contains(&p.as_str()) {
                                props.push(p);
                            }
                        }
                        for prop in props {
                            let (Some(before), Some(after)) = (value_of(Some(&**old), prop), value_of(Some(&**st), prop)) else { continue };
                            if before == after {
                                continue;
                            }
                            let spec = TransitionLists::spec_for(&specs, prop);
                            t.style_change::<AetherHost>(id, prop, &before, &after, spec, now, &cx);
                        }
                    }
                }
                let anims = if st.display == Some(taffy::Display::None) || hidden.contains(id) { Vec::new() } else { st.animation.resolve() }; // AETHERCSSANIMATIONRESTART (SR1221): its own display: none ends its animations; AETHERANIMATIONDISPLAYNONESUBTREE (SR1230): so does an ancestor's
                KEYFRAMES.with(|k| {
                    let k = k.borrow();
                    t.set_animations(id, &anims, &|n| k.get(n).cloned(), now);
                });
            }
            // AETHERSTYLE3B (SR115): an element without a computed style keeps its script animations (it is
            // still in the document); its CSS animations end. Only an element with no box is forgotten.
            let boxed: HashSet<NodeId> = tree.node_map.values().map(|n| n.id()).collect();
            for key in t.keys() {
                if !styles.contains_key(&key) {
                    if boxed.contains(&key) {
                        t.set_animations(&key, &[], &|_| None, now);
                    } else {
                        t.forget(&key);
                    }
                }
            }
        });
    }
    PREV.with(|p| *p.borrow_mut() = styles.clone());
    let values = sample(now);
    drain_events();
    APPLIED.with(|a| *a.borrow_mut() = values.iter().flat_map(|(k, v)| v.iter().map(move |(p, _)| (*k, p.clone()))).collect());
    if !values.is_empty() {
        apply(tree, &values);
    }
}

fn sample(now: f64) -> Vec<(NodeId, Vec<(String, layout_core::anim::AnimValue)>)> {
    let cx = parse_cx();
    PREV.with(|p| {
        let p = p.borrow();
        let base = |k: &NodeId, prop: &str| value_of(p.get(k).map(|s| &**s), prop);
        TIMELINE.with(|t| t.borrow_mut().sample::<AetherHost>(now, &base, &cx))
    })
}

/// Folds the animated values onto each element's boxes; re-lays out when a layout property moved.
fn apply(tree: &mut LayoutTree, values: &[(NodeId, Vec<(String, layout_core::anim::AnimValue)>)]) {
    let cx = parse_cx();
    let mut specs: Vec<(taffy::NodeId, Rc<SpecifiedStyle>)> = Vec::new();
    let mut relayout = false;
    for (key, props) in values {
        let mut s = SpecifiedStyle::default();
        for (prop, v) in props {
            layout_core::anim::apply_value(prop, v, &mut s, &cx);
            relayout |= !is_paint_only(prop);
        }
        let s = Rc::new(s);
        for (tid, n) in &tree.node_map {
            if n.id() == *key && n.is_element() {
                specs.push((*tid, s.clone()));
            }
        }
    }
    if specs.is_empty() {
        return;
    }
    layout_core::apply_specs(tree, &specs);
    if relayout {
        crate::layout::remeasure(tree);
    }
}

/// What a frame needs from the engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Frame {
    /// Nothing is animating.
    Idle,
    /// Values moved: repaint.
    Repaint,
    /// A value stopped being animated: relayout from the cascade.
    Relayout,
}

/// One animation frame at the frame clock.
pub(crate) fn frame(tree: &mut LayoutTree) -> Frame {
    let active = TIMELINE.with(|t| t.borrow().active());
    let had = APPLIED.with(|a| !a.borrow().is_empty());
    let poked = POKED.with(|p| p.replace(false));
    if !active && !had && !poked {
        return Frame::Idle;
    }
    let values = sample(now_ms());
    drain_events();
    let now: HashSet<(NodeId, String)> = values.iter().flat_map(|(k, v)| v.iter().map(move |(p, _)| (*k, p.clone()))).collect();
    let stopped = APPLIED.with(|a| a.borrow().iter().any(|e| !now.contains(e)));
    APPLIED.with(|a| *a.borrow_mut() = now);
    if stopped {
        return Frame::Relayout;
    }
    if values.is_empty() {
        return Frame::Idle;
    }
    apply(tree, &values);
    Frame::Repaint
}

/// The events for the engine to dispatch as plain Events — none since AETHERSTYLE3B (SR115): the script lane
/// dispatches them as TransitionEvent / AnimationEvent ([`take_timed_events`]).
pub(crate) fn take_events() -> Vec<AnimEvent<NodeId>> {
    Vec::new()
}

// ---- AETHERANIMATIONDISPLAYNONESUBTREE (LEDGER SR1230): the animated elements a display: none ancestor keeps unrendered (named tail block) ----

/// AETHERANIMATIONDISPLAYNONESUBTREE (SR1230): css-animations-1 §3, an element not being rendered has no running CSS
/// animations: the elements declaring `animation-name` whose box is in a `display: none` subtree, through
/// [`super::in_display_none`] (`box_used`'s ancestor walk; `display: contents` does not hide). Asked only for elements
/// with an animation name: one pass over the boxes plus a walk per animated element.
fn display_none_subtree(tree: &LayoutTree, styles: &HashMap<NodeId, Rc<SpecifiedStyle>>) -> HashSet<NodeId> {
    let mut out = HashSet::new();
    for (&tid, n) in &tree.node_map {
        let id = n.id();
        if n.is_element() && !out.contains(&id) && styles.get(&id).is_some_and(|s| s.animation.name.is_some()) && super::in_display_none(tree, tid) {
            out.insert(id);
        }
    }
    out
}

// ---- AETHERANIMPERDOCUMENT (LEDGER SR1237): the timeline stores follow the engine running script (named tail block) ----

/// AETHERANIMPERDOCUMENT (SR1237): one engine's animation stores while another engine is resident, parked in its
/// `js::Realm` and exchanged by `js::realm_swap` at every engine switch (the thread-locals and their call sites stay).
/// EPOCH stays per thread: the one read-only frame clock every timeline compares against.
#[derive(Default)]
pub(crate) struct RealmStores {
    timeline: Timeline<NodeId>,
    prev: HashMap<NodeId, Rc<SpecifiedStyle>>,
    keyframes: HashMap<String, KeyframeSet>,
    applied: HashSet<(NodeId, String)>,
    pending: Vec<TimedEvent<NodeId>>,
    poked: bool,
}

/// AETHERANIMPERDOCUMENT (SR1237): exchanges the animation thread-locals with `s`.
pub(crate) fn realm_swap(s: &mut RealmStores) {
    crate::js::swap_ref(&TIMELINE, &mut s.timeline);
    crate::js::swap_ref(&PREV, &mut s.prev);
    crate::js::swap_ref(&KEYFRAMES, &mut s.keyframes);
    crate::js::swap_ref(&APPLIED, &mut s.applied);
    crate::js::swap_ref(&PENDING, &mut s.pending);
    crate::js::swap_cell(&POKED, &mut s.poked);
}

// ---- AETHERTRANSITIONDISPLAYNONERUN (LEDGER SR1245): no transition on an element not being rendered, or on the pass that shows it (named tail block) ----

/// AETHERTRANSITIONDISPLAYNONERUN (SR1245): css-transitions-1 §3: may `id`'s style change start transitions this pass?
/// Hidden now (its own or an ancestor's display: none, SR1230's [`super::in_display_none`]): its running transitions are
/// cancelled (one `transitioncancel` each, never an end) and none starts. Hidden last pass (read from the before-change
/// styles in `prev` along its box ancestors): no before-change style existed, so none starts. O(1) when it has no
/// transition specs and nothing runs; `boxes` (element -> box) is built once per pass, on the first element that needs it.
#[allow(clippy::too_many_arguments)]
fn transition_rendered(tree: &LayoutTree, st: &SpecifiedStyle, old: &SpecifiedStyle, prev: &HashMap<NodeId, Rc<SpecifiedStyle>>, t: &mut Timeline<NodeId>, id: &NodeId, no_specs: bool, now: f64, boxes: &mut Option<HashMap<NodeId, taffy::NodeId>>) -> bool {
    let running: Vec<u64> = t.animation_ids(Some(id)).into_iter().filter(|a| t.info(*a, now).is_some_and(|i| i.kind == layout_core::anim::AnimKind::Transition)).collect();
    if no_specs && running.is_empty() {
        return true;
    }
    let b = boxes.get_or_insert_with(|| tree.node_map.iter().filter(|(_, n)| n.is_element()).map(|(tid, n)| (n.id(), *tid)).collect()).get(id).copied();
    if st.display == Some(taffy::Display::None) || b.is_some_and(|b| super::in_display_none(tree, b)) {
        running.into_iter().for_each(|a| { t.cancel(a, now); });
        return false;
    }
    let was = |n: taffy::NodeId| tree.node_map.get(&n).and_then(|n| prev.get(&n.id())).is_some_and(|s| s.display == Some(taffy::Display::None));
    old.display != Some(taffy::Display::None) && !std::iter::successors(b, |n| tree.taffy.parent(*n)).any(was)
}

// ---- AETHERSTICKYSCROLLERANIMFILL (LEDGER SR1270): the value the timeline applies now, for getComputedStyle (named tail block) ----

/// AETHERSTICKYSCROLLERANIMFILL (SR1270): the numeric value (a number or length, `layout_core::anim::to_css`) the timeline
/// applies to `prop` on `el` now, for getComputedStyle's properties outside the layout report (`opacity` ...): the last
/// effect carrying `prop`, animations (CSS, then script) below transitions as [`sample`] composes them, each through
/// `Timeline::effect_values` ([`commit_values`]'s road: the same phase / fill / direction / keyframe reads as the frame's
/// sample), so the delay phase with fill backwards / both answers the first keyframe. None, after one scan of the
/// timeline's lists, when nothing non-idle runs on `el` (a finished non-filling CSS animation is idle: the cascade
/// answers), and for a colour, transform or discrete value (their own roads).
pub(crate) fn applied_value(el: NodeId, prop: &str) -> Option<String> {
    let now = now_ms();
    let (anims, trans): (Vec<u64>, Vec<u64>) = TIMELINE.with(|t| {
        let t = t.borrow();
        t.animation_ids(Some(&el)).into_iter().partition(|id| t.info(*id, now).is_some_and(|i| i.kind != layout_core::anim::AnimKind::Transition))
    });
    if anims.is_empty() && trans.is_empty() {
        return None;
    }
    let cx = parse_cx();
    PREV.with(|p| {
        let p = p.borrow();
        let base = |q: &str| value_of(p.get(&el).map(|s| &**s), q);
        TIMELINE.with(|t| {
            let t = t.borrow();
            anims.iter().chain(trans.iter()).rev().find_map(|id| t.effect_values::<AetherHost>(*id, now, &base, &cx)?.into_iter().find(|(q, _)| q == prop))
        })
    })
    .and_then(|(_, v)| matches!(v, layout_core::anim::AnimValue::Nums(_)).then(|| layout_core::anim::to_css(&v)))
}
