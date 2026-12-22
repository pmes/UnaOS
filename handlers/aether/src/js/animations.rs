//! AETHERSTYLE3B (LEDGER SR115): the Web Animations API (Web Animations 1, css-animations-2 / css-transitions-2
//! §6) and the TransitionEvent / AnimationEvent fields, over the page's one timeline (`crate::css::anim`, the
//! `layout_core::anim::Timeline` CSS transitions and animations already run on).
//!
//! CHARTER: Aether — binding.
//!
//! * `element.animate(keyframes, options)`, `new KeyframeEffect(target, keyframes, options)`,
//!   `new Animation(effect)`: the keyframes (array or property-indexed form, computed offsets per §5.3.3) and the
//!   `EffectTiming` go to `Timeline::animate` through the native `__anim(op, element, json)`; the Animation's
//!   `play` / `pause` / `finish` / `cancel` / `reverse` / `updatePlaybackRate`, `currentTime`, `startTime`,
//!   `playbackRate`, `playState` and the effect's `getKeyframes` / `setKeyframes` / `getTiming` /
//!   `getComputedTiming` / `updateTiming` are the timeline's model (`Timeline::info` and its verbs).
//! * `element.getAnimations()` / `document.getAnimations()`: CSS transitions (CSSTransition), CSS animations
//!   (CSSAnimation) and script animations in composite order.
//! * [`poll`] runs once per event-loop turn: the CSS events the frames queued are dispatched as trusted
//!   TransitionEvent / AnimationEvent with `propertyName` / `animationName`, `elapsedTime` and `pseudoElement`;
//!   the script animations that finished resolve `finished` and fire `finish` (an AnimationPlaybackEvent).
//!
//! AETHERSTYLE3C (SR122): the effect's `composite` (`replace` / `add` / `accumulate`, from the options or the
//! `composite` setter) and `iterationStart` go to the timeline with the timing; `commitStyles()` writes the
//! values the animation applies now (`Timeline::effect_values`, composited onto the cascaded value) into the
//! target's inline style through `style.setProperty`; `pause()` / `play()` work on a CSSTransition (the
//! timeline holds and resumes the transition); `play()` / `pause()` / a new animation are pending until the next
//! frame samples the timeline — `pending` is true, `startTime` null, and `ready` resolves when [`poll`] hands
//! the frame's resolved handles (`Timeline::take_ready`) to the prelude.
//!
//! Not modelled: per-keyframe `composite`, `iterationComposite`, `ScrollTimeline` / `ViewTimeline`.

use super::events;
use super::idl::{arg, s};
use super::TargetKey;
use html_core::NodeId;
use js_core::vm::*;
use layout_core::anim::{AnimKind, Easing, KeyframeSet, ScriptTiming, StepPos};
use serde_json::{json, Value as J};

fn str_arg(vm: &mut Vm, ctx: &CallCtx, i: usize) -> JsResult<String> {
    let v = arg(vm, ctx, i);
    Ok(vm.to_string(&v)?.to_rust())
}

fn fmt_num(v: f32) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() {
        format!("{}", r as i64)
    } else {
        format!("{r}")
    }
}

/// An easing as its CSS text (the named curves by name).
fn easing_text(e: &Easing) -> String {
    match e {
        Easing::Linear => "linear".into(),
        Easing::CubicBezier(a, b, c, d) => {
            let named = [("ease", [0.25, 0.1, 0.25, 1.0]), ("ease-in", [0.42, 0.0, 1.0, 1.0]), ("ease-out", [0.0, 0.0, 0.58, 1.0]), ("ease-in-out", [0.42, 0.0, 0.58, 1.0])];
            let v = [*a, *b, *c, *d];
            match named.iter().find(|(_, p)| p.iter().zip(v.iter()).all(|(x, y)| (x - y).abs() < 1e-6)) {
                Some((n, _)) => (*n).into(),
                None => format!("cubic-bezier({}, {}, {}, {})", fmt_num(*a), fmt_num(*b), fmt_num(*c), fmt_num(*d)),
            }
        }
        Easing::Steps(n, pos) => {
            let p = match pos {
                StepPos::JumpStart => "jump-start",
                StepPos::JumpEnd => "jump-end",
                StepPos::JumpNone => "jump-none",
                StepPos::JumpBoth => "jump-both",
            };
            format!("steps({n}, {p})")
        }
        Easing::Points(pts) => {
            let parts: Vec<String> = pts.iter().map(|(i, o)| format!("{} {}%", fmt_num(*o), fmt_num(i * 100.0))).collect();
            format!("linear({})", parts.join(", "))
        }
    }
}

const DIRECTIONS: [&str; 4] = ["normal", "reverse", "alternate", "alternate-reverse"];
const FILLS: [&str; 4] = ["none", "forwards", "backwards", "both"];

/// `EffectTiming` from the prelude's normalized JSON (iterations -1 = Infinity). Err = the TypeError text.
fn timing_of(t: &J) -> Result<ScriptTiming, String> {
    let n = |k: &str, d: f64| t.get(k).and_then(J::as_f64).unwrap_or(d);
    let it = n("iterations", 1.0);
    let easing_s = t.get("easing").and_then(J::as_str).unwrap_or("linear");
    let easing = Easing::parse(easing_s).ok_or_else(|| format!("'{easing_s}' is not a valid value for easing"))?;
    let direction = t.get("direction").and_then(J::as_str).unwrap_or("normal");
    let fill = t.get("fill").and_then(J::as_str).unwrap_or("auto");
    let iteration_start = n("iterationStart", 0.0);
    if !(iteration_start >= 0.0) || !iteration_start.is_finite() {
        return Err("iterationStart must be non-negative".into());
    }
    let composite = t.get("composite").and_then(J::as_str).unwrap_or("replace");
    let composite = match composite {
        "replace" | "auto" => 0,
        "add" => 1,
        "accumulate" => 2,
        c => return Err(format!("'{c}' is not a valid value for composite")),
    };
    Ok(ScriptTiming {
        duration: n("duration", 0.0).max(0.0),
        delay: n("delay", 0.0),
        end_delay: n("endDelay", 0.0),
        iterations: if it < 0.0 { f64::INFINITY } else { it },
        direction: DIRECTIONS.iter().position(|d| *d == direction).ok_or_else(|| format!("'{direction}' is not a valid value for direction"))? as u8,
        fill: if fill == "auto" { 0 } else { FILLS.iter().position(|f| *f == fill).ok_or_else(|| format!("'{fill}' is not a valid value for fill"))? as u8 },
        easing,
        iteration_start,
        composite,
    })
}

const COMPOSITES: [&str; 3] = ["replace", "add", "accumulate"];

fn timing_json(t: &ScriptTiming) -> J {
    json!({
        "duration": t.duration,
        "delay": t.delay,
        "endDelay": t.end_delay,
        "iterations": if t.iterations.is_infinite() { -1.0 } else { t.iterations },
        "direction": DIRECTIONS[(t.direction & 3) as usize],
        "fill": FILLS[(t.fill & 3) as usize],
        "easing": easing_text(&t.easing),
        "iterationStart": t.iteration_start,
        "composite": COMPOSITES[(t.composite as usize).min(2)],
    })
}

/// The prelude's keyframes `[{offset|null, easing|null, decls: [[prop, value]]}]` as a `KeyframeSet`, with the
/// missing offsets computed (Web Animations 1 §5.3.3: first 0, last 1, the rest evenly between known ones).
fn keyframes_of(v: &J) -> Result<KeyframeSet, String> {
    let list = v.as_array().cloned().unwrap_or_default();
    let mut offs: Vec<Option<f64>> = list.iter().map(|f| f.get("offset").and_then(J::as_f64)).collect();
    let n = offs.len();
    if n == 1 && offs[0].is_none() {
        offs[0] = Some(1.0);
    } else if n > 1 {
        if offs[0].is_none() {
            offs[0] = Some(0.0);
        }
        if offs[n - 1].is_none() {
            offs[n - 1] = Some(1.0);
        }
    }
    let mut i = 0;
    while i < n {
        if offs[i].is_some() {
            i += 1;
            continue;
        }
        let a = i - 1;
        let mut b = i;
        while offs[b].is_none() {
            b += 1;
        }
        let (oa, ob) = (offs[a].unwrap_or(0.0), offs[b].unwrap_or(1.0));
        for (k, slot) in offs.iter_mut().enumerate().take(b).skip(a + 1) {
            *slot = Some(oa + (ob - oa) * (k - a) as f64 / (b - a) as f64);
        }
        i = b;
    }
    let mut frames = Vec::with_capacity(n);
    for (f, o) in list.iter().zip(offs) {
        let easing = match f.get("easing").and_then(J::as_str) {
            Some(e) => Some(Easing::parse(e).ok_or_else(|| format!("'{e}' is not a valid value for easing"))?),
            None => None,
        };
        let decls: Vec<(String, String)> = f
            .get("decls")
            .and_then(J::as_array)
            .map(|d| d.iter().filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string()))).collect())
            .unwrap_or_default();
        frames.push((o.unwrap_or(0.0) as f32, easing, decls));
    }
    frames.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    Ok(KeyframeSet { frames })
}

fn keyframes_json(k: &KeyframeSet) -> J {
    J::Array(
        k.frames
            .iter()
            .map(|(o, e, d)| {
                json!({
                    "offset": o,
                    "easing": e.as_ref().map(easing_text).unwrap_or_else(|| "linear".into()),
                    "decls": d.iter().map(|(p, v)| json!([p, v])).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

/// `__anim(op, element|null, json)` → JSON text (`target`: the element itself).
fn anim_native(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    use crate::css::anim::{now_ms, poke, with_timeline};
    let op = str_arg(vm, ctx, 0)?;
    let el = super::dom::node_of(vm, &arg(vm, ctx, 1));
    let a: J = serde_json::from_str(&str_arg(vm, ctx, 2)?).unwrap_or(J::Null);
    let id = a.get("id").and_then(J::as_u64).unwrap_or(0);
    let now = now_ms();
    let out = match op.as_str() {
        "now" => json!(now),
        "animate" => {
            let Some(el) = el else { return vm.throw_type("Failed to execute 'animate': the effect has no target element.") };
            let frames = match keyframes_of(a.get("keyframes").unwrap_or(&J::Null)) {
                Ok(f) => f,
                Err(m) => return vm.throw_type(&m),
            };
            let timing = match timing_of(a.get("timing").unwrap_or(&J::Null)) {
                Ok(t) => t,
                Err(m) => return vm.throw_type(&m),
            };
            let name = a.get("name").and_then(J::as_str).unwrap_or("");
            let idle = a.get("idle").and_then(J::as_bool).unwrap_or(false);
            let h = with_timeline(|t| {
                let h = t.animate(&NodeId(el), frames, timing, name, now);
                if idle {
                    t.cancel(h, now);
                }
                h
            });
            poke();
            json!({ "id": h })
        }
        "info" => match with_timeline(|t| t.info(id, now)) {
            None => J::Null,
            Some(i) => json!({
                "kind": match i.kind { AnimKind::Script => "script", AnimKind::Css => "css", AnimKind::Transition => "transition" },
                "name": i.name,
                "state": i.play_state.as_str(),
                "currentTime": i.current_time,
                "startTime": i.start_time,
                "rate": i.rate,
                "timing": timing_json(&i.timing),
                "progress": i.progress,
                "iteration": i.current_iteration,
                "target": i.key.0,
                "pending": i.pending,
            }),
        },
        "commit" => match with_timeline(|t| t.info(id, now)).map(|i| i.key) {
            None => J::Null,
            Some(k) => J::Object(crate::css::anim::commit_values(id, k).into_iter().map(|(p, v)| (p, J::String(v))).collect()),
        },
        "list" => json!(with_timeline(|t| t.animation_ids(el.map(NodeId).as_ref()))),
        "target" => {
            let k = with_timeline(|t| t.info(id, now)).map(|i| i.key.0);
            return Ok(match k {
                Some(n) => super::dom::wrap(vm, n),
                None => Value::Null,
            });
        }
        "play" | "pause" | "finish" | "cancel" | "reverse" => {
            let ok = with_timeline(|t| match op.as_str() {
                "play" => t.play(id, now),
                "pause" => t.pause(id, now),
                "finish" => t.finish(id, now),
                "cancel" => t.cancel(id, now),
                _ => t.reverse(id, now),
            });
            if op == "cancel" && ok && a.get("q") == Some(&J::Bool(true)) { CANCELED.with(|c| c.borrow_mut().push((id, now))); } // AETHERWAAPICANCELEVENTORDER (SR1224): the `cancel` event waits for the next send-events step
            poke();
            json!(ok)
        }
        "rate" => {
            let r = a.get("rate").and_then(J::as_f64).unwrap_or(1.0);
            let ok = with_timeline(|t| t.set_rate(id, r, now));
            poke();
            json!(ok)
        }
        "seek" => {
            let v = a.get("t").and_then(J::as_f64).unwrap_or(0.0);
            let ok = with_timeline(|t| t.set_current_time(id, v, now));
            poke();
            json!(ok)
        }
        "start" => {
            let v = a.get("t").and_then(J::as_f64).unwrap_or(now);
            let ok = with_timeline(|t| t.set_start_time(id, v));
            poke();
            json!(ok)
        }
        "frames" => with_timeline(|t| t.keyframes(id)).map(|k| keyframes_json(&k)).unwrap_or(J::Null),
        "setFrames" => {
            let frames = match keyframes_of(a.get("keyframes").unwrap_or(&J::Null)) {
                Ok(f) => f,
                Err(m) => return vm.throw_type(&m),
            };
            let ok = with_timeline(|t| t.set_keyframes(id, frames));
            poke();
            json!(ok)
        }
        "timing" => {
            let timing = match timing_of(a.get("timing").unwrap_or(&J::Null)) {
                Ok(t) => t,
                Err(m) => return vm.throw_type(&m),
            };
            let ok = with_timeline(|t| t.set_timing(id, &timing));
            poke();
            json!(ok)
        }
        "base" => {
            let p = a.get("prop").and_then(J::as_str).unwrap_or("");
            json!(el.and_then(|e| crate::css::anim::base_value(NodeId(e), p)))
        }
        _ => return vm.throw_type("__anim: unknown operation"),
    };
    Ok(s(&out.to_string()))
}

pub fn install(vm: &mut Vm) {
    let g = vm.realm().global;
    CANCELED.with(|c| c.borrow_mut().clear()); // AETHERWAAPICANCELEVENTORDER (SR1224): a new document's handles restart at 1
    let fo = vm.make_native("__anim", 3, anim_native as NativeFn, false);
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str("__anim"), Prop::data(Value::Object(fo), WC));
    if let Err(e) = vm.run_script_str(PRELUDE) {
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("animations-prelude-failed:{}", super::clip(&m, 64)));
        eprintln!("[aether] animations prelude failed: {m}");
    }
}

/// One event-loop turn: the CSS transition / animation events as trusted TransitionEvent / AnimationEvent with
/// their fields (css-transitions-1 §6.1, css-animations-1 §4.1), then the finished script animations' `finish`.
/// Returns how many were delivered.
pub fn poll(vm: &mut Vm) -> usize {
    if super::engine_poisoned() {
        return 0;
    }
    let mut n = 0;
    // AETHERSTYLE3C (SR122): the pending plays / pauses the last frame resolved — their `ready` promises.
    let ready = crate::css::anim::with_timeline(|t| t.take_ready());
    if !ready.is_empty() {
        let g = vm.realm().global;
        let f = vm.get(g, &PropertyKey::from_str("__anim_ready")).unwrap_or(Value::Undefined);
        if vm.is_callable(&f) {
            let ids = json!(ready).to_string();
            super::invoke(vm, "animation-ready", &f, &Value::Undefined, &[s(&ids)]);
            super::checkpoint(vm);
            n += ready.len();
        }
        if super::engine_poisoned() {
            return n;
        }
    }
    let done = crate::css::anim::with_timeline(|t| t.take_finished());
    if !done.is_empty() {
        let g = vm.realm().global;
        let f = vm.get(g, &PropertyKey::from_str("__anim_settle")).unwrap_or(Value::Undefined);
        if vm.is_callable(&f) {
            let ids = json!(done).to_string();
            super::invoke(vm, "animation-finish", &f, &Value::Undefined, &[s(&ids)]);
            super::checkpoint(vm);
            n += done.len();
        }
        if super::engine_poisoned() {
            return n;
        }
    }
    let settle = { let g = vm.realm().global; vm.get(g, &PropertyKey::from_str("__anim_settle")).unwrap_or(Value::Undefined) };
    for (e, id, ty) in frame_order(crate::css::anim::take_timed_events(), &done, CANCELED.with(|c| std::mem::take(&mut *c.borrow_mut()))) { // AETHERWAAPICANCELEVENTORDER (SR1224): Web Animations 1 §4.4.18.2: after the timelines' promises and a checkpoint, ONE list by scheduled time, then composite order
        let Some(e) = e else { if vm.is_callable(&settle) { super::invoke(vm, "animation-finish", &settle, &Value::Undefined, &[s(&json!([id]).to_string()), s(ty)]); super::checkpoint(vm); n += 1; } if super::engine_poisoned() { return n; } continue; };
        let el = e.event.key().0;
        if super::dom::kind(el) != super::dom::NK::Element {
            continue;
        }
        let init = vm.new_plain_object();
        let name_key = if e.event.interface() == "TransitionEvent" { "propertyName" } else { "animationName" };
        let _ = vm.create_data_property(init, PropertyKey::from_str(name_key), s(e.event.name()));
        let _ = vm.create_data_property(init, PropertyKey::from_str("elapsedTime"), super::idl::num(e.elapsed));
        let _ = vm.create_data_property(init, PropertyKey::from_str("pseudoElement"), s(""));
        let ev = events::new_event(vm, e.event.interface(), e.event.kind(), true, false, Some(init));
        let r = super::idl::root(vm, Value::Object(ev));
        let _ = events::dispatch(vm, ev, TargetKey::Node(el));
        super::idl::unroot(vm, r);
        super::checkpoint(vm);
        n += 1;
        if super::engine_poisoned() {
            return n;
        }
    }
    n
}

const PRELUDE: &str = r#"
(function () {
    var hide = function (name, v) {
        Object.defineProperty(globalThis, name, { value: v, writable: true, configurable: true, enumerable: false });
    };
    var TOKEN = {};
    var call = function (op, el, args) {
        var r = __anim(op, el === undefined ? null : el, JSON.stringify(args || {}));
        return typeof r === 'string' ? JSON.parse(r) : r;
    };
    var OBJS = new Map();
    var ST = new WeakMap();
    var FX = new WeakMap();
    var SKIP = { offset: 1, easing: 1, composite: 1, computedOffset: 1 };
    var kebab = function (p) {
        if (p === 'cssFloat') { return 'float'; }
        if (p === 'cssOffset') { return 'offset'; }
        if (p.indexOf('--') === 0) { return p; }
        return p.replace(/[A-Z]/g, function (c) { return '-' + c.toLowerCase(); });
    };
    var camel = function (p) {
        if (p === 'float') { return 'cssFloat'; }
        if (p.indexOf('--') === 0) { return p; }
        return p.replace(/-([a-z])/g, function (_, c) { return c.toUpperCase(); });
    };
    var offsetOf = function (v) {
        if (v === null || v === undefined) { return null; }
        var n = Number(v);
        if (!(n >= 0 && n <= 1)) { throw new TypeError("Offsets must be null or in the range [0,1]."); }
        return n;
    };
    // Web Animations 1 §5.3.4 "process a keyframes argument" → [{offset, easing, decls}]
    var normFrames = function (kf) {
        var out = [];
        if (kf === null || kf === undefined) { return out; }
        if (typeof kf !== 'object') { throw new TypeError("Failed to convert value to 'object'."); }
        if (typeof kf[Symbol.iterator] === 'function') {
            for (var f of kf) {
                if (f === null || typeof f !== 'object') { throw new TypeError("Keyframes must be objects."); }
                var o = { offset: offsetOf(f.offset), easing: f.easing === undefined ? null : String(f.easing), decls: [] };
                for (var k in f) { if (!SKIP[k]) { o.decls.push([kebab(k), String(f[k])]); } }
                out.push(o);
            }
            var last = -1;
            out.forEach(function (o) {
                if (o.offset !== null) {
                    if (o.offset < last) { throw new TypeError("Offsets must be monotonically non-decreasing."); }
                    last = o.offset;
                }
            });
            return out;
        }
        var eas = kf.easing;
        Object.keys(kf).forEach(function (k) {
            if (SKIP[k]) { return; }
            var vals = Array.isArray(kf[k]) ? kf[k] : [kf[k]];
            var m = vals.length;
            vals.forEach(function (v, i) {
                var e = Array.isArray(eas) ? (eas.length ? eas[i % eas.length] : null) : (eas === undefined ? null : eas);
                out.push({ offset: m === 1 ? 1 : i / (m - 1), easing: e === null ? null : String(e), decls: [[kebab(k), String(v)]] });
            });
        });
        out.sort(function (a, b) { return a.offset - b.offset; });
        return out;
    };
    var normTiming = function (o) {
        var t = { duration: 0, delay: 0, endDelay: 0, iterations: 1, direction: 'normal', fill: 'auto', easing: 'linear', iterationStart: 0, composite: 'replace' };
        if (typeof o === 'number') { t.duration = o; }
        else if (o !== null && o !== undefined && typeof o === 'object') {
            ['duration', 'delay', 'endDelay', 'iterations', 'direction', 'fill', 'easing', 'iterationStart', 'composite'].forEach(function (k) { if (o[k] !== undefined) { t[k] = o[k]; } });
        }
        t.iterationStart = Number(t.iterationStart);
        if (!(t.iterationStart >= 0) || !isFinite(t.iterationStart)) { throw new TypeError("iterationStart must be non-negative"); }
        t.composite = String(t.composite);
        if (['replace', 'add', 'accumulate'].indexOf(t.composite) < 0) { throw new TypeError("'" + t.composite + "' is not a valid value for composite"); }
        if (t.duration === 'auto') { t.duration = 0; }
        t.duration = Number(t.duration); t.delay = Number(t.delay); t.endDelay = Number(t.endDelay); t.iterations = Number(t.iterations);
        if (!(t.duration >= 0)) { throw new TypeError("duration must be non-negative or auto"); }
        if (!(t.iterations >= 0)) { throw new TypeError("iterationCount must be non-negative"); }
        if (!isFinite(t.delay) || !isFinite(t.endDelay)) { throw new TypeError("delay must be finite"); }
        t.direction = String(t.direction); t.fill = String(t.fill); t.easing = String(t.easing);
        return t;
    };
    var wire = function (t) {
        return { duration: t.duration, delay: t.delay, endDelay: t.endDelay, iterations: t.iterations === Infinity ? -1 : t.iterations, direction: t.direction, fill: t.fill, easing: t.easing, iterationStart: t.iterationStart || 0, composite: t.composite || 'replace' };
    };
    var unwire = function (t) {
        return { delay: t.delay, endDelay: t.endDelay, fill: t.fill, iterationStart: t.iterationStart || 0, iterations: t.iterations < 0 ? Infinity : t.iterations, duration: t.duration, direction: t.direction, easing: t.easing };
    };
    var framesOut = function (list) {
        return list.map(function (f) {
            var o = { offset: f.offset, computedOffset: f.offset, easing: f.easing || 'linear', composite: 'auto' };
            f.decls.forEach(function (d) { o[camel(d[0])] = d[1]; });
            return o;
        });
    };
    class AnimationEffect {
        constructor(tok) { if (tok !== TOKEN) { throw new TypeError('Illegal constructor'); } }
        getTiming() {
            var fx = FX.get(this), id = fx.anim ? ST.get(fx.anim).id : 0;
            if (id) { var i = call('info', null, { id: id }); if (i) { return unwire(i.timing); } }
            return unwire(wire(fx.timing));
        }
        getComputedTiming() {
            var fx = FX.get(this), t = this.getTiming(), id = fx.anim ? ST.get(fx.anim).id : 0;
            var i = id ? call('info', null, { id: id }) : null;
            var active = t.duration * t.iterations;
            return Object.assign(t, {
                endTime: Math.max(t.delay + active + t.endDelay, 0), activeDuration: active,
                localTime: i ? i.currentTime : null, progress: i ? i.progress : null, currentIteration: i ? i.iteration : null
            });
        }
        updateTiming(o) {
            var fx = FX.get(this), cur = this.getTiming();
            var t = normTiming(Object.assign({}, cur, { composite: fx.timing.composite }, o || {}));
            fx.timing = t;
            var id = fx.anim ? ST.get(fx.anim).id : 0;
            if (id) { call('timing', null, { id: id, timing: wire(t) }); }
        }
    }
    class KeyframeEffect extends AnimationEffect {
        constructor(target, keyframes, options) {
            super(TOKEN);
            if (target instanceof KeyframeEffect && keyframes === undefined) {
                var src = FX.get(target);
                FX.set(this, { target: src.target, frames: src.frames.slice(), timing: Object.assign({}, src.timing), anim: null });
                return;
            }
            if (target !== null && !(target instanceof Element)) { throw new TypeError("Failed to construct 'KeyframeEffect': parameter 1 is not of type 'Element'."); }
            FX.set(this, { target: target, frames: normFrames(keyframes), timing: normTiming(options), anim: null });
        }
        get target() { return FX.get(this).target; }
        set target(v) { FX.get(this).target = v; }
        get pseudoElement() { return null; }
        get composite() {
            var fx = FX.get(this), id = fx.anim ? ST.get(fx.anim).id : 0;
            if (id) { var i = call('info', null, { id: id }); if (i) { return i.timing.composite; } }
            return fx.timing.composite || 'replace';
        }
        set composite(v) {
            var c = String(v);
            if (['replace', 'add', 'accumulate'].indexOf(c) < 0) { throw new TypeError("'" + c + "' is not a valid value for composite"); }
            var fx = FX.get(this);
            fx.timing.composite = c;
            var id = fx.anim ? ST.get(fx.anim).id : 0;
            if (id) { call('timing', null, { id: id, timing: wire(fx.timing) }); }
        }
        getKeyframes() {
            var fx = FX.get(this), id = fx.anim ? ST.get(fx.anim).id : 0;
            if (id) { var k = call('frames', null, { id: id }); if (k) { return framesOut(k); } }
            return framesOut(fx.frames);
        }
        setKeyframes(kf) {
            var fx = FX.get(this);
            fx.frames = normFrames(kf);
            var id = fx.anim ? ST.get(fx.anim).id : 0;
            if (id) { call('setFrames', null, { id: id, keyframes: fx.frames }); }
        }
    }
    var timeline = null;
    class AnimationTimeline {
        constructor(tok) { if (tok !== TOKEN) { throw new TypeError('Illegal constructor'); } }
        get currentTime() { return call('now', null, {}); }
    }
    class DocumentTimeline extends AnimationTimeline {
        constructor() { super(TOKEN); }
    }
    class AnimationPlaybackEvent extends Event {
        constructor(type, init) {
            super(type, init);
            var i = init || {};
            this.__ct = i.currentTime === undefined ? null : i.currentTime;
            this.__tt = i.timelineTime === undefined ? null : i.timelineTime;
        }
        get currentTime() { return this.__ct; }
        get timelineTime() { return this.__tt; }
    }
    var fresh = function (st, anim) {
        st.finished = new Promise(function (res, rej) { st.resolve = res; st.reject = rej; });
        st.finished.catch(function () {});
        st.done = false;
    };
    var state = function (a) { return ST.get(a); };
    // AETHERSTYLE3C (SR122): a play / pause makes `ready` a fresh promise the next frame resolves
    var arm = function (st) {
        st.readyP = new Promise(function (res, rej) { st.readyRes = res; st.readyRej = rej; });
        st.readyP.catch(function () {});
    };
    var ensure = function (a, idle) {
        var st = state(a);
        if (st.id) { return st.id; }
        var fx = st.effect ? FX.get(st.effect) : null;
        if (!fx || !fx.target) { return 0; }
        var r = call('animate', fx.target, { keyframes: fx.frames, timing: wire(fx.timing), name: st.name, idle: !!idle });
        st.id = r.id;
        if (!idle) { arm(st); }
        OBJS.set(st.id, a);
        return st.id;
    };
    var info = function (a) { var id = state(a).id; return id ? call('info', null, { id: id }) : null; };
    var dispatchPlayback = function (a, type) {
        var i = info(a);
        a.dispatchEvent(new AnimationPlaybackEvent(type, { currentTime: i ? i.currentTime : null, timelineTime: timeline ? timeline.currentTime : null }));
    };
    // ---- AETHERWAAPIFINISHSYNC (LEDGER SR1251): Web Animations 1 §4.4.12 update an animation's finished state, the ONE path (named block) ----
    // finished-ness is the native timeline's play state; didSeek is the spec's flag (the timeline holds the time, so it selects nothing here);
    // syncNotify resolves `finished` in the call, else a microtask runs the finish notification steps for the promise current now
    var updateFinishedState = function (a, didSeek, syncNotify) {
        var st = state(a), fin = function () { var i = info(a); return !!i && i.state === 'finished'; };
        if (fin() && !st.done) {
            if (syncNotify) { st.done = true; st.resolve(a); return; }
            var p = st.finished;
            Promise.resolve().then(function () { if (st.finished === p && !st.done && fin()) { st.done = true; st.resolve(a); } });
        } else if (!fin() && st.done) { fresh(st, a); }
    };
    class Animation extends EventTarget {
        constructor(effect, tl) {
            super();
            var st = { id: 0, effect: effect || null, name: '', handlers: {} };
            fresh(st, this);
            ST.set(this, st);
            if (effect) { FX.get(effect).anim = this; }
            var self = this;
            ['finish', 'cancel', 'remove'].forEach(function (t) {
                self.addEventListener(t, function (e) { var h = st.handlers[t]; if (typeof h === 'function') { h.call(self, e); } });
            });
        }
        get id() { return state(this).name; }
        set id(v) { state(this).name = String(v); }
        get effect() { return state(this).effect; }
        set effect(v) { state(this).effect = v; if (v) { FX.get(v).anim = this; } }
        get timeline() { return timeline; }
        get playState() { var i = info(this); return i ? i.state : 'idle'; }
        get replaceState() { return 'active'; }
        get pending() { var i = info(this); return i ? !!i.pending : false; }
        get currentTime() { var i = info(this); return i ? i.currentTime : null; }
        set currentTime(v) {
            if (v === null) { return; }
            var id = ensure(this, true);
            if (id) { call('seek', null, { id: id, t: Number(v) }); updateFinishedState(this, true, false); }
        }
        get startTime() { var i = info(this); return i ? i.startTime : null; }
        set startTime(v) {
            if (v === null) { return; }
            var id = ensure(this, true);
            if (id) { call('start', null, { id: id, t: Number(v) }); updateFinishedState(this, true, false); }
        }
        get playbackRate() { var i = info(this); return i ? i.rate : 1; }
        set playbackRate(v) { var id = ensure(this, true); if (id) { call('rate', null, { id: id, rate: Number(v) }); updateFinishedState(this, false, false); } }
        updatePlaybackRate(v) { this.playbackRate = v; }
        get ready() { var st = state(this); if (!st.readyP) { st.readyP = Promise.resolve(this); } return st.readyP; }
        get finished() { return state(this).finished; }
        get onfinish() { return state(this).handlers.finish || null; }
        set onfinish(f) { state(this).handlers.finish = f; }
        get oncancel() { return state(this).handlers.cancel || null; }
        set oncancel(f) { state(this).handlers.cancel = f; }
        get onremove() { return state(this).handlers.remove || null; }
        set onremove(f) { state(this).handlers.remove = f; }
        play() {
            var st = state(this);
            var id = st.id;
            if (!id) { ensure(this, false); return; }
            if (call('play', null, { id: id }) !== true) {
                throw new DOMException("Failed to execute 'play' on 'Animation': Cannot play reversed Animation with infinite target effect end.", 'InvalidStateError');
            }
            if (!st.readyRes) { arm(st); } updateFinishedState(this, false, false);
        }
        pause() {
            var id = ensure(this, true);
            if (id && call('pause', null, { id: id }) !== true) {
                throw new DOMException("Failed to execute 'pause' on 'Animation': Cannot pause, Animation has infinite target effect end.", 'InvalidStateError');
            }
            var pst = state(this);
            if (id && !pst.readyRes) { arm(pst); } if (id) { updateFinishedState(this, false, false); }
        }
        finish() {
            var id = ensure(this, true);
            if (!id || call('finish', null, { id: id }) !== true) {
                throw new DOMException("Failed to execute 'finish' on 'Animation': Cannot finish Animation with a playbackRate of 0 or an infinite target effect end.", 'InvalidStateError');
            }
            updateFinishedState(this, true, true); // AETHERWAAPIFINISHSYNC (SR1251): §4.4.15: `finished` resolves inside the call; the `finish` event stays queued for the frame
        }
        cancel() {
            var st = state(this);
            if (!st.id) { return; }
            var was = this.playState;
            call('cancel', null, { id: st.id, q: was !== 'idle' }); // AETHERWAAPICANCELEVENTORDER (SR1224): queued, Web Animations 1 §4.4.14
            if (st.readyRes) {
                st.readyRej(new DOMException('The user aborted a request.', 'AbortError'));
                st.readyRes = null;
                st.readyP = null;
            }
            if (was !== 'idle') {
                if (!st.done) {
                    st.reject(new DOMException('The user aborted a request.', 'AbortError'));
                    fresh(st, this); // AETHERWAAPICANCELEVENTORDER (SR1224): §4.4.14: a new pending finished promise
                } else { fresh(st, this); } // AETHERWAAPIFINISHSYNC (SR1251): §4.4.14 replaces a resolved finished promise too
            }
        }
        reverse() {
            var id = ensure(this, true);
            if (id) { call('reverse', null, { id: id }); updateFinishedState(this, false, false); }
        }
        persist() {}
        commitStyles() {
            var st = state(this), fx = st.effect ? FX.get(st.effect) : null;
            if (!st.id || !fx || !fx.target || !fx.target.style) { return; }
            var vals = call('commit', null, { id: st.id }) || {};
            var tgt = fx.target;
            Object.keys(vals).forEach(function (p) { tgt.style.setProperty(p, vals[p]); });
        }
    }
    class CSSAnimation extends Animation {
        get animationName() { return state(this).cssName; }
    }
    class CSSTransition extends Animation {
        get transitionProperty() { return state(this).cssName; }
    }
    var wrapCss = function (id) {
        var a = OBJS.get(id);
        if (a) { return a; }
        var i = call('info', null, { id: id });
        if (!i) { return null; }
        var target = __anim('target', null, JSON.stringify({ id: id }));
        var fx = new KeyframeEffect(target, null, unwire(i.timing));
        var C = i.kind === 'transition' ? CSSTransition : (i.kind === 'css' ? CSSAnimation : Animation);
        a = new C(fx, timeline);
        var st = state(a);
        st.id = id;
        st.cssName = i.name;
        OBJS.set(id, a);
        return a;
    };
    var list = function (el) {
        return call('list', el, {}).map(wrapCss).filter(function (a) { return a !== null; });
    };
    timeline = new DocumentTimeline();
    hide('__anim_ready', function (json) {
        JSON.parse(json).forEach(function (id) {
            var a = OBJS.get(id);
            if (!a) { return; }
            var st = state(a);
            if (st.readyRes) { var r = st.readyRes; st.readyRes = null; r(a); }
        });
    });
    hide('__anim_settle', function (json, ev) { // AETHERANIMATIONEVENTSSAMEFRAME (SR1219): pass 1 resolves `finished`, pass 2 (ev) fires `finish`
        JSON.parse(json).forEach(function (id) {
            var a = OBJS.get(id);
            if (!a) { return; }
            var st = state(a);
            if (!ev) { updateFinishedState(a, false, false); } // AETHERWAAPIFINISHSYNC (SR1251): the frame's update-animations step, through the ONE path
            if (ev) { dispatchPlayback(a, ev === true ? 'finish' : ev); } // AETHERWAAPICANCELEVENTORDER (SR1224): `finish` / `cancel` from the sorted frame list
        });
    });
    [AnimationEffect, KeyframeEffect, AnimationTimeline, DocumentTimeline, AnimationPlaybackEvent, Animation, CSSAnimation, CSSTransition].forEach(function (C) {
        Object.defineProperty(C.prototype, Symbol.toStringTag, { value: C.name, configurable: true });
        hide(C.name, C);
    });
    var EP = typeof Element === 'function' && Element.prototype;
    if (EP) {
        Object.defineProperty(EP, 'animate', { value: function animate(keyframes, options) {
            var fx = new KeyframeEffect(this, keyframes, options);
            var a = new Animation(fx, timeline);
            if (options && typeof options === 'object' && options.id !== undefined) { a.id = options.id; }
            a.play();
            return a;
        }, writable: true, configurable: true, enumerable: true });
        Object.defineProperty(EP, 'getAnimations', { value: function getAnimations() { return list(this); }, writable: true, configurable: true, enumerable: true });
    }
    var DP = typeof Document === 'function' && Document.prototype;
    if (DP) {
        Object.defineProperty(DP, 'getAnimations', { value: function getAnimations() { return list(null); }, writable: true, configurable: true, enumerable: true });
        Object.defineProperty(DP, 'timeline', { get: function () { return timeline; }, configurable: true, enumerable: true });
    }
})();
"#;

// ---- AETHERWAAPICANCELEVENTORDER (LEDGER SR1224): one frame's animation events in scheduled-time then composite order (named tail block) ----

thread_local! {
    /// AETHERWAAPICANCELEVENTORDER (SR1224): the script animations `cancel()`ed since the last [`poll`] (handle, timeline ms of
    /// the call): their `cancel` events go out at the next send-events step (Web Animations 1 §4.4.14), never inside the call.
    static CANCELED: std::cell::RefCell<Vec<(u64, f64)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// AETHERWAAPICANCELEVENTORDER (SR1224): Web Animations 1 §4.4.18.2: the frame's CSS events (`css`), the script animations
/// that finished (`done`) and the queued `cancel`s as ONE list, stable-sorted by scheduled event time (the timeline's
/// `TimedEvent::at`; a finish at its end time from `Timeline::info`; a cancel at its call), then composite order: CSS
/// transitions, CSS animations, script animations (by handle); within a CSS class the timeline's emission order (creation
/// order: the engine keeps no tree position). Each item is `(Some(event), 0, "")` or `(None, handle, "finish" | "cancel")`.
fn frame_order(css: Vec<layout_core::anim::TimedEvent<NodeId>>, done: &[u64], cancels: Vec<(u64, f64)>) -> Vec<(Option<layout_core::anim::TimedEvent<NodeId>>, u64, &'static str)> {
    let now = crate::css::anim::now_ms();
    let fin: Vec<(f64, u64)> = crate::css::anim::with_timeline(|t| {
        done.iter()
            .map(|&id| {
                let at = t.info(id, now).and_then(|i| {
                    let start = i.start_time?;
                    let end = (i.timing.delay + i.timing.duration * i.timing.iterations + i.timing.end_delay).max(0.0);
                    Some(if i.rate > 0.0 { start + end / i.rate } else { start })
                });
                (at.filter(|a| a.is_finite()).map_or(now, |a| a.min(now)), id)
            })
            .collect()
    });
    let mut all: Vec<(f64, u8, u64, Option<layout_core::anim::TimedEvent<NodeId>>, &'static str)> = Vec::new();
    for e in css {
        let at = if e.at.is_finite() { e.at } else { now };
        let class = if e.event.interface() == "TransitionEvent" { 0 } else { 1 };
        all.push((at, class, 0, Some(e), ""));
    }
    all.extend(fin.into_iter().map(|(at, id)| (at, 2, id, None, "finish")));
    all.extend(cancels.into_iter().map(|(id, at)| (if at.is_finite() { at } else { now }, 2, id, None, "cancel")));
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    all.into_iter().map(|(_, _, id, e, ty)| (e, id, ty)).collect()
}

// ---- AETHERANIMPERDOCUMENT (LEDGER SR1237): the queued cancels follow the engine running script (named tail block) ----

/// AETHERANIMPERDOCUMENT (SR1237): exchanges [`CANCELED`] with the realm's parked copy (`js::realm_swap`).
pub(super) fn realm_swap(r: &mut super::Realm) {
    super::swap_ref(&CANCELED, &mut r.anim_canceled);
}
